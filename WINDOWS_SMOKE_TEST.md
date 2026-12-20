# Windows smoke test

A release check for Windfall on a real Windows 10/11 laptop. It has two parts:

1. An automated PowerShell script (`scripts/smoke-windows.ps1`) that measures the
   display layout, captures the virtual desktop, launches Windfall, checks
   per-monitor DPI behaviour and writes timestamped JSON and Markdown reports.
2. A manual checklist for the parts a script cannot judge: tray and menu, voice,
   screen capture, model connections, dry run, the auto-act loop, the panic
   stop, settings, crash bundle, updates and rollback.

Run all of it before calling a build release-ready.

## Requirements

- Windows 10 version 1809 (build 17763) or later, or Windows 11, 64-bit.
- WebView2 runtime (preinstalled on current Windows 11; the installer can add it).
- Windows PowerShell 5.1 or PowerShell 7.
- A microphone.
- The Windows build from CI (`windfall-windows-signed-<commit>` for a release,
  `windfall-windows-unsigned-test-<commit>` for a test build) or a local build
  from `npm run tauri build`.
- For provider tests: an API key for OpenAI, Anthropic, Gemini or OpenRouter, or
  a local Ollama server. No key is needed for the display script.

## Test build

CI publishes two clearly named artifacts on every push to `main`:

- `windfall-windows-unsigned-test-<sha>` (pushes and pull requests): labeled with
  `UNSIGNED-TEST-BUILD.txt` and `build-info.json` (`channel`:
  `unsigned-test-build`). SmartScreen warns; the in-app updater rejects its
  unsigned update feed on purpose.
- `windfall-windows-signed-<sha>` (tags `v*`): Authenticode-signed NSIS and MSI
  installers, plus `windfall-update.json` and `latest.json` signed with the
  Tauri updater key. A tag build fails instead of producing unsigned output if
  any signing credential is missing.

Recompute the hash of any build you download:

```powershell
Get-FileHash .\Windfall_<version>_x64-setup.exe -Algorithm SHA256
```

The value must equal `sha256` in the `windfall-update.json` attached beside the
installer. For a signed build also check:

```powershell
Get-AuthenticodeSignature .\Windfall_<version>_x64-setup.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
```

`Status` must be `Valid` and both certificates present.

## 1. Install and verify

Run the installer. It installs for the current user into
`%LOCALAPPDATA%\Windfall\windfall.exe` and adds a Start-menu shortcut (the desktop
shortcut is a checkbox on the installer's finish page).

On a signed build SmartScreen shows the publisher name from the certificate. On
an unsigned test build SmartScreen shows "Windows protected your PC": choose
**More info > Run anyway**. This is expected for test builds only; see
`SIGNING_SETUP.md`.

Launch Windfall and confirm the console opens with the "Windfall" heading, the
system-check panel and a **Run system check** button.

## 2. Automated display and DPI script

The script checks:

| Check id | What it proves |
| --- | --- |
| `os-version` | Windows build is 17763 or later |
| `display-environment` | Displays are physical monitors (EDID present, no virtual/remote adapter). Virtual or remote displays report `BLOCKED` and are never counted as physical validation; `-RequirePhysical` makes that `FAIL` |
| `scaling-supported` | Every monitor uses a standard Windows scale step (100-300%) |
| `scaling-expected` | Primary scale matches `-Scaling` (skipped with `-Scaling Any`) |
| `mixed-dpi` | At least two displays use different scale values (only with `-MixedDpi`) |
| `monitor-count` | Physical monitor count matches `-Monitors` (skipped with `-Monitors 0`) |
| `work-areas` | Each work area lies inside its monitor |
| `virtual-desktop-union` | Union of monitor bounds equals the virtual desktop |
| `virtual-desktop-capture` | A desktop capture covers the whole virtual desktop at physical pixels |
| `dpi-awareness` | The app process is per-monitor DPI aware (v1 or v2) |
| `app-binary` | The executable exists |
| `app-window` | Windfall launches and shows a visible window |
| `window-placement` | The window is reachable on a monitor |
| `app-per-monitor-dpi` | Moving the window to each monitor gives that monitor's DPI |
| `app-ui-bounds` | The window fits inside every monitor's work area (no clipping, not collapsed below 320x240) |

Every check and manual item ends with one of four statuses: `PASS`, `FAIL`,
`BLOCKED` (cannot be validated in this environment, for example a remote
desktop or virtual machine) or `NOT RUN` (skipped with `-SkipApp`, or a manual
item without a result). The overall status is `FAIL` if anything failed,
otherwise `BLOCKED` if anything was blocked, otherwise `NOT RUN` if anything was
not run, otherwise `PASS`.

Run it once per display configuration. From a clone of the repository:

```powershell
# Single display at 100%
powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Exe "$env:LOCALAPPDATA\Windfall\windfall.exe" -Scaling 100 -Monitors 1 -RequirePhysical -ReportPath "$env:USERPROFILE\Desktop\windfall-smoke-100.json"

# Single display at 150%
powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Exe "$env:LOCALAPPDATA\Windfall\windfall.exe" -Scaling 150 -Monitors 1 -RequirePhysical -ReportPath "$env:USERPROFILE\Desktop\windfall-smoke-150.json"

# Two or more extended physical displays, primary at 150% and another at 100%
powershell -ExecutionPolicy Bypass -File scripts\smoke-windows.ps1 -Exe "$env:LOCALAPPDATA\Windfall\windfall.exe" -Scaling 150 -Monitors 2 -MixedDpi -RequirePhysical -ReportPath "$env:USERPROFILE\Desktop\windfall-smoke-multi.json"
```

Each command writes two timestamped reports: the JSON at `-ReportPath` and a
Markdown report with the same base name (`.md`). Without `-ReportPath` the
name is `%TEMP%\windfall-smoke-report-<yyyyMMdd-HHmmss>.json` and `.md`.

Set the scale in **Settings > System > Display > Scale**. Sign out and back in if
Windows asks. For extended displays use **Display settings > Multiple displays >
Extend these displays**. Run the program on a physical laptop: a virtual
machine or Remote Desktop session reports `display-environment` as `BLOCKED`
(or `FAIL` with `-RequirePhysical`) because it is not a physical display.

| Parameter | Default | Meaning |
| --- | --- | --- |
| `-Exe` | `src-tauri\target\release\windfall.exe` in the repo | Path to `windfall.exe` |
| `-Scaling` | `Any` | Expected primary scale: `Any`, `100`, `125`, `150`, `175`, `200`, `225`, `250`, `300` |
| `-Monitors` | `0` | Expected physical monitor count; `0` skips the check |
| `-MixedDpi` | off | Require two or more different scaling values |
| `-SkipApp` | off | Only probe displays; app checks are reported `NOT RUN` |
| `-ManualResults` | none | JSON file with manual checklist statuses (see below) |
| `-RequirePhysical` | off | Report a virtual/remote environment as `FAIL` instead of `BLOCKED` |
| `-ReportPath` | timestamped file in `%TEMP%` | JSON report path; Markdown goes beside it |
| `-TimeoutSeconds` | `25` | Wait for the app window |

Expected result for a physical laptop run: every automated line prints `PASS`,
the last line is `Display smoke test has no failures.`, the exit code is `0`,
and both report files are written. Any `FAIL` line, exit code `1`, or a missing
report is a failure. A `BLOCKED` line means the run does not validate that item
(for example a virtual display) and must not be recorded as a physical pass.

### Recording the manual checklist in the report

Create `manual-results.json` next to the script (statuses are `PASS`, `FAIL`,
`BLOCKED` or `NOT RUN`; items you leave out are reported `NOT RUN`):

```json
{
  "M1": { "status": "PASS", "note": "version 0.1.0, bridge native" },
  "M2": { "status": "PASS", "note": "" },
  "M16": { "status": "PASS", "note": "signed feed installed; tampered feed rejected; rollback re-verified" }
}
```

Pass it with `-ManualResults .\manual-results.json`; the JSON and Markdown
reports then include all M1-M17 rows with their statuses and notes, and manual
`FAIL` entries make the script exit `1`.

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
| M16 | Updates | In a build made with `VITE_UPDATE_FEED` and a pinned updater key (CI build), click **Check updates** against a newer signed release. Then test a downgrade and a bad feed. | Newer version shown, **Download and install** appears and installs. A feed with a missing signature, a tampered checksum/metadata, a tampered installer or a signature from another key is rejected with an error. An older version is not offered as an update. After installing, the previous installer is offered as **Roll back to <version>** and is re-verified before launch. A first install from the standalone installer has no previous version to roll back to. |
| M17 | Uninstall | Settings > Apps > Windfall > Uninstall. | Shortcuts and app files are removed. |

## 4. Results log

Fill this table for each release candidate and keep the JSON and Markdown
reports with it.

| Run | Windows version (Settings > System > About) | Displays and scale | Result | Evidence / notes |
| --- | --- | --- | --- | --- |
| Display script, 100% single | | 1 physical display, 100% | Not run | Needs a real Windows laptop |
| Display script, 150% single | | 1 physical display, 150% | Not run | Needs a real Windows laptop |
| Display script, multi-monitor | | 2+ physical displays, mixed scale (`-MixedDpi`) | Not run | Needs a real Windows laptop |
| Manual checklist M1-M17 | | | Not run | Needs a real Windows laptop |

### Actual results to date

- 2026-12-20: GitHub Actions `windows-latest` runs (for example
  [50635332566](https://github.com/manav0-1/windfall/actions/runs/50635332566)):
  all steps passed, including the display smoke script. The runner has a single
  virtual 100% display; with the status model above its `display-environment`
  and `monitor-count` checks are `BLOCKED` for physical validation. This covers
  launch, window, capture and DPI awareness at 100% inside the virtual display,
  not physical multi-monitor validation.
- Local Linux checks are recorded in `RELEASE_READINESS.md` for each run; they
  do not exercise a desktop session.
- Not run: every row of the table above on a physical Windows 10/11 laptop at
  150% scaling and with multiple monitors. This is the remaining open item in
  `PLAN.md` Phase 4.

## 5. Evidence to send back

For each configuration, attach:

- the JSON report and the Markdown report written by the script, which record
  the timestamp, OS build, environment kind (physical/virtual), host and app DPI
  awareness, every monitor's bounds, work area and DPI, virtual desktop size,
  capture size, window rectangle, per-monitor DPI and work-area fit results, and
  the manual checklist statuses;
- the PowerShell console output showing each `PASS`/`FAIL`/`BLOCKED`/`NOT RUN`
  line and the exit code (`$LASTEXITCODE` after the run);
- the Settings > System > About Windows version.

## Troubleshooting

- **Script is blocked by execution policy**: call it as shown with
  `-ExecutionPolicy Bypass -File`.
- **`[BLOCKED] display-environment`**: you are on a virtual machine or Remote
  Desktop session. Run on the physical laptop.
- **`[FAIL] app-binary`**: the default path is the repo build. Pass the installed
  path with `-Exe "$env:LOCALAPPDATA\Windfall\windfall.exe"`.
- **`[FAIL] app-window` with "no visible window"**: install the WebView2 runtime
  or re-run the installer, then retry.
- **`[FAIL] scaling-expected`**: the primary display scale does not match
  `-Scaling`. Check **Display settings > Scale**, sign out and back in if asked.
- **`[FAIL] mixed-dpi`**: the displays use the same scale. Set different scales
  on the two displays in **Display settings**.
- **`[FAIL] app-ui-bounds`**: attach the JSON report; it lists the window
  rectangle and work area for each monitor and scale.
- **`[FAIL] app-per-monitor-dpi`**: attach the JSON report; it lists the expected
  and observed DPI for each monitor.
- **Microphone step fails or no transcription**: allow microphone access in
  **Settings > Privacy & security > Microphone** for desktop apps, and check the
  input device in **Sound settings**. Wording on older Windows 10 builds differs
  slightly.
