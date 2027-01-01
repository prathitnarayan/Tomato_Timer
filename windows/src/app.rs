// The window, the tray icon, shortcuts and the messages from the page. The Windows twin of Sources/main.swift.
use crate::rules::Rules;
use crate::{blocker, music, page, system};
use base64::Engine;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;
use tao::dpi::{LogicalSize, PhysicalPosition};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{ResizeDirection, Window, WindowBuilder};
use tray_icon::menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const CLASS: &str = "TomatoTimerWindow";
const WM_SECOND: u32 = WM_APP + 77; // from a second copy: 0 = show the window, 1 = quit
const HOME: &str = "tomato://localhost/";

enum Msg {
    Page(String),
    Reply(u64, Value, Option<String>),
    Blocked(String),
    Menu(String),
    ShortcutPressed(usize),
    TrayClick,
    TrayMenu,
    Show,
    Tick,
    PageStopped(bool),
    Quit,
}

static PROXY: OnceLock<Mutex<EventLoopProxy<Msg>>> = OnceLock::new();
fn tell(msg: Msg) {
    if let Some(p) = PROXY.get() {
        let _ = p.lock().unwrap().send_event(msg);
    }
}

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let quit = args.iter().any(|a| a == "--quit");
    let _ = std::fs::create_dir_all(system::data_dir());
    std::panic::set_hook(Box::new(|info| system::log(&format!("crashed: {info}"))));

    // One copy at a time. A second one only wakes the first ("--again" waits for it to close).
    let tries = if args.iter().any(|a| a == "--again") { 20 } else { 1 };
    for n in 1..=tries {
        let mutex = unsafe { CreateMutexW(None, false, w!("TomatoTimer.Single")) };
        if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            break; // the handle stays open until the app ends
        }
        if let Ok(m) = mutex {
            let _ = unsafe { CloseHandle(m) };
        }
        if n == tries {
            unsafe {
                if let Ok(first) = FindWindowW(&HSTRING::from(CLASS), None) {
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    let _ = PostMessageW(Some(first), WM_SECOND, WPARAM(quit as usize), LPARAM(0));
                }
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if quit {
        return;
    }
    if let Err(e) = start() {
        system::log(&format!("could not start: {e}"));
        if system::message(
            "Tomato Timer needs Microsoft Edge WebView2, which is missing or damaged on this PC. It is free and comes with Windows 11.\n\nOpen Microsoft's download page?",
            MB_YESNO | MB_ICONWARNING,
        ) {
            system::open("https://go.microsoft.com/fwlink/p/?LinkId=2124703");
        }
    }
}

fn start() -> Result<(), Box<dyn std::error::Error>> {
    system::register_alerts();
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let _ = PROXY.set(Mutex::new(event_loop.create_proxy()));

    let window = WindowBuilder::new()
        .with_title("Tomato Timer")
        .with_window_classname(CLASS)
        .with_inner_size(LogicalSize::new(300.0, 84.0))
        .with_decorations(false)
        .with_undecorated_shadow(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_maximizable(false)
        .with_visible(false)
        .build(&event_loop)?;
    let hwnd = HWND(window.hwnd() as *mut _);
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(window_proc), 1, 0);
        // Applies the "tool window" style now: see WM_STYLECHANGING below.
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE));
    }
    system::round_corners(hwnd);
    system::glass(hwnd, false);

    let saved = Arc::new(Mutex::new(load_saved()));
    let for_page = saved.clone();
    let mut context = WebContext::new(std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Tomato Timer").join("WebView2")));
    let web = WebViewBuilder::new_with_web_context(&mut context)
        // The page is put together on every load, so a reload starts from what is saved now.
        .with_custom_protocol("tomato".into(), move |_, _| {
            let body = page::html(&for_page.lock().unwrap()).into_bytes();
            wry::http::Response::builder().header("Content-Type", "text/html; charset=utf-8").body(Cow::from(body)).unwrap()
        })
        .with_https_scheme(true)
        .with_url(HOME)
        .with_transparent(true)
        .with_ipc_handler(|request| tell(Msg::Page(request.into_body())))
        // The page has no outside links. If it ever gets one, open it in the browser.
        .with_navigation_handler(|url| {
            let ours = url.starts_with("https://tomato.localhost") || url.starts_with("tomato:");
            if !ours && url.starts_with("http") {
                system::open(&url);
            }
            ours
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_hotkeys_zoom(false)
        // Keeps the timer and its sounds going while the window is hidden.
        .with_additional_browser_args(
            "--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding \
             --disable-backgrounding-occluded-windows --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion",
        )
        .build(&window)?;
    watch_page(&web);

    TrayIconEvent::set_event_handler(Some(|event| match event {
        TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } => match button {
            MouseButton::Left => tell(Msg::TrayClick),
            MouseButton::Right => tell(Msg::TrayMenu),
            _ => {}
        },
        _ => {}
    }));
    MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| tell(Msg::Menu(event.id.0)))));
    let tray = TrayIconBuilder::new()
        .with_tooltip("Tomato Timer")
        .with_icon(app_icon()?)
        .with_menu_on_left_click(false)
        .with_menu_on_right_click(false)
        .build()?;

    let rules = Arc::new(Mutex::new(Rules { on: false, sites: vec![], extra: vec![] }));
    blocker::start(rules.clone(), |name| tell(Msg::Blocked(name)));
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(500));
        tell(Msg::Tick);
    });

    let mut app = App {
        window, hwnd, web, tray, rules, saved,
        music: start_music(),
        tray_items: vec![], shortcuts: vec![], alerts: vec![],
        on_top: true, over_full: true, lowered: false,
    };
    app.place(&json!({ "width": 300, "height": 84, "anchor": "top_right", "margin": 20, "mini": true }));
    app.window.set_visible(true);

    event_loop.run(move |event, _, flow| {
        let _ = &context; // the page's storage must live as long as the app
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Msg::Quit) => *flow = ControlFlow::Exit,
            Event::UserEvent(msg) => app.handle(msg),
            // Alt+F4 hides the window. It stays in the tray.
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => app.window.set_visible(false),
            Event::WindowEvent { event: WindowEvent::ThemeChanged(_), .. } => system::glass(app.hwnd, false),
            _ => {}
        }
    })
}

struct App {
    window: Window,
    hwnd: HWND,
    web: WebView,
    tray: TrayIcon,
    rules: Arc<Mutex<Rules>>,
    saved: Arc<Mutex<BTreeMap<String, String>>>,
    music: mpsc::Sender<MusicJob>,
    tray_items: Vec<Value>,
    shortcuts: Vec<String>,
    alerts: Vec<windows::UI::Notifications::ToastNotification>,
    on_top: bool,
    over_full: bool,
    lowered: bool,
}

impl App {
    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Page(text) => self.from_page(&text),
            Msg::Reply(id, value, error) => self.reply(id, value, error),
            Msg::Blocked(name) => self.js(&format!("mac.blocked(\"hit\", {})", json!(name))),
            Msg::ShortcutPressed(n) => {
                if let Some(keys) = self.shortcuts.get(n) {
                    self.click(&format!("key.{keys}"));
                }
            }
            Msg::Menu(id) => match id.as_str() {
                "app.login" => {
                    if !system::set_open_at_login(!system::opens_at_login()) {
                        system::message("Windows did not allow this change. You can also add Tomato Timer in Settings, Apps, Startup.", MB_OK | MB_ICONWARNING);
                    }
                }
                "app.updates" => { system::open(system::RELEASES); }
                "app.quit" => tell(Msg::Quit),
                id => self.click(id),
            },
            Msg::TrayClick if self.window.is_visible() => self.window.set_visible(false),
            Msg::TrayClick | Msg::Show => self.show(),
            Msg::TrayMenu => self.tray_menu(),
            Msg::Tick => {
                self.js("window.mac && mac.tick()");
                self.respect_full_screen();
            }
            Msg::PageStopped(all) => {
                system::log(if all { "WebView2 closed, restarting" } else { "the page stopped, reloading" });
                if !all {
                    let _ = self.web.load_url("https://tomato.localhost/"); // what HOME becomes inside WebView2
                } else if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--again").spawn();
                    tell(Msg::Quit);
                }
            }
            Msg::Quit => {}
        }
    }

    fn js(&self, code: &str) {
        let _ = self.web.evaluate_script(code);
    }

    fn click(&self, id: &str) {
        self.js(&format!("mac.click({})", json!(id)));
    }

    fn reply(&self, id: u64, value: Value, error: Option<String>) {
        if id > 0 {
            self.js(&format!("mac.reply({id}, {value}, {})", json!(error)));
        }
    }

    fn show(&mut self) {
        self.window.set_visible(true);
        self.window.set_focus();
    }

    // ---- messages from the page (the same names as in main.swift) ----

    fn from_page(&mut self, text: &str) {
        let Ok(body) = serde_json::from_str::<Value>(text) else { return };
        let id = body["id"].as_u64().unwrap_or(0);
        let arg: Value = serde_json::from_str(body["arg"].as_str().unwrap_or("null")).unwrap_or_default();
        let word = arg.as_str().unwrap_or("");
        let mut answer = Value::Null;

        match body["name"].as_str().unwrap_or("") {
            "save" => {
                if let (Some(key), Some(value)) = (arg["key"].as_str(), arg["value"].as_str()) {
                    let mut saved = self.saved.lock().unwrap();
                    saved.insert(key.into(), value.into());
                    write_saved(&saved);
                }
            }
            "drag" if button_down() => { let _ = self.window.drag_window(); }
            "resize" if button_down() => {
                use ResizeDirection::*;
                let way = match word {
                    "n" => North, "s" => South, "e" => East, "w" => West,
                    "ne" => NorthEast, "nw" => NorthWest, "se" => SouthEast, _ => SouthWest,
                };
                let _ = self.window.drag_resize_window(way);
            }
            "drag" | "resize" => {} // the button is already up again
            "options" => {
                self.on_top = arg["alwaysOnTop"].as_bool().unwrap_or(true);
                self.lowered = false;
                self.window.set_always_on_top(self.on_top);
                answer = json!({ "applied": "now", "reloading": false, "options": arg });
            }
            "place" => {
                self.place(&arg);
                answer = Value::from(true);
            }
            // Positions are in real pixels both ways: the page only remembers them and gives them back.
            "bounds" => {
                let r = self.rect();
                answer = json!({ "x": r.left, "y": r.top, "width": r.right - r.left, "height": r.bottom - r.top });
            }
            "setBounds" => self.move_to(&arg),
            "show" => self.show(),
            "hide" => self.window.set_visible(false),
            "spaces" => self.over_full = arg["full"].as_bool().unwrap_or(true),
            "tray" => {
                let tip = arg["toolTip"].as_str().unwrap_or("Tomato Timer");
                let _ = self.tray.set_tooltip(Some(tip));
                if let Some(pixels) = arg["icon"].as_str().and_then(|t| base64::engine::general_purpose::STANDARD.decode(t).ok()) {
                    if let Ok(icon) = Icon::from_rgba(pixels, 32, 32) {
                        let _ = self.tray.set_icon(Some(icon));
                    }
                }
                self.tray_items = arg["menu"].as_array().cloned().unwrap_or_default();
                answer = Value::from(true);
            }
            "notify" => match system::alert(word, || tell(Msg::Show)) {
                Ok(alert) => {
                    self.alerts.push(alert);
                    if self.alerts.len() > 5 {
                        self.alerts.remove(0);
                    }
                }
                Err(e) => system::log(&format!("alert failed: {e}")),
            },
            "shortcut" => answer = Value::from(self.add_shortcut(word)),
            "manage" => { system::open("ms-settings:notifications"); }
            "block" => {
                let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
                *self.rules.lock().unwrap() = Rules { on: arg["on"].as_bool().unwrap_or(false), sites: list(&arg["sites"]), extra: list(&arg["extra"]) };
            }
            "music" => {
                let _ = self.music.send(MusicJob::Read(id));
                return;
            }
            "musicCmd" => {
                let text = |k: &str| arg[k].as_str().unwrap_or("").to_string();
                let _ = self.music.send(MusicJob::Command(id, text("app"), text("action")));
                return;
            }
            "musicOpen" => {
                let error = (!music::open(word)).then(|| "Not installed".to_string());
                return self.reply(id, Value::Null, error);
            }
            "export" => {
                let text = |k: &str| arg[k].as_str().unwrap_or("").to_string();
                let (owner, name, data) = (self.hwnd.0 as isize, text("filename"), text("data"));
                std::thread::spawn(move || tell(Msg::Reply(id, Value::Null, system::save_as(owner, &name, &data).err())));
                return;
            }
            other => return self.reply(id, Value::Null, Some(format!("Unknown call: {other}"))),
        }
        self.reply(id, answer, None);
    }

    // ---- window position, in real pixels (the page's sizes are multiplied by the screen's scale) ----

    fn rect(&self) -> RECT {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        r
    }

    fn place(&mut self, p: &Value) {
        let (old, area, scale) = (self.rect(), work_area(self.rect()), self.window.scale_factor());
        let size = |key: &str, now: i32| p[key].as_f64().map_or(now, |v| (v * scale).round() as i32);
        let w = size("width", old.right - old.left);
        let h = size("height", old.bottom - old.top).min(area.bottom - area.top);
        let (x, y) = if p["anchor"].is_string() {
            let margin = size("margin", 0); // only "top_right" is used
            (area.right - margin - w, area.top + margin)
        } else {
            (old.right - w, old.top) // keep the top right corner where it is
        };
        let widget = p["mini"].as_bool().unwrap_or(h < (200.0 * scale) as i32);
        WIDGET.store(widget, Relaxed);
        RATIO.store((h as f32 / w.max(1) as f32).to_bits(), Relaxed);
        self.set_rect(x, y, w, h);
    }

    fn move_to(&mut self, b: &Value) {
        let old = self.rect();
        let (w, h) = (old.right - old.left, old.bottom - old.top);
        let at = |key: &str, now: i32| b[key].as_f64().map_or(now, |v| v.round() as i32);
        let (right, y) = (at("x", old.left) + w, at("y", old.top));
        self.set_rect(right - w, y, w, h);
        // A screen with another scale resizes the window, so line up the right edge again.
        let now = self.rect();
        let (w2, h2) = (now.right - now.left, now.bottom - now.top);
        if w2 != w {
            self.set_rect(right - w2, y, w2, h2);
        }
    }

    fn set_rect(&self, x: i32, y: i32, w: i32, h: i32) {
        let a = work_area(RECT { left: x, top: y, right: x + w, bottom: y + h });
        let x = x.min(a.right - w).max(a.left);
        let y = y.min(a.bottom - h).max(a.top);
        let _ = unsafe { SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    // With "Show over full-screen apps" off, step behind a full-screen app and come back after it.
    fn respect_full_screen(&mut self) {
        let covered = self.on_top && !self.over_full && unsafe {
            let front = GetForegroundWindow();
            let mut class = [0u16; 64];
            let n = GetClassNameW(front, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            let desktop = matches!(class.as_str(), "Progman" | "WorkerW" | "");
            !desktop && front != self.hwnd && blocker::full_screen(front) && MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)
        };
        if covered != self.lowered {
            self.lowered = covered;
            self.window.set_always_on_top(self.on_top && !covered);
            if covered {
                let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            }
        }
    }

    // ---- tray ----

    // Built fresh each time it opens, from the last state the page sent.
    fn tray_menu(&mut self) {
        let menu = Menu::new();
        let line = || PredefinedMenuItem::separator();
        for item in &self.tray_items {
            let _ = if item["type"] == "separator" {
                menu.append(&line())
            } else {
                let text = item["label"].as_str().unwrap_or("").replace('&', "&&"); // one & underlines a letter
                menu.append(&MenuItem::with_id(item["id"].as_str().unwrap_or(""), text, item["enabled"].as_bool().unwrap_or(true), None))
            };
        }
        let _ = menu.append_items(&[
            &line(),
            &CheckMenuItem::with_id("app.login", "Open at login", true, system::opens_at_login(), None),
            &MenuItem::with_id("app.updates", "Check for updates…", true, None),
            &line(),
            &MenuItem::with_id("app.quit", "Quit Tomato Timer", true, None),
        ]);
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        // Shown by our own window: Windows closes a tray menu only if its owner is in front.
        unsafe { menu.show_context_menu_for_hwnd(self.tray.window_handle() as isize, Some(PhysicalPosition::new(at.x, at.y).into())) };
    }

    // ---- shortcuts that work from any app ----

    fn add_shortcut(&mut self, keys: &str) -> bool {
        if self.shortcuts.iter().any(|k| k == keys) {
            return true;
        }
        let Some(letter) = keys.rsplit('+').next().and_then(|k| k.bytes().next()).filter(u8::is_ascii_uppercase) else { return false };
        let number = self.shortcuts.len();
        let done = unsafe { RegisterHotKey(Some(self.hwnd), number as i32, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, letter as u32) };
        if done.is_ok() {
            self.shortcuts.push(keys.into());
        }
        done.is_ok()
    }
}

// ---- window messages the window library does not cover ----

static WIDGET: AtomicBool = AtomicBool::new(true);
static RATIO: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    let scale = || windows_scale(hwnd);
    match msg {
        WM_SECOND => tell(if wp.0 == 1 { Msg::Quit } else { Msg::Show }),
        WM_HOTKEY => tell(Msg::ShortcutPressed(wp.0)),
        WM_ENDSESSION => system::log("Windows is closing"),
        // A "tool window" has no taskbar button and shows on every virtual desktop.
        WM_STYLECHANGING if wp.0 as i32 == GWL_EXSTYLE.0 => {
            let style = &mut *(lp.0 as *mut STYLESTRUCT);
            style.styleNew = (style.styleNew | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
            return LRESULT(0);
        }
        WM_ENTERSIZEMOVE => system::glass(hwnd, true),
        WM_EXITSIZEMOVE => system::glass(hwnd, false),
        WM_GETMINMAXINFO => {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            let info = &mut *(lp.0 as *mut MINMAXINFO);
            let ratio = f32::from_bits(RATIO.load(Relaxed)) as f64;
            let (w, h) = if WIDGET.load(Relaxed) { (240.0, 240.0 * ratio) } else { (340.0, 480.0) };
            info.ptMinTrackSize = POINT { x: (w * scale()) as i32, y: (h * scale()) as i32 };
            return result;
        }
        // The widget keeps its shape when you pull an edge. The full timer resizes freely.
        WM_SIZING if WIDGET.load(Relaxed) => {
            let r = &mut *(lp.0 as *mut RECT);
            let ratio = f32::from_bits(RATIO.load(Relaxed)) as f64;
            let edge = wp.0 as u32;
            let pulled = if matches!(edge, WMSZ_TOP | WMSZ_BOTTOM) { (r.bottom - r.top) as f64 / ratio } else { (r.right - r.left) as f64 };
            let w = pulled.clamp(240.0 * scale(), 600.0 * scale());
            let (w, h) = (w.round() as i32, (w * ratio).round() as i32);
            if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) { r.left = r.right - w } else { r.right = r.left + w }
            if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) { r.top = r.bottom - h } else { r.bottom = r.top + h }
            return LRESULT(1);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

fn windows_scale(hwnd: HWND) -> f64 {
    let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 }
}

fn work_area(near: RECT) -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromRect(&near, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info.rcWork
}

fn button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 } // either, for left-handed mice
}

// WebView2 runs the page in other processes, and Windows can stop those.
fn watch_page(web: &WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(|_, args| {
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        if let Some(a) = args {
            unsafe { a.ProcessFailedKind(&mut kind)? };
        }
        match kind {
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => tell(Msg::PageStopped(true)),
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => tell(Msg::PageStopped(false)),
            _ => {} // it recovers from the others by itself
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe {
        let _ = web.webview().add_ProcessFailed(&handler, &mut token);
    }
}

// ---- music, on its own thread because players can be slow to answer ----

enum MusicJob {
    Read(u64),
    Command(u64, String, String),
}

fn start_music() -> mpsc::Sender<MusicJob> {
    let (send, jobs) = mpsc::channel();
    std::thread::spawn(move || {
        use windows::Win32::System::Com::*;
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut music = music::Music::default();
        for job in jobs {
            match job {
                MusicJob::Read(id) => tell(Msg::Reply(id, music.read(), None)),
                MusicJob::Command(id, app, action) => {
                    let error = music.command(&app, &action).err().map(|e| e.to_string());
                    tell(Msg::Reply(id, Value::Null, error));
                }
            }
        }
    });
    send
}

// ---- files ----

fn load_saved() -> BTreeMap<String, String> {
    let file = system::data_dir().join("data.json");
    let Ok(text) = std::fs::read(&file) else { return BTreeMap::new() };
    serde_json::from_slice(&text).unwrap_or_else(|_| {
        // Keep a damaged file instead of writing over it.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = std::fs::rename(&file, file.with_file_name(format!("data.damaged-{now}.json")));
        BTreeMap::new()
    })
}

// Writes a new file first and then swaps it in, so a crash halfway cannot damage the saved data.
fn write_saved(saved: &BTreeMap<String, String>) {
    let file = system::data_dir().join("data.json");
    let fresh = file.with_extension("json.new");
    let done = serde_json::to_vec_pretty(saved)
        .map_err(std::io::Error::from)
        .and_then(|data| std::fs::write(&fresh, data))
        .and_then(|_| std::fs::rename(&fresh, &file));
    if let Err(e) = done {
        system::log(&format!("could not save: {e}"));
    }
}

fn app_icon() -> Result<Icon, Box<dyn std::error::Error>> {
    let mut reader = png::Decoder::new(&include_bytes!("../icon.png")[..]).read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels)?;
    Ok(Icon::from_rgba(pixels, info.width, info.height)?)
}
