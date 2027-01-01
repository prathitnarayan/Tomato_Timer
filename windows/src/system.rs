// Small Windows jobs: files, registry, glass, alerts and the save dialog.
use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

pub const APP_ID: &str = "TomatoTimer.App";
pub const RELEASES: &str = match option_env!("TT_RELEASES_URL") {
    Some(url) => url,
    None => "https://github.com/prathitnarayan/Tomato_Timer/releases/latest",
};

pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Tomato Timer")
}

// Problems go to log.txt next to data.json. It never holds tasks or web addresses.
pub fn log(text: &str) {
    let file = data_dir().join("log.txt");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 200_000) {
        let _ = std::fs::remove_file(&file);
    }
    let t = unsafe { GetLocalTime() };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {text}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    }
}

pub fn open(target: &str) -> bool {
    let done = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL) };
    done.0 as usize > 32
}

pub fn message(text: &str, buttons: MESSAGEBOX_STYLE) -> bool {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Tomato Timer"), buttons | MB_SETFOREGROUND) == IDYES }
}

// ---- registry ----

fn set_text(key: &HSTRING, name: &HSTRING, value: &str) -> bool {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(wide.as_ptr() as *const c_void), wide.len() as u32 * 2) == ERROR_SUCCESS }
}

fn run_key() -> (HSTRING, HSTRING) {
    (r"Software\Microsoft\Windows\CurrentVersion\Run".into(), "Tomato Timer".into())
}

pub fn opens_at_login() -> bool {
    let (key, name) = run_key();
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

pub fn set_open_at_login(on: bool) -> bool {
    let (key, name) = run_key();
    if !on {
        return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) == ERROR_SUCCESS };
    }
    std::env::current_exe().is_ok_and(|exe| set_text(&key, &name, &format!("\"{}\"", exe.display())))
}

fn light_theme() -> bool {
    let (mut value, mut size) = (1u32, 4u32);
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD, None, Some(&mut value as *mut u32 as *mut c_void), Some(&mut size),
        );
    }
    value != 0
}

// ---- glass ----

// Windows 11's official acrylic turns solid whenever the window is not in front, which is nearly
// always for a floating widget. This older call keeps the blur on, and works on Windows 10 too.
// While the window moves it uses a cheaper blur, because acrylic can lag behind the mouse.
pub fn glass(hwnd: HWND, moving: bool) {
    #[repr(C)]
    struct Accent { state: u32, flags: u32, color: u32, animation: u32 }
    #[repr(C)]
    struct Attribute { id: u32, data: *mut c_void, size: usize }
    type Set = unsafe extern "system" fn(HWND, *mut Attribute) -> i32;

    let color = if light_theme() { 0x99E6ECFF } else { 0xA60C1230 }; // alpha, blue, green, red
    let mut accent = Accent { state: if moving { 3 } else { 4 }, flags: 2, color, animation: 0 };
    let mut attribute = Attribute { id: 19, data: &mut accent as *mut Accent as *mut c_void, size: size_of::<Accent>() };
    unsafe {
        if let Ok(user32) = GetModuleHandleW(w!("user32.dll")) {
            if let Some(f) = GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute")) {
                let set: Set = std::mem::transmute(f);
                set(hwnd, &mut attribute);
            }
        }
    }
}

pub fn round_corners(hwnd: HWND) {
    let round = DWMWCP_ROUND; // Windows 11 only, ignored on 10
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const c_void, 4);
    }
}

// ---- alerts ----

pub fn register_alerts() {
    let icon = data_dir().join("icon.png");
    let _ = std::fs::write(&icon, include_bytes!("../icon.png"));
    let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{APP_ID}"));
    set_text(&key, &"DisplayName".into(), "Tomato Timer");
    set_text(&key, &"IconUri".into(), &icon.display().to_string());
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_ID));
    }
}

// The page plays its own sound, so the alert is silent. The caller keeps the alert, or its click is lost.
pub fn alert(text: &str, clicked: impl Fn() + Send + 'static) -> windows::core::Result<ToastNotification> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(
        r#"<toast><visual><binding template="ToastGeneric"><text/></binding></visual><audio silent="true"/></toast>"#,
    ))?;
    let line = xml.GetElementsByTagName(&"text".into())?.Item(0)?;
    line.AppendChild(&xml.CreateTextNode(&HSTRING::from(text))?)?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.Activated(&windows::Foundation::TypedEventHandler::new(move |_, _| {
        clicked();
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
    Ok(toast)
}

// ---- save dialog (blocks, so it runs on its own thread) ----

pub fn save_as(owner: isize, name: &str, data: &str) -> Result<(), String> {
    let mut file = [0u16; 1024];
    for (to, from) in file.iter_mut().zip(name.encode_utf16().take(200)) {
        *to = from;
    }
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: HWND(owner as *mut c_void),
        lpstrFilter: w!("CSV file\0*.csv\0All files\0*.*\0"),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrDefExt: w!("csv"),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetSaveFileNameW(&mut ask) }.as_bool() {
        return Err("Cancelled".into());
    }
    let path = unsafe { PCWSTR(file.as_ptr()).to_string() }.map_err(|e| e.to_string())?;
    // The mark at the front makes Excel read names in Hindi and other scripts correctly.
    std::fs::write(path, format!("\u{feff}{data}")).map_err(|e| e.to_string())
}

pub fn com<T: Interface>(class: &windows::core::GUID) -> windows::core::Result<T> {
    use windows::Win32::System::Com::*;
    unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER) }
}
