// Watches browser windows while blocking is on. It reads the address bar through Windows UI
// Automation (what screen readers use), and when the address is blocked it types another one.
// Nothing is stored or sent anywhere. It sees the open tab of each window, not background tabs.
use crate::rules::{blocked_app, verdict, Rules};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{BOOL, BSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const BROWSERS: &[&str] = &["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe", "vivaldi.exe", "opera.exe", "arc.exe"];
// Store apps show their window through one of these.
const APP_HOSTS: &[&str] = &["applicationframehost.exe", "wwahost.exe", "netflix.exe", "primevideo.exe", "hotstar.exe", "jiohotstar.exe"];

pub fn start(rules: Arc<Mutex<Rules>>, hit: impl Fn(String) + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let automation: IUIAutomation = match crate::system::com(&CUIAutomation) {
            Ok(a) => a,
            Err(e) => return crate::system::log(&format!("blocker could not start: {e}")),
        };
        let mut watcher = Watcher { automation, bars: HashMap::new() };
        loop {
            std::thread::sleep(Duration::from_millis(700));
            // Copy the rules, so the window never waits for a slow browser.
            let now = {
                let r = rules.lock().unwrap();
                Rules { on: r.on, sites: r.sites.clone(), extra: r.extra.clone() }
            };
            if !now.on {
                watcher.bars.clear();
                continue;
            }
            for name in watcher.sweep(&now) {
                hit(name);
            }
        }
    });
}

struct Watcher {
    automation: IUIAutomation,
    bars: HashMap<isize, (Option<IUIAutomationElement>, Instant)>,
}

impl Watcher {
    unsafe fn sweep(&mut self, rules: &Rules) -> Vec<String> {
        let windows = visible_windows();
        self.bars.retain(|id, _| windows.iter().any(|w| w.0 as isize == *id));
        let mut hits = vec![];
        for hwnd in windows {
            let exe = program(hwnd);
            if BROWSERS.contains(&exe.as_str()) {
                hits.extend(self.browser(hwnd, rules));
            } else if APP_HOSTS.contains(&exe.as_str()) {
                hits.extend(close_app(hwnd, rules));
            }
        }
        hits
    }

    unsafe fn browser(&mut self, hwnd: HWND, rules: &Rules) -> Option<String> {
        let Some(bar) = self.address_bar(hwnd) else {
            // No address bar: a site installed as an app, or a full-screen video.
            if let Some(name) = close_app(hwnd, rules) {
                return Some(name);
            }
            let title = title(hwnd);
            let playing = ["Netflix", "Prime Video", "JioHotstar"].iter().any(|n| title.contains(n) && blocked_app(n, rules).is_some());
            if playing && GetForegroundWindow() == hwnd && full_screen(hwnd) {
                press(&[VK_ESCAPE]); // leaves full screen, so the next round can see the address
                self.bars.remove(&(hwnd.0 as isize));
            }
            return None;
        };
        let Ok(value) = bar.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) else {
            self.bars.remove(&(hwnd.0 as isize)); // the bar was rebuilt: find it again next round
            return None;
        };
        let address = value.CurrentValue().ok()?.to_string();
        let found = verdict(&address, rules)?;
        if bar.CurrentHasKeyboardFocus().is_ok_and(|f| f.as_bool()) {
            return None; // still typing
        }
        self.send_away(hwnd, &bar, &value, found.to).then_some(found.name)
    }

    // Puts the new address in the bar and presses Enter. Enter only goes to the window in front,
    // so this checks at the last moment that the right box really has the keyboard.
    unsafe fn send_away(&self, hwnd: HWND, bar: &IUIAutomationElement, value: &IUIAutomationValuePattern, to: &str) -> bool {
        if [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0) {
            return false; // a held key would change what Enter does: try again next round
        }
        let before = GetForegroundWindow();
        if before != hwnd && !bring_forward(hwnd) {
            return false;
        }
        let sent = bar.SetFocus().is_ok() && value.SetValue(&BSTR::from(to)).is_ok() && {
            std::thread::sleep(Duration::from_millis(60));
            let ready = GetForegroundWindow() == hwnd && bar.CurrentHasKeyboardFocus().is_ok_and(|f| f.as_bool());
            if ready {
                // End, then Delete: removes any ending the browser suggests from its history.
                press(&[VK_END, VK_DELETE, VK_RETURN]);
            }
            ready
        };
        if before != hwnd && !before.is_invalid() {
            std::thread::sleep(Duration::from_millis(120));
            bring_forward(before); // back to what you were doing
        }
        sent
    }

    unsafe fn address_bar(&mut self, hwnd: HWND) -> Option<IUIAutomationElement> {
        let id = hwnd.0 as isize;
        if let Some((bar, at)) = self.bars.get(&id) {
            match bar {
                // An old reference fails to answer once its window part is gone.
                Some(b) if b.CurrentProcessId().is_ok_and(|p| p != 0) && at.elapsed() < Duration::from_secs(60) => return Some(b.clone()),
                None if at.elapsed() < Duration::from_secs(2) => return None,
                _ => {}
            }
        }
        let bar = self.find_bar(hwnd);
        self.bars.insert(id, (bar.clone(), Instant::now()));
        bar
    }

    // Looks through the browser's own buttons and boxes, level by level. It never goes into the web
    // page: that would be slow, and would switch on the browser's screen reader mode.
    unsafe fn find_bar(&self, hwnd: HWND) -> Option<IUIAutomationElement> {
        let walker = self.automation.ControlViewWalker().ok()?;
        let mut level = vec![self.automation.ElementFromHandle(hwnd).ok()?];
        let (mut seen, mut spare) = (0, None);
        while !level.is_empty() && seen < 1500 {
            let mut next = vec![];
            for parent in level {
                let mut child = walker.GetFirstChildElement(&parent).ok();
                while let Some(c) = child {
                    seen += 1;
                    let kind = c.CurrentControlType().unwrap_or_default();
                    if kind == UIA_EditControlTypeId {
                        let class = c.CurrentClassName().unwrap_or_default().to_string();
                        let id = c.CurrentAutomationId().unwrap_or_default().to_string();
                        if class.contains("Omnibox") || id == "urlbar-input" || id == "urlFieldInput" {
                            return Some(c);
                        }
                        spare.get_or_insert(c.clone());
                    }
                    child = walker.GetNextSiblingElement(&c).ok();
                    if kind != UIA_DocumentControlTypeId && kind != UIA_TabControlTypeId {
                        next.push(c);
                    }
                }
            }
            level = next;
        }
        spare
    }
}

unsafe fn close_app(hwnd: HWND, rules: &Rules) -> Option<String> {
    let name = blocked_app(&title(hwnd), rules)?;
    PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).ok()?;
    Some(name.to_string())
}

unsafe fn visible_windows() -> Vec<HWND> {
    unsafe extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
        let list = &mut *(list.0 as *mut Vec<HWND>);
        if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && !hidden_by_windows(hwnd) && GetWindowTextLengthW(hwnd) > 0 {
            list.push(hwnd);
        }
        true.into()
    }
    let mut list = vec![];
    let _ = EnumWindows(Some(add), LPARAM(&mut list as *mut Vec<HWND> as isize));
    list
}

// On another virtual desktop, or a store app that is asleep.
unsafe fn hidden_by_windows(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok() && cloaked != 0
}

unsafe fn title(hwnd: HWND) -> String {
    let mut text = [0u16; 512];
    let n = GetWindowTextW(hwnd, &mut text);
    String::from_utf16_lossy(&text[..n as usize])
}

unsafe fn program(hwnd: HWND) -> String {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
    let (mut path, mut size) = ([0u16; 1024], 1024u32);
    let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut size);
    let _ = CloseHandle(process);
    if found.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&path[..size as usize]).rsplit('\\').next().unwrap_or("").to_lowercase()
}

pub unsafe fn full_screen(hwnd: HWND) -> bool {
    use windows::Win32::Graphics::Gdi::*;
    let (mut r, mut info) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
    if GetWindowRect(hwnd, &mut r).is_err() || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
        return false;
    }
    let m = info.rcMonitor;
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

// Windows only lets the program you are using change the front window, so borrow its input queue.
unsafe fn bring_forward(hwnd: HWND) -> bool {
    let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
    let me = GetCurrentThreadId();
    let joined = front != 0 && front != me && AttachThreadInput(me, front, true).as_bool();
    let _ = SetForegroundWindow(hwnd);
    if joined {
        let _ = AttachThreadInput(me, front, false);
    }
    std::thread::sleep(Duration::from_millis(40));
    GetForegroundWindow() == hwnd
}

unsafe fn press(keys: &[VIRTUAL_KEY]) {
    let key = |k: VIRTUAL_KEY, up: bool| {
        let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
        if matches!(k, VK_END | VK_DELETE) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() } } }
    };
    let list: Vec<INPUT> = keys.iter().flat_map(|k| [key(*k, false), key(*k, true)]).collect();
    SendInput(&list, size_of::<INPUT>() as i32);
}
