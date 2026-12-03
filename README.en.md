# Shutdown Timer · 定时关机助手

[简体中文](README.md) | **English**

A portable Windows utility for scheduled power actions: countdown / specific time / daily-or-weekly schedules that shut down, restart, sleep, hibernate, sign out, or lock the PC. A cancelable native warning appears before the action fires. The whole app is a single exe, and all data lives in a `data\` folder next to it.

> Stack: **Tauri 2 + Vue 3 + TypeScript + Element Plus** (components imported on demand).
> Visual direction: **light theme with a light-blue accent**, designed with the `frontend-design` approach — the signature element is an "eclipse countdown dial": on pale blue paper, an ink shadow slowly swallows the ring, and the ring is full when the action fires.

## Download

Grab the portable exe and the manual from [Releases](https://github.com/hunterlihao/shutdown-timer/releases/latest). No installation required — just run it.

## Features

- **Countdown**: days / hours / minutes / seconds, live countdown, pause and resume.
- **Specific time**: pick a future date and time.
- **Daily / weekly schedules**: choose weekdays plus a time; rolls to the next occurrence automatically.
- **Actions**: shutdown / restart / sleep / hibernate / sign out / lock (same as Win+L).
- **Pre-action warning**: a native window pops up 60 seconds before the action by default (configurable; 0 = no warning), with Cancel and Run now.
- **Tray resident**: closing the window moves the app to the tray; double-click or single-click the tray icon to reopen.
- **Autostart / single instance**: launching again just activates the running instance.
- **Portable**: everything in `data\` (one SQLite file + log). Delete the folder to uninstall.

## Low-memory design

Tauri + WebView2 is inherently heavier while a window is open, so the optimization targets the **tray state**, where the app spends almost all of its time:

1. **Destroy the WebView in tray state** (not hide): only the Rust process and the scheduler thread remain; the window is rebuilt on demand (~1s).
2. **The warning window is native Win32 + GDI**: no second WebView, appears instantly, adds < 15 MB, and works even when the main window is closed.
3. **Element Plus on-demand imports**: only the components and styles actually used are bundled.
4. All animation is CSS; no Framer Motion or similar heavy libraries.

Measured with `scripts/measure-memory.ps1` (`PrivateMemorySize64`):
- Tray idle (no WebView): target **≤ 40 MB**, measured **2.3 MB**
- Window open (incl. WebView2): target **≤ 220 MB**, measured **170.6 MB** (main process only 6.1 MB)

The settings page has a "keep window resident" switch: instant reopen, at the cost of about 80 MB while in the tray.

## Screenshots

![Main window](docs/images/main.png)

- Top: eclipse dial, next-task summary, run now / cancel / test warning.
- Middle: the "task timetable" — trigger time, type, action, time remaining, enable switch; each row can be paused, edited, or deleted.
- New task: an `Element Plus` dialog (type → duration/time/weekdays → action).
- Settings: warning seconds, sound, start minimized, close to tray, keep resident, autostart, default action, force close, data folder, version.

Design notes: [docs/design.md](docs/design.md) (Chinese).

## Development

```bat
pnpm install
pnpm dev            :: frontend dev server (use with pnpm tauri dev)
pnpm typecheck      :: strict vue-tsc
pnpm tauri dev      :: run the dev build
```

Build the portable release (offline cargo + unit tests + typecheck + release):

```powershell
pwsh -File scripts\build-portable.ps1
```

Output: `dist-portable\定时关机助手\定时关机助手.exe` plus `使用说明.txt`.

## Testing

```powershell
pwsh -File scripts\acceptance-test.ps1   # unit tests + typecheck + startup smoke + manual checklist
pwsh -File scripts\measure-memory.ps1    # memory measurement
```

`--dry-run` is a global switch: every power action is only logged, never executed. **Always use dry-run for automated verification.**

## Data and privacy

`data\` contains `data.db` (settings / tasks / history), `shutdown-timer.log`, and `webview\` (WebView2 runtime files). The app only loads bundled UI, makes no network requests, and uploads nothing. If the exe folder is not writable, data falls back to `%LOCALAPPDATA%\定时关机助手\data` and the settings page says so.

## Related open-source projects (design reference only; check each license before copying code)

- [yingming006/ShutdownTool](https://github.com/yingming006/ShutdownTool) — single-file C#, countdown, pause, pre-action popup, tray, single instance (MIT)
- [CurtisYan/winautoshutdown](https://github.com/CurtisYan/winautoshutdown) — same Tauri stack (MIT)
- [azheng0108/timer-shutdown-tool](https://github.com/azheng0108/timer-shutdown-tool) — task queue / history / multiple actions (MIT)
- [taylorflatt/windows-shutdown-timer](https://github.com/taylorflatt/windows-shutdown-timer), [viberSKY/AutoShutdown](https://github.com/viberSKY/AutoShutdown), [horacehylee/shutd](https://github.com/horacehylee/shutd)
- GitHub topics: [shutdown-timer](https://github.com/topics/shutdown-timer), [auto-shutdown](https://github.com/topics/auto-shutdown)

## Known limitations

- Windows 10/11 x64; requires the WebView2 runtime (preinstalled on Windows 11).
- Schedules only fire while the app is running; Windows Task Scheduler integration is not included yet.
- The app does not force elevation; under some enterprise policies shutting down may require running as administrator.
- Hibernate requires the feature to be enabled (`powercfg /hibernate on`).
- Tasks cannot fire while the system is asleep or off; if a trigger is missed, it runs immediately on wake (skipped and logged if more than 5 minutes late).
- If the exe lives in a folder marked with a **Low Mandatory Level** (some development sandboxes do this), Windows runs it at low integrity: tray registration is denied (error 5) and power privileges cannot be enabled (error 1314). The build script sets the shipped exe to Medium; running from a normal folder such as the Desktop is recommended.
- The binary is not code-signed, so SmartScreen may warn on first run.

## License

MIT — see [LICENSE](LICENSE).
