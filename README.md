# Windfall

A voice and screen operator for Windows 10/11. You describe a job in words, Windfall reads the active window, asks a model for the next single action, and clicks, types or scrolls for you while `Ctrl+Alt+Esc` stays available as an instant stop.

Built with Tauri 2 (Rust shell) and React 19 + TypeScript. See `PLAN.md` for scope, phases and status.

## Requirements

- Windows 10 version 1809 (build 17763) or later, or Windows 11, 64-bit
- WebView2 runtime (preinstalled on current Windows 11)
- A microphone for push-to-talk
- A model provider: OpenAI, Anthropic, Gemini, OpenRouter, or a local Ollama server
- To build from source: Node.js 20.19+ or 22.12+, Rust 1.77.2+, the MSVC build tools and WebView2 (Tauri prerequisites)

## Install

From the installers built by `.github/workflows/windows-installer.yml` (GitHub Releases, the `Windows installer` workflow artifacts, or a local build): run `Windfall_0.1.0_x64-setup.exe`.

- It installs for the current user into `%LOCALAPPDATA%\Windfall\windfall.exe`.
- The installer is unsigned until signing secrets are configured, so SmartScreen shows "Windows protected your PC": choose **More info > Run anyway**.
- An MSI installer is produced by the same CI workflow on `windows-latest`.

## Build from source (Windows)

```powershell
npm install
npm run tauri dev      # development app with hot reload
npm run tauri build    # release exe plus NSIS and MSI installers under src-tauri\target\release\bundle\
```

Checks used in this repository:

```powershell
npm test               # renderer tests (vitest)
npm run build          # TypeScript check plus Vite build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml -p windfall-core
```

## First run

1. Start Windfall. The console shows the system check; click **Run system check** to confirm OS, architecture, panic shortcut `Ctrl + Alt + Esc` and native bridge.
2. Pick a provider, paste its API key and click **Save key**. Keys go to Windows Credential Manager, never to settings files. Click **Test provider**.
3. Hold the push-to-talk key, speak, and release: the text lands in **What should Windfall do?**.
4. Click **Dry run** to see the one action Windfall would take without clicking anything.
5. Click **Run task** to let it act, step by step. The run report lists each step and why it stopped. Press `Ctrl+Alt+Esc` (or `Esc` twice inside the window, the **Stop everything** button, or the tray's **Stop Everything**) to stop immediately.
6. Click **Check setup** for the full first-run checklist (WebView2, key, model, shortcuts, microphone, screen capture).

## Configuration

| Setting | Where | Notes |
| --- | --- | --- |
| Provider and model | Console provider list and **Model** field | Switching provider loads that provider's default model. |
| Provider API key | Console key field and **Save key** | Stored in Windows Credential Manager. |
| Push-to-talk key | Console **Push-to-talk key** | Must not conflict with the panic shortcut. |
| Max steps | Console **Max steps** | 1 to 50 actions per task. |
| Pause on battery | Console checkbox, then **Save settings** | Refuses to start a task while on battery. |
| Launch at login | Console checkbox, then **Save settings** | HKCU Run entry. |
| Allow payments and deletes | Console checkbox, then **Save settings** | Off by default; dangerous surfaces stop the run when off. |
| Update feed | `VITE_UPDATE_FEED` at build time | CI builds point it at `releases/latest/download/windfall-update.json`; without it **Check updates** reports that no feed is configured. |
| Settings and journal | `%APPDATA%\dev.windfall.desktop` (`settings.json`, `last-journal.json`) | The journal is redacted; screenshots are not stored. |

## Troubleshooting

- **SmartScreen blocks the installer**: expected for an unsigned build; **More info > Run anyway**. Configure signing secrets in CI to sign release builds.
- **Blank or missing window on launch**: install the WebView2 runtime and reinstall.
- **Push-to-talk records nothing**: allow microphone access for desktop apps in **Settings > Privacy & security > Microphone** and check the input device in **Sound settings**.
- **Provider test fails**: check the key with **Save key** again, confirm the model name for that provider, and that the machine can reach the provider's API (or that Ollama is running).
- **"No update feed is configured in this build"**: the build was made without `VITE_UPDATE_FEED`; use a CI build or set the variable.
- **Display scaling or multi-monitor problems**: run `scripts/smoke-windows.ps1` and follow `WINDOWS_SMOKE_TEST.md`.

## Documentation

- `PLAN.md` — goals, phases, status and open items
- `WINDOWS_SMOKE_TEST.md` — Windows 10/11, scaling and multi-monitor release checklist
- `scripts/smoke-windows.ps1` — automated display, DPI and launch smoke test

## Licence

No licence file is included in this repository.
