// Tomato Timer for Windows: a small native shell around Resources/index.html, the same page the Mac app uses.
// No console window.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod blocker;
#[cfg(windows)]
mod music;
mod page;
mod rules;
#[cfg(windows)]
mod system;

#[cfg(windows)]
fn main() {
    app::run();
}

// The page and blocking rules are plain code, so `cargo test` also works on a Mac or Linux.
// There, running it writes the page out, which is handy for checking it in a browser.
#[cfg(not(windows))]
fn main() {
    let _ = (rules::verdict, rules::blocked_app);
    print!("{}", page::html(&Default::default()));
}
