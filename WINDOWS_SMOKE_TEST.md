# Windows smoke test

A release check for Windfall on a real Windows 10/11 laptop. It has two parts:

1. An automated PowerShell script (`scripts/smoke-windows.ps1`) that measures the
   display layout, captures the virtual desktop, launches Windfall and checks
   per-monitor DPI behaviour.
2. A manual checklist for the parts a script cannot judge: tray and menu, voice,
   screen capture, model connections, dry run, the auto-act loop, the panic
   stop, settings, crash bundle and updates.

Run all of it before calling a build release-ready.

## Requirements

- Windows 10 version 1809 (build 17763) or later, or Windows 11, 64-bit.
- WebView2 runtime (preinstalled on current Windows 11; the installer can add it).
- Windows PowerShell 5.1 or PowerShell 7.
- A microphone.
- `Windfall_0.1.0_x64-setup.exe` (or a local build from `npm run tauri build`).
- For provider tests: an API key for OpenAI, Anthropic, Gemini or OpenRouter, or
  a local Ollama server. No key is needed for the display script.

## Test build

- Installer: `Windfall_0.1.0_x64-setup.exe` (2,421,858 bytes, SHA-256
  `3be197eee5d8c79abba927c3d4c13ad9568c69c7d144e0bc4043910944dd499f`)
- Executable: `windfall.exe` (5,771,264 bytes, SHA-256
  `79c134249f3ffd6fbd0043a40600c62b893e3d62284e4454931d3c6d138597bb`)

These are the Linux cross-build outputs from 2026-12-20 11:40 UTC, unsigned.

## 1. Install and verify

Download the installer, then in PowerShell:

```powershell
Get-FileHash .\Windfall_0.1.0_x64-setup.exe -Algorithm SHA256
```

Expected output starts with `3BE197EEE5D8C79ABBA927C3D4C13AD9568C69C7D144E0BC4043910944DD499F`.
Recompute the hash after any rebuild; the value above only matches the build in
the upload.

Run the installer. It installs for the current user into
`%LOCALAPPDATA%\Windfall\windfall.exe` and adds a Start-menu shortcut (the desktop
shortcut is a checkbox on the installer's finish page).

The installer is unsigned, so SmartScreen shows "Windows protected your PC":
choose **More info > Run anyway**. This is expected until a code-signing
certificate is configured (see `PLAN.md`, Signing status).

Launch Windfall and confirm the console opens with the "Windfall" heading, the
system-check panel and a **Run system check** button.

## 2. Automated display and DPI script

The script checks:

| Check id | What it proves |
| --- | --- |
| `os-version` | Windows build is 17763 or later |
| `scaling-supported` | Every monitor uses a standard Windows scale step (100-300%) |
| `scaling-expected` | Primary scale matches `-Scaling` (skipped with `-Scaling Any`) |
| `monitor-count` | Monitor count matches `-Monitors` (skipped with `-Monitors 0`) |
| `work-areas` | Each work area lies inside its monitor |
| `virtual-desktop-union` | Union of monitor bounds equals the virtual desktop |
| `virtual-desktop-capture` | A desktop capture covers the whole virtual desktop at physical pixels |
| `dpi-awareness` | The app process is per-monitor DPI aware (v1 or v2) |
| `app-binary` | The executable exists |
| `app-window` | Windfall launches and shows a visible window |
| `window-placement` | The window is reachable on a monitor |
| `app-per-monitor-dpi` | Moving the window to each monitor gives that monitor's DPI |

Run it once per display configuration. From a clone of the repository:

```powershell
# Single display at 100%
powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Exe "$env:LOCALAPPDATA\Windfall\windfall.exe" -Scaling 100 -Monitors 1 -ReportPath "$env:USERPROFILE\Desktop\windfall-smoke-100.json"

# Single display at 150%
powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Exe "$env:LOCALAPPDATA\Windfall\windfall.exe" -Scaling 150 -Monitors 1 -ReportPath "$env:USERPROFILE\Desktop\windfall-smoke-150.json"

# Two or more extended displays, primary at 150% and another at 100%
powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Exe "$env:LOCALAPPDATA\Windfall\windfall.exe" -Scaling 150 -Monitors 2 -ReportPath "$env:USERPROFILE\Desktop\windfall-smoke-multi.json"
```

Set the scale in **Settings > System > Display > Scale**. Sign out and back in if
Windows asks. For extended displays use **Display settings > Multiple displays >
Extend these displays**.

| Parameter | Default | Meaning |
| --- | --- | --- |
| `-Exe` | `src-tauri\target\release\windfall.exe` in the repo | Path to `windfall.exe` |
| `-Scaling` | `Any` | Expected primary scale: `Any`, `100`, `125`, `150`, `175`, `200`, `225`, `250`, `300` |
| `-Monitors` | `0` | Expected monitor count; `0` skips the check |
| `-SkipApp` | off | Only probe displays; do not launch Windfall |
| `-ReportPath` | `%TEMP%\windfall-smoke-report.json` | Where to write the JSON report |
| `-TimeoutSeconds` | `25` | Wait for the app window |

Expected result for each run: every line prints `PASS`, the last line is
`Display smoke test passed.`, the exit code is `0`, and the JSON report is
written. Any `FAIL` line, exit code `1`, or a missing report is a failure.

## 3. Manual checklist

Do these on the same laptop, with the console open. Record pass or fail and any
message shown.

| # | Area | Steps | Expected result |
| --- | --- | --- | --- |
| M1 | System check | Click **Run system check**. | OS label, 64-bit architecture, logical cores, version 0.1.0, panic shortcut `Ctrl + Alt + Esc` active, bridge `native`. |
| M2 | First-run setup | Click **Check setup**. | "Ready to run" with ticks for WebView2 runtime, provider key, model name, panic shortcut, push-to-talk key, no shortcut conflict, microphone, microphone permission and screen capture. |
| M3 | Provider key | Paste a key into "<provider> API key", click **Save key**, then **Test provider**. | Key is stored ("Saved in Windows Credential Manager"), provider answers the test. Restart the app: the key is still saved. |
| M4 | On-device voice | Click **What should Windfall do?**, hold the push-to-talk key, say "open notepad", release. | "Recording..." appears while held; after release the transcribed text replaces the goal text. No network request for audio. |
| M5 | Screen capture and dry run | With Notepad in front, type a goal such as "type hello into notepad", click **Dry run**. | "Next action (dry run)" shows one action (JSON). Nothing is clicked or typed. |
| M6 | Auto-act loop | Click **Run task** with a harmless goal in a scratch app. | Steps appear in the run report; loop ends with a stop reason (`done`, `stuck`, `uncertain` or `stopped`). |
| M7 | Panic stop, global | Start a multi-step task and press `Ctrl+Alt+Esc` from any app. | Loop stops at once; run report stop reason is `stopped`; held keys are released. |
| M8 | Panic stop, in-window | Start a task and press `Esc` twice quickly with Windfall focused. | Loop stops. Also check the **Stop everything** button and the tray menu **Stop Everything**. |
| M9 | Dangerous actions | Ask Windfall to permanently delete a file (keep "Allow payments and deletes" unchecked). | Run stops at the policy check; nothing is deleted. Tick the option, Save settings and repeat only if you accept the risk. |
| M10 | Tray and close | Close the window with X, then left-click and right-click the tray icon. | Closing hides to the tray; tray click restores the window; tray menu has **Stop Everything** and **Quit Windfall**; Quit exits cleanly. |
| M11 | Settings | Change model, push-to-talk key and max steps, click **Save settings**, restart. | Values persist after restart. |
| M12 | Launch at login | Tick **Launch at login**, click **Save settings**, check `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. | A Windfall value exists when on and is removed when off. |
| M13 | Pause on battery | Tick **Pause on battery**, unplug the charger, start a task. | The run refuses to start while on battery; it works again when plugged in. |
| M14 | Support bundle | Click **Support bundle**. | Redacted journal plus environment header; no keys or screenshots in the output. |
| M15 | Crash report | (Optional) trigger a crash in a test build, relaunch, open **Support bundle**. | A redacted crash entry appears; no secrets. |
| M16 | Updates | In a build made with `VITE_UPDATE_FEED` (CI build), click **Check updates** with a newer release published. | Newer version shown, **Download and install** appears. After installing, the previous installer is offered as **Roll back to <version>**. A first install from the standalone installer has no previous version to roll back to. |
| M17 | Uninstall | Settings > Apps > Windfall > Uninstall. | Shortcuts and app files are removed. |

## 4. Results log

Fill this table for each release candidate and keep the JSON reports with it.

| Run | Windows version (Settings > System > About) | Displays and scale | Result | Evidence / notes |
| --- | --- | --- | --- | --- |
| Display script, 100% single | | 1 display, 100% | Not run | Needs a real Windows laptop |
| Display script, 150% single | | 1 display, 150% | Not run | Needs a real Windows laptop |
| Display script, multi-monitor | | 2+ displays, mixed scale | Not run | Needs a real Windows laptop |
| Manual checklist M1-M17 | | | Not run | Needs a real Windows laptop |

### Actual results to date

- 2026-12-20: GitHub Actions `windows-latest`, run
  [50614867755](https://github.com/manav0-1/windfall/actions/runs/50614867755)
  on commit `d35dda9`: all steps passed, including "Smoke-test displays on the
  Windows runner" (`./scripts/smoke-windows.ps1 -Exe src-tauri/target/release/windfall.exe`).
  The runner has a single 100% virtual display, so this covers launch, window,
  capture and DPI awareness at 100%. It does not cover 150%, multiple physical
  monitors, or the manual checklist.
- Local Linux checks run on 2026-12-20 against the current source: `npm test`
  13 passed, `npm run build` passed, `cargo fmt --check` clean, Clippy clean on
  Linux and `x86_64-pc-windows-gnu` (`-D warnings`), `cargo check` passed both
  targets, `cargo test` 41 passed (core) and 0 tests (shell). These do not
  exercise a desktop session.
- Not run: every row of the table above on a physical Windows 10/11 laptop at
  150% scaling and with multiple monitors. This is the remaining open item in
  `PLAN.md` Phase 4.

## 5. Evidence to send back

For each configuration, attach:

- the JSON report (`-ReportPath`), which records OS build, host and app DPI
  awareness, every monitor's bounds, work area and DPI, virtual desktop size,
  capture size, window rectangle and per-monitor DPI results;
- the PowerShell console output showing each `PASS`/`FAIL` line and the exit
  code (`$LASTEXITCODE` after the run);
- for the manual checklist, a copy of the table with pass/fail and any error
  text, and the Settings > System > About Windows version.

## Troubleshooting

- **Script is blocked by execution policy**: call it as shown with
  `-ExecutionPolicy Bypass -File`.
- **`[FAIL] app-binary`**: the default path is the repo build. Pass the installed
  path with `-Exe "$env:LOCALAPPDATA\Windfall\windfall.exe"`.
- **`[FAIL] app-window` with "no visible window"**: install the WebView2 runtime
  or re-run the installer, then retry.
- **`[FAIL] scaling-expected`**: the primary display scale does not match
  `-Scaling`. Check **Display settings > Scale**, sign out and back in if asked.
- **`[FAIL] app-per-monitor-dpi`**: attach the JSON report; it lists the expected
  and observed DPI for each monitor.
- **Microphone step fails or no transcription**: allow microphone access in
  **Settings > Privacy & security > Microphone** for desktop apps, and check the
  input device in **Sound settings**. Wording on older Windows 10 builds differs
  slightly.
