// Tomato Timer: a small native shell around index.html.
// Swift owns the glass window, menu bar item, alerts, shortcuts and saved file.
// The timer itself lives in index.html, and bridge.js connects the two.
import AppKit
import Carbon.HIToolbox
import ServiceManagement
import UserNotifications
import WebKit

typealias Dict = [String: Any]

// A floating panel: it can sit over full-screen apps and still takes the keyboard.
final class GlassWindow: NSPanel {
    var onMinimize: (() -> Void)?
    override var canBecomeKey: Bool { return true }
    override var canBecomeMain: Bool { return true }
    // Red hides the window (it stays in the menu bar). Yellow shrinks it to the glass widget.
    override func performClose(_ sender: Any?) { orderOut(nil) }
    override func performMiniaturize(_ sender: Any?) { onMinimize?() }
    override func miniaturize(_ sender: Any?) { onMinimize?() }
}

// Lets a button work on the first click, even when another app is in front.
final class TimerWebView: WKWebView {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { return true }
}

// Reads and controls Spotify and Apple Music through AppleScript. Runs off the main thread.
// It only talks to a player that is already open, so it never launches one by itself.
final class MusicBridge {
    static let players = [("com.spotify.client", "Spotify"), ("com.apple.Music", "Music")]
    static let actions = ["playpause", "play", "pause", "next track", "previous track"]
    let queue = DispatchQueue(label: "music")
    var artTrack = ""
    var artData = ""

    func run(_ source: String) -> (result: NSAppleEventDescriptor?, code: Int) {
        var error: NSDictionary?
        let result = NSAppleScript(source: source)?.executeAndReturnError(&error)
        let code = (error?[NSAppleScript.errorNumber] as? NSNumber)?.intValue ?? 0
        return (error == nil ? result : nil, code)
    }

    func read(_ running: [String]) -> [String: Any] {
        var found: [[String: Any]] = []
        var denied: [String] = []
        for app in running {
            let duration = app == "Spotify" ? "((duration of t) / 1000)" : "(duration of t)"
            let art = app == "Spotify" ? "(artwork url of t)" : "\"\""
            let script = """
            tell application "\(app)"
                set s to player state as string
                if s is "stopped" then return "stopped"
                set t to current track
                set a to ""
                try
                    set a to \(art)
                end try
                return s & "|||" & (name of t) & "|||" & (artist of t) & "|||" & a & "|||" & (\(duration) as integer) & "|||" & (player position as integer)
            end tell
            """
            let answer = run(script)
            if answer.code == -1743 { denied.append(app); continue }
            guard let text = answer.result?.stringValue, text != "stopped" else { continue }
            let p = text.components(separatedBy: "|||")
            guard p.count >= 6 else { continue }
            var track: [String: Any] = ["app": app, "state": p[0], "title": p[1], "artist": p[2],
                                        "art": p[3], "duration": Double(p[4]) ?? 0, "position": Double(p[5]) ?? 0]
            if app == "Music" { track["art"] = musicArtwork(p[1] + p[2]) }
            found.append(track)
        }
        return ["running": running, "players": found, "denied": denied]
    }

    // Apple Music has no artwork link, so read the picture once per song.
    func musicArtwork(_ key: String) -> String {
        if key == artTrack { return artData }
        artTrack = key
        artData = ""
        let answer = run("""
        tell application "Music"
            try
                return raw data of artwork 1 of current track
            end try
        end tell
        """)
        if let bytes = answer.result?.data, bytes.count > 8, bytes.count < 4_000_000 {
            let type = bytes.starts(with: [0x89, 0x50, 0x4E, 0x47]) ? "png" : "jpeg"
            artData = "data:image/\(type);base64," + bytes.base64EncodedString()
        }
        return artData
    }

    func command(_ app: String, _ action: String) {
        guard MusicBridge.players.contains(where: { $0.1 == app }), MusicBridge.actions.contains(action) else { return }
        _ = run("tell application \"\(app)\" to \(action)")
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate,
    WKScriptMessageHandler, WKNavigationDelegate, UNUserNotificationCenterDelegate {

    var window: GlassWindow!
    var web: TimerWebView!
    var statusItem: NSStatusItem!
    var trayItems: [Dict] = []
    var saved: [String: String] = [:]
    var dragFrom: (mouse: NSPoint, origin: NSPoint)?
    var hotKeys: [UInt32: (name: String, ref: EventHotKeyRef?)] = [:]
    var ticker: Timer?
    var awake: NSObjectProtocol?
    var glassView: NSVisualEffectView!
    var buttonsOn = false
    let music = MusicBridge()

    // Blocking
    var blockOn = false
    var blockRules: Dict = [:]
    var guards: [String: Process] = [:] // one blocker.js per open browser
    var denied: Set<String> = []
    let browsers = ["com.apple.Safari", "com.apple.SafariTechnologyPreview", "com.google.Chrome",
                    "com.microsoft.edgemac", "com.brave.Browser", "company.thebrowser.Browser",
                    "com.vivaldi.Vivaldi", "com.operasoftware.Opera"]
    // Mac, iPad and "Add to Dock" versions of the sites, by id or exact name.
    let blockedApps = [
        "prime": ["com.amazon.aiv.aivapp", "prime video", "amazon prime video"],
        "netflix": ["com.netflix.netflix", "netflix"],
        "hotstar": ["in.startv.hotstar", "hotstar", "jiohotstar", "disney+ hotstar"],
    ]

    let dataFile: URL = {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("Tomato Timer").appendingPathComponent("data.json")
    }()

    // MARK: Start

    func applicationDidFinishLaunching(_ note: Notification) {
        loadSaved()
        buildMenu([])
        buildWindow()
        buildStatusItem()
        listenForShortcuts()
        watchApps()

        let center = UNUserNotificationCenter.current()
        center.delegate = self
        center.requestAuthorization(options: [.alert]) { _, _ in }

        // Stops macOS from slowing the timer in the background. The Mac can still sleep.
        awake = ProcessInfo.processInfo.beginActivity(options: .userInitiatedAllowingIdleSystemSleep, reason: "Timer")

        let timer = Timer(timeInterval: 0.5, target: self, selector: #selector(pulse), userInfo: nil, repeats: true)
        RunLoop.main.add(timer, forMode: .common)
        ticker = timer
    }

    @objc func pulse() {
        web.evaluateJavaScript("window.mac && mac.tick()", completionHandler: nil)
    }

    func buildWindow() {
        let screen = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1280, height: 800)
        let frame = NSRect(x: screen.maxX - 320, y: screen.maxY - 104, width: 300, height: 84)
        window = GlassWindow(contentRect: frame, styleMask: [.borderless, .resizable, .nonactivatingPanel], backing: .buffered, defer: false)
        window.title = "Tomato Timer"
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = true
        window.isReleasedWhenClosed = false
        window.level = .floating
        window.hidesOnDeactivate = false
        window.becomesKeyOnlyIfNeeded = false
        // On every desktop, and over full-screen apps unless that setting is off.
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]

        let glass = NSVisualEffectView(frame: NSRect(origin: .zero, size: frame.size))
        glass.material = .hudWindow
        glass.blendingMode = .behindWindow
        glass.state = .active
        glass.maskImage = roundedMask(radius: 20)
        window.contentView = glass
        glassView = glass
        window.onMinimize = { [weak self] in
            self?.web.evaluateJavaScript("document.getElementById('bMini').click()", completionHandler: nil)
        }

        let config = WKWebViewConfiguration()
        config.mediaTypesRequiringUserActionForPlayback = []
        config.userContentController.add(self, name: "mac")
        installBridge(config.userContentController)

        web = TimerWebView(frame: glass.bounds, configuration: config)
        web.autoresizingMask = [.width, .height]
        web.setValue(false, forKey: "drawsBackground") // lets the glass show through
        web.navigationDelegate = self
        web.wantsLayer = true
        web.layer?.cornerRadius = 20
        web.layer?.masksToBounds = true
        glass.addSubview(web)
        web.loadHTMLString(resource("index", "html"), baseURL: URL(string: "https://tomato-timer.local/"))
        window.makeKeyAndOrderFront(nil)

        // Moves the window after the page reports a press on its bar.
        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDragged, .leftMouseUp]) { [weak self] event in
            guard let self = self, let start = self.dragFrom else { return event }
            if event.type == .leftMouseUp || NSEvent.pressedMouseButtons & 1 == 0 { self.dragFrom = nil; return event }
            let now = NSEvent.mouseLocation
            self.window.setFrameOrigin(NSPoint(x: start.origin.x + now.x - start.mouse.x,
                                               y: start.origin.y + now.y - start.mouse.y))
            return nil
        }
    }

    // The page restores its data from window.__saved every time it loads, so the script
    // must carry what is saved now, not what was saved when the app started.
    func installBridge(_ controller: WKUserContentController) {
        controller.removeAllUserScripts()
        let script = "window.__saved = \(json(saved));\n" + resource("bridge", "js")
        controller.addUserScript(
            WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
    }

    // macOS sometimes stops the page's process, for example while the window is hidden.
    // WebKit would reload the page with the launch-time data and the timer would jump back,
    // so reload it here with the current data instead.
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        installBridge(webView.configuration.userContentController)
        webView.loadHTMLString(resource("index", "html"), baseURL: URL(string: "https://tomato-timer.local/"))
    }

    func roundedMask(radius: CGFloat) -> NSImage {
        let side = radius * 2 + 1
        let image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            NSColor.black.setFill()
            NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius).fill()
            return true
        }
        image.capInsets = NSEdgeInsets(top: radius, left: radius, bottom: radius, right: radius)
        image.resizingMode = .stretch
        return image
    }

    func applicationShouldHandleReopen(_ app: NSApplication, hasVisibleWindows: Bool) -> Bool {
        showWindow()
        return true
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ app: NSApplication) -> Bool { return false }

    // Brings the window up on whatever space you are on, full-screen ones included.
    func showWindow() {
        window.orderFrontRegardless()
        window.makeKey()
    }

    // The page has no outside links. If it ever gets one, open it in the browser.
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        if action.navigationType == .linkActivated, let url = action.request.url {
            NSWorkspace.shared.open(url)
            decisionHandler(.cancel)
        } else {
            decisionHandler(.allow)
        }
    }

    // MARK: Messages from the page

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let body = message.body as? Dict, let name = body["name"] as? String else { return }
        let id = (body["id"] as? NSNumber)?.intValue ?? 0
        let text = body["arg"] as? String ?? "null"
        let arg = try? JSONSerialization.jsonObject(with: Data(text.utf8), options: [.fragmentsAllowed])
        let dict = arg as? Dict ?? [:]

        switch name {
        case "save":
            if let key = dict["key"] as? String, let value = dict["value"] as? String {
                saved[key] = value
                writeSaved()
            }
        case "drag":
            dragFrom = (NSEvent.mouseLocation, window.frame.origin)
        case "options":
            window.level = (dict["alwaysOnTop"] as? Bool ?? true) ? .floating : .normal
            reply(id, ["applied": "now", "reloading": false, "options": dict] as Dict)
        case "place":
            place(dict)
            reply(id, ["width": window.frame.width, "height": window.frame.height] as Dict)
        case "bounds":
            let f = window.frame
            reply(id, ["x": f.minX, "y": screenTop - f.maxY, "width": f.width, "height": f.height] as Dict)
        case "setBounds":
            var f = window.frame
            let top = number(dict["y"]) ?? (screenTop - f.maxY)
            f.size.width = number(dict["width"]) ?? f.width
            f.size.height = number(dict["height"]) ?? f.height
            f.origin.x = number(dict["x"]) ?? f.minX
            f.origin.y = screenTop - top - f.height
            window.setFrame(onScreen(f), display: true)
            reply(id, nil)
        case "show":
            showWindow()
            reply(id, nil)
        case "hide":
            window.orderOut(nil)
            reply(id, nil)
        case "spaces":
            let full = dict["full"] as? Bool ?? true
            window.collectionBehavior = [.canJoinAllSpaces, full ? .fullScreenAuxiliary : .fullScreenNone]
            reply(id, nil)
        case "menu":
            buildMenu(arg as? [Dict] ?? [])
            reply(id, nil)
        case "tray":
            let title = dict["title"] as? String ?? ""
            statusItem.button?.title = title.isEmpty ? "" : " " + title
            statusItem.button?.toolTip = dict["toolTip"] as? String
            trayItems = dict["menu"] as? [Dict] ?? []
            reply(id, true)
        case "notify":
            let content = UNMutableNotificationContent()
            content.title = "Tomato Timer"
            content.body = arg as? String ?? ""
            UNUserNotificationCenter.current().add(
                UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil),
                withCompletionHandler: nil)
            reply(id, nil)
        case "shortcut":
            reply(id, addShortcut(arg as? String ?? ""))
        case "manage":
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.notifications") {
                NSWorkspace.shared.open(url)
            }
            reply(id, nil)
        case "block":
            setBlocking(dict)
            reply(id, nil)
        case "music":
            let running = MusicBridge.players.filter {
                !NSRunningApplication.runningApplications(withBundleIdentifier: $0.0).isEmpty
            }.map { $0.1 }
            if running.isEmpty { reply(id, ["running": [], "players": [], "denied": []] as Dict); return }
            let bridge = music
            bridge.queue.async {
                let state = bridge.read(running)
                DispatchQueue.main.async { self.reply(id, state) }
            }
        case "musicCmd":
            let app = dict["app"] as? String ?? "", action = dict["action"] as? String ?? ""
            let bridge = music
            bridge.queue.async {
                bridge.command(app, action)
                DispatchQueue.main.async { self.reply(id, nil) }
            }
        case "musicOpen":
            let bundle = arg as? String ?? ""
            guard MusicBridge.players.contains(where: { $0.0 == bundle }),
                  let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundle) else {
                reply(id, nil, error: "Not installed"); return
            }
            NSWorkspace.shared.openApplication(at: url, configuration: NSWorkspace.OpenConfiguration()) { _, error in
                DispatchQueue.main.async { self.reply(id, nil, error: error?.localizedDescription) }
            }
        case "export":
            export(id, dict)
        default:
            reply(id, nil, error: "Unknown call: \(name)")
        }
    }

    func reply(_ id: Int, _ value: Any?, error: String? = nil) {
        guard id > 0 else { return }
        let problem = error.map { json($0) } ?? "null"
        web.evaluateJavaScript("mac.reply(\(id), \(json(value ?? NSNull())), \(problem))", completionHandler: nil)
    }

    func clicked(_ id: String) {
        web.evaluateJavaScript("mac.click(\(json(id)))", completionHandler: nil)
    }

    // MARK: Window position (the page counts y down from the top of the main screen)

    var screenTop: CGFloat { return NSScreen.screens.first?.frame.maxY ?? 0 }

    func place(_ p: Dict) {
        let area = (window.screen ?? NSScreen.main)?.visibleFrame ?? window.frame
        var f = window.frame
        let right = f.maxX, top = f.maxY
        f.size.width = number(p["width"]) ?? f.width
        f.size.height = min(number(p["height"]) ?? f.height, area.height)
        if p["anchor"] != nil { // only "top_right" is used
            let margin = number(p["margin"]) ?? 0
            f.origin = NSPoint(x: area.maxX - margin - f.width, y: area.maxY - margin - f.height)
        } else { // keep the top right corner where it is
            f.origin = NSPoint(x: right - f.width, y: top - f.height)
        }
        let widget = (p["mini"] as? Bool) ?? (f.height < 200)
        setButtons(!widget)
        setResizeRules(widget: widget, size: f.size)
        window.setFrame(onScreen(f), display: true)
        window.invalidateShadow()
    }

    // The widget keeps its shape when you drag an edge. The full timer resizes freely.
    // The full timer gets the red, yellow and green buttons. The glass widget has none.
    func setButtons(_ on: Bool) {
        guard on != buttonsOn else { return }
        buttonsOn = on
        let frame = window.frame
        let parts: NSWindow.StyleMask = [.titled, .closable, .miniaturizable, .fullSizeContentView]
        if on {
            window.styleMask.formUnion(parts)
            window.titlebarAppearsTransparent = true
            window.titleVisibility = .hidden
            // An empty toolbar makes the title bar taller, so the buttons line up with the page's top row.
            window.toolbar = NSToolbar(identifier: "buttons")
            window.toolbarStyle = .unifiedCompact
            glassView.maskImage = nil // the window rounds its own corners now
        } else {
            window.toolbar = nil
            window.styleMask.subtract(parts)
            glassView.maskImage = roundedMask(radius: 20)
        }
        window.setFrame(frame, display: true)
    }

    func setResizeRules(widget: Bool, size: NSSize) {
        if widget {
            let ratio = size.height / max(size.width, 1)
            window.minSize = NSSize(width: 240, height: 240 * ratio)
            window.maxSize = NSSize(width: 600, height: 600 * ratio)
            window.aspectRatio = size
        } else {
            window.resizeIncrements = NSSize(width: 1, height: 1) // also clears the fixed shape
            window.minSize = NSSize(width: 340, height: 480)
            window.maxSize = NSSize(width: 4000, height: 4000)
        }
    }

    func onScreen(_ rect: NSRect) -> NSRect {
        var f = rect
        let screens = NSScreen.screens
        let screen = screens.first { $0.frame.intersects(f) } ?? NSScreen.main
        guard let area = screen?.visibleFrame else { return f }
        f.origin.x = max(area.minX, min(f.minX, area.maxX - f.width))
        f.origin.y = max(area.minY, min(f.minY, area.maxY - f.height))
        return f
    }

    // MARK: Menu bar item

    func buildStatusItem() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        statusItem.button?.image = statusIcon()
        statusItem.button?.imagePosition = .imageLeading
        statusItem.button?.font = NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .regular)
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.delegate = self
        statusItem.menu = menu
    }

    func statusIcon() -> NSImage {
        let image = NSImage(size: NSSize(width: 18, height: 18), flipped: false) { _ in
            NSColor.black.setFill()
            NSBezierPath(ovalIn: NSRect(x: 1.5, y: 1, width: 15, height: 13)).fill()
            NSBezierPath(roundedRect: NSRect(x: 8, y: 13, width: 2, height: 4.5), xRadius: 1, yRadius: 1).fill()
            return true
        }
        image.isTemplate = true
        return image
    }

    // Built fresh each time the menu opens, from the last state the page sent.
    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        fill(menu, trayItems)
        menu.addItem(.separator())
        let login = NSMenuItem(title: "Open at Login", action: #selector(toggleLogin(_:)), keyEquivalent: "")
        login.target = self
        login.state = SMAppService.mainApp.status == .enabled ? .on : .off
        menu.addItem(login)
        if let link = Bundle.main.object(forInfoDictionaryKey: "TTReleasesURL") as? String,
           let url = URL(string: link), !link.isEmpty {
            let updates = NSMenuItem(title: "Check for Updates…", action: #selector(openReleases(_:)), keyEquivalent: "")
            updates.target = self
            updates.representedObject = url
            menu.addItem(updates)
        }
        menu.addItem(.separator())
        menu.addItem(withTitle: "Quit Tomato Timer", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "")
    }

    // Starts the app when you log in. Works once the app is in Applications.
    @objc func toggleLogin(_ sender: NSMenuItem) {
        do {
            if SMAppService.mainApp.status == .enabled {
                try SMAppService.mainApp.unregister()
            } else {
                try SMAppService.mainApp.register()
            }
        } catch {
            NSLog("Open at Login failed: %@", error.localizedDescription)
            let alert = NSAlert()
            alert.messageText = "Could not change Open at Login"
            alert.informativeText = "Move Tomato Timer to the Applications folder, then try again. You can also add it in System Settings, General, Login Items."
            NSApp.activate(ignoringOtherApps: true)
            alert.runModal()
        }
    }

    // Opens the GitHub releases page in the browser. The app itself never goes online.
    @objc func openReleases(_ sender: NSMenuItem) {
        if let url = sender.representedObject as? URL { NSWorkspace.shared.open(url) }
    }

    func fill(_ menu: NSMenu, _ items: [Dict]) {
        for item in items {
            if item["type"] as? String == "separator" { menu.addItem(.separator()); continue }
            let entry = NSMenuItem(title: item["label"] as? String ?? "", action: #selector(menuClick(_:)), keyEquivalent: "")
            entry.target = self
            entry.representedObject = item["id"]
            entry.isEnabled = item["enabled"] as? Bool ?? true
            if let keys = item["accelerator"] as? String {
                var parts = keys.split(separator: "+").map(String.init)
                let last = parts.popLast() ?? ""
                entry.keyEquivalent = last == "Return" ? "\r" : last.lowercased()
                entry.keyEquivalentModifierMask = parts.contains("Shift") ? [.command, .shift] : [.command]
            }
            menu.addItem(entry)
        }
    }

    @objc func menuClick(_ sender: NSMenuItem) {
        if let id = sender.representedObject as? String { clicked(id) }
    }

    // MARK: App menu

    func buildMenu(_ template: [Dict]) {
        let bar = NSMenu()
        func add(_ title: String) -> NSMenu {
            let holder = NSMenuItem()
            let menu = NSMenu(title: title)
            holder.submenu = menu
            bar.addItem(holder)
            return menu
        }
        let app = add("Tomato Timer")
        app.addItem(withTitle: "About Tomato Timer", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        app.addItem(.separator())
        app.addItem(withTitle: "Hide Tomato Timer", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        app.addItem(withTitle: "Quit Tomato Timer", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")

        // Without an Edit menu, copy and paste do not work in text fields.
        let edit = add("Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")

        for group in template {
            if let items = group["submenu"] as? [Dict] { fill(add(group["label"] as? String ?? ""), items) }
        }
        NSApp.mainMenu = bar
    }

    // MARK: Shortcuts that work from any app (Option+Shift and a letter)

    func listenForShortcuts() {
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            var key = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                              nil, MemoryLayout<EventHotKeyID>.size, nil, &key)
            let number = key.id
            DispatchQueue.main.async {
                if let hit = delegate.hotKeys[number] { delegate.clicked("key." + hit.name) }
            }
            return noErr
        }, 1, &spec, nil, nil)
    }

    func addShortcut(_ keys: String) -> Bool {
        if hotKeys.values.contains(where: { $0.name == keys }) { return true }
        let codes = ["P": kVK_ANSI_P, "T": kVK_ANSI_T]
        guard let letter = keys.split(separator: "+").last, let code = codes[String(letter)] else { return false }
        let number = UInt32(hotKeys.count + 1)
        var ref: EventHotKeyRef?
        let status = RegisterEventHotKey(UInt32(code), UInt32(optionKey | shiftKey),
                                         EventHotKeyID(signature: OSType(0x544F4D54), id: number),
                                         GetApplicationEventTarget(), 0, &ref)
        guard status == noErr else { return false }
        hotKeys[number] = (keys, ref)
        return true
    }

    // MARK: Blocking

    func watchApps() {
        let center = NSWorkspace.shared.notificationCenter
        center.addObserver(self, selector: #selector(appLaunched(_:)),
                           name: NSWorkspace.didLaunchApplicationNotification, object: nil)
    }

    @objc func appLaunched(_ note: Notification) {
        if let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication { check(app) }
    }

    func setBlocking(_ rules: Dict) {
        stopGuards()
        denied = []
        blockRules = rules
        blockOn = rules["on"] as? Bool ?? false
        if blockOn { for app in NSWorkspace.shared.runningApplications { check(app) } }
    }

    // A browser gets its tabs watched. A blocked app gets closed.
    func check(_ app: NSRunningApplication) {
        guard blockOn, let id = app.bundleIdentifier else { return }
        if browsers.contains(id) { startGuard(id); return }
        let name = (app.localizedName ?? "").lowercased()
        for key in blockRules["sites"] as? [String] ?? [] {
            guard let matches = blockedApps[key] else { continue }
            if matches.contains(id.lowercased()) || matches.contains(name) {
                app.terminate()
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                    if !app.isTerminated { app.forceTerminate() }
                }
                tellPage("hit", app.localizedName ?? key)
                return
            }
        }
    }

    func startGuard(_ browser: String) {
        guard blockOn, guards[browser] == nil, !denied.contains(browser),
              let script = Bundle.main.path(forResource: "blocker", ofType: "js") else { return }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
        process.arguments = ["-l", "JavaScript", script, browser,
                             json(["sites": blockRules["sites"] as? [String] ?? [],
                                   "extra": blockRules["extra"] as? [String] ?? []] as Dict)]
        let output = Pipe() // osascript prints console.log to standard error
        process.standardError = output
        process.standardOutput = FileHandle.nullDevice
        output.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            if data.isEmpty { handle.readabilityHandler = nil; return }
            let lines = String(decoding: data, as: UTF8.self).split(separator: "\n").map(String.init)
            DispatchQueue.main.async { for line in lines { self?.guardSaid(line, browser) } }
        }
        process.terminationHandler = { [weak self] ended in
            DispatchQueue.main.async { self?.guardEnded(ended, browser) }
        }
        do {
            try process.run()
            guards[browser] = process
        } catch {
            NSLog("Could not start the blocker: %@", error.localizedDescription)
        }
    }

    func guardSaid(_ line: String, _ browser: String) {
        if line.hasPrefix("hit ") {
            tellPage("hit", String(line.dropFirst(4)))
        } else if line == "nojs" {
            tellPage("nojs", "")
        } else if line == "denied" {
            denied.insert(browser)
            let name = NSRunningApplication.runningApplications(withBundleIdentifier: browser).first?.localizedName
            tellPage("denied", name ?? "your browser")
        }
    }

    // If a watcher stops while its browser is still open, start it again.
    func guardEnded(_ process: Process, _ browser: String) {
        guard guards[browser] === process else { return }
        guards[browser] = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
            if !NSRunningApplication.runningApplications(withBundleIdentifier: browser).isEmpty { self.startGuard(browser) }
        }
    }

    func stopGuards() {
        let running = guards.values
        guards = [:]
        for process in running { process.terminate() }
    }

    func applicationWillTerminate(_ note: Notification) { stopGuards() }

    func tellPage(_ kind: String, _ name: String) {
        web.evaluateJavaScript("mac.blocked(\(json(kind)), \(json(name)))", completionHandler: nil)
    }

    // MARK: Alerts

    // Show the alert even when this app is in front.
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        done([.banner])
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                withCompletionHandler done: @escaping () -> Void) {
        DispatchQueue.main.async { self.showWindow() }
        done()
    }

    // MARK: Files

    func export(_ id: Int, _ file: Dict) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = file["filename"] as? String ?? "pomodoros.csv"
        panel.level = .modalPanel
        panel.begin { answer in
            guard answer == .OK, let url = panel.url else { return self.reply(id, nil, error: "Cancelled") }
            do {
                try Data((file["data"] as? String ?? "").utf8).write(to: url, options: .atomic)
                self.reply(id, nil)
            } catch {
                self.reply(id, nil, error: error.localizedDescription)
            }
        }
    }

    func loadSaved() {
        guard let data = try? Data(contentsOf: dataFile) else { return }
        if let found = (try? JSONSerialization.jsonObject(with: data)) as? [String: String] {
            saved = found
        } else { // keep a damaged file instead of writing over it
            let spare = dataFile.deletingPathExtension().appendingPathExtension("damaged-\(Int(Date().timeIntervalSince1970)).json")
            try? FileManager.default.moveItem(at: dataFile, to: spare)
        }
    }

    func writeSaved() {
        do {
            try FileManager.default.createDirectory(at: dataFile.deletingLastPathComponent(), withIntermediateDirectories: true)
            try JSONSerialization.data(withJSONObject: saved, options: [.prettyPrinted, .sortedKeys]).write(to: dataFile, options: .atomic)
        } catch {
            NSLog("Could not save: %@", error.localizedDescription)
        }
    }

    // MARK: Helpers

    func resource(_ name: String, _ type: String) -> String {
        guard let url = Bundle.main.url(forResource: name, withExtension: type),
              let text = try? String(contentsOf: url, encoding: .utf8) else {
            fatalError("Missing \(name).\(type) in the app. Download Tomato Timer again.")
        }
        return text
    }

    func number(_ value: Any?) -> CGFloat? {
        return (value as? NSNumber).map { CGFloat($0.doubleValue) }
    }

    func json(_ value: Any) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed]) else { return "null" }
        return String(decoding: data, as: UTF8.self)
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
// A menu bar app: lets the window appear over full-screen apps without switching spaces.
app.setActivationPolicy(.accessory)
app.run()
