<p align="center">
  <img src="docs/icon.png" width="128" alt="Tomato Timer icon">
</p>

<h1 align="center">Tomato Timer</h1>

<p align="center">
  A Pomodoro timer that floats on your Mac as a small glass widget,<br>
  counts down in the menu bar, and blocks Reels and Shorts while you focus.
</p>

<p align="center">
  <a href="../../releases/latest/download/TomatoTimer.dmg"><b>⬇ Download for macOS</b></a>
  &nbsp;·&nbsp;
  <a href="../../releases/latest/download/TomatoTimerSetup.exe"><b>⬇ Download for Windows</b></a>
</p>

<p align="center">
  <img src="docs/screenshot-widget.png" width="450" alt="The glass widget">
</p>

<p align="center">
  <img src="docs/screenshot-wide.png" width="800" alt="The full timer with a task list">
</p>

## What it does

- **Glass widget.** A small timer that stays above your windows, on every desktop and over full-screen apps. Drag it anywhere. Open it into the full timer with one click.
- **Menu bar countdown.** The time left sits in the menu bar, with start, pause, skip and reset in its menu.
- **Focus, short break, long break.** 25 / 5 / 15 minutes by default, all adjustable. A long break comes after every 4 pomodoros.
- **Tasks.** Add what you're studying and how many pomodoros it needs. Tomato Timer tells you roughly when you'll finish.
- **Distraction blocker.** While you focus, it closes Instagram Reels, YouTube Shorts, TikTok, Facebook Reels, Snapchat Spotlight, Netflix, Prime Video and JioHotstar, plus any sites you add. Instagram chats and normal YouTube stay open. Works in Safari, Chrome, Edge, Brave, Arc, Vivaldi and Opera.
- **Music.** Shows what's playing in Spotify or Apple Music, with play, pause and skip. It can start your music when focus starts and pause it on breaks.
- **Alerts and sounds.** Bell, chime or kitchen-timer alarm, plus optional brown, pink or white noise while you focus.
- **Report.** Pomodoros today, focus time, day streak, and a weekly chart. Export to CSV.
- **Shortcuts.** <kbd>⌥ ⇧ P</kbd> start or pause from any app. <kbd>⌥ ⇧ T</kbd> switch between widget and full timer.

## Install

On Windows, see [windows/README.md](windows/README.md). On a Mac:

1. [Download `TomatoTimer.dmg`](../../releases/latest/download/TomatoTimer.dmg).
2. Open it and drag **Tomato Timer** into **Applications**.
3. Open Tomato Timer from Applications. A tomato appears in the menu bar.

### "Apple could not verify Tomato Timer"

Tomato Timer is free and isn't signed with a paid Apple Developer certificate, so macOS asks you to confirm the first time:

1. Open Tomato Timer once and click **Done** on the warning.
2. Open **System Settings → Privacy & Security**, scroll down, and click **Open Anyway** next to Tomato Timer.
3. Confirm with your password or Touch ID.

You only do this once. If you prefer Terminal:

```bash
xattr -dr com.apple.quarantine "/Applications/Tomato Timer.app"
```

### Permissions it asks for

| Permission | Why |
|---|---|
| **Automation** (your browser) | To read the address of open tabs and send blocked ones away. Nothing is recorded. |
| **Automation** (Spotify / Music) | To show and control what's playing. |
| **Notifications** | To tell you when a pomodoro or break ends. |

You can change these anytime in System Settings → Privacy & Security → Automation. To pause Instagram videos that autoplay in the feed, also turn on *Allow JavaScript from Apple Events* in your browser (Safari: Develop menu; Chrome: View → Developer).

## Privacy

Tomato Timer works entirely on your Mac. No account, no analytics, no network requests. Your tasks, settings and history are saved in `~/Library/Application Support/Tomato Timer/data.json`. *Check for Updates* in the menu bar simply opens this page in your browser.

## Uninstall

Quit Tomato Timer from its menu bar icon, then drag it from Applications to the Bin. To remove your data too, delete `~/Library/Application Support/Tomato Timer`.

---

## Build it yourself

You need a Mac with Xcode or the Command Line Tools (`xcode-select --install`).

```bash
git clone https://github.com/<you>/tomato-timer.git
cd tomato-timer
./scripts/build.sh                      # makes build/Tomato Timer.app (universal)
open "build/Tomato Timer.app"
./scripts/package.sh                    # makes build/TomatoTimer.dmg and .zip
```

### How it's put together

| File | What it is |
|---|---|
| `Sources/main.swift` | The native shell: glass window, menu bar item, alerts, global shortcuts, saved data, blocker and music control. |
| `Resources/index.html` | The timer itself: UI, timer logic, tasks, report and settings. |
| `Resources/bridge.js` | Connects the page to the Swift side. |
| `Resources/blocker.js` | Watches one browser's tabs (run with `osascript`) while blocking is on. |
| `scripts/build.sh` | Compiles for Apple Silicon and Intel, makes the app bundle, signs it. |
| `scripts/package.sh` | Makes the `.dmg`, `.zip` and checksums. |
| `.github/workflows/release.yml` | Builds and publishes a release on GitHub's Macs. |
| `windows/` | The Windows app. It uses the same `index.html` and `bridge.js`. |
| `.github/workflows/release-windows.yml` | Builds the Windows installer for the same release. |

### Making a release

Push a version tag. GitHub builds the app on a Mac and attaches the DMG to a new release:

```bash
git tag v1.0.1
git push origin v1.0.1
```

The download link above always points to the latest release.

**Optional: signing and notarization.** With an Apple Developer account ($99/year), add these repository secrets and every release is signed and notarized, so it opens without the warning: `MACOS_CERT_P12` (base64 of your *Developer ID Application* .p12), `MACOS_CERT_PASSWORD`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` (an app-specific password). Without them, releases are ad-hoc signed.

## Credits

Fonts: [Figtree](https://github.com/erikdkennedy/figtree) and [Gabarito](https://github.com/naipefoundry/gabarito), both under the SIL Open Font License.

## License

[MIT](LICENSE)
