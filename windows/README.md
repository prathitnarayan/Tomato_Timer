# Tomato Timer for Windows

The same timer as the Mac app. The page (`Resources/index.html`) and `Resources/bridge.js` are shared, and this folder holds the Windows shell around them. Needs Windows 10 or 11, 64-bit.

## Install

Download `TomatoTimerSetup.exe` from the [latest release](../../../releases/latest) and open it. No admin password is needed. A tomato appears by the clock in the taskbar. If you don't see it, click the **^** arrow there and drag it out.

The app isn't signed with a paid certificate, so Windows may say **"Windows protected your PC"**. Click **More info**, then **Run anyway**.

## What is different from the Mac

| | Mac | Windows |
|---|---|---|
| Countdown | Text in the menu bar | Minutes on the tray icon, full time when you point at it |
| Shortcuts | ⌥ ⇧ P and ⌥ ⇧ T | Alt + Shift + P and Alt + Shift + T |
| Blocker | Checks every tab | Checks the open tab of each browser window |
| Browsers | Safari, Chrome, Edge, Brave, Arc, Vivaldi, Opera | Chrome, Edge, Brave, Firefox |
| Reels playing in the Instagram feed | Can pause them | Not possible. Instagram's Reels pages are still blocked |
| Corners | Rounded | Rounded on Windows 11, square on Windows 10 |

The blocker reads the address bar the way a screen reader does. When an address is blocked it types a new one and presses Enter, so a browser window may come to the front for a moment.

## Your data

Tasks, settings and history are in `%APPDATA%\Tomato Timer\data.json`. Uninstalling keeps that folder. If something goes wrong, `log.txt` next to it says what happened. It never holds your tasks or the sites you visit.

## Build it

On a Windows PC with [Rust](https://rustup.rs) and NSIS (`winget install NSIS.NSIS`):

```powershell
powershell -ExecutionPolicy Bypass -File windows\build.ps1
```

`cargo test` checks the blocking rules and the page, and works on a Mac too.

| File | What it is |
|---|---|
| `src/app.rs` | Window, tray icon, shortcuts, saved data, messages from the page |
| `src/windows.js` | Runs in the page: window edges, Ctrl shortcuts, tray picture |
| `src/page.rs` | Puts the page together and swaps the Mac wording |
| `src/rules.rs` | What to block. Keep it the same as `Resources/blocker.js` |
| `src/blocker.rs` | Reads and changes the address bar |
| `src/music.rs` | Spotify and Apple Music |
| `src/system.rs` | Glass, alerts, registry, save dialog |
| `installer.nsi` | The installer |
