# Windfall — voice and screen operator for Windows

## Goal and users

Windfall is a desktop operator for people on Windows laptops who would rather say a job out loud than do the clicking. In the finished product you hold a key, say “reply to Priya’s email and attach the signed quote,” and Windfall reads the active screen, asks your chosen model for the next action, and clicks or types until the job is done. One key, `Ctrl+Alt+Esc`, stops everything immediately.

“Working” for Phase 1 means: the console installs and opens on Windows, the native menu and tray respond, the panic shortcut is registered, closing the window hides to the tray, window bounds persist, and the renderer can run one typed Rust command to show real machine readiness.

Design brief:
- Who: Windows laptop users who want hands-free control without giving up the kill switch.
- Screen job: the single console answers “is it ready, who is thinking, and how do I stop it?” in one glance.
- Mood: calm, mechanical, exact.
- Direction: editorial operator console — warm paper, ink, one safety-orange accent, large display type for the promise, dense tabular facts for the machine.
- Memorable thing: the oversized stop control and its physical keycap legend sit beside the live machine check, so safety and readiness are the first things you see.

## Scope

In scope for Phase 1:
- Tauri 2 desktop shell, React 19 + TypeScript renderer, Vite build.
- One console window; native app and Edit menus; tray icon; hide-on-close; graceful quit.
- Global `Ctrl+Alt+Esc` panic shortcut plus double-Esc inside the window.
- Window size, position and maximized state persisted across launches.
- One typed IPC command, `get_readiness`, returning platform, architecture, logical cores, version and shortcut registration.
- All five provider choices, with the pick saved on this PC. No keys are requested or stored yet.
- Windows NSIS/MSI packaging metadata and a `windows-latest` CI workflow.

Out of scope until later phases: microphone capture, speech-to-text, screen capture, UI Automation, model API calls, mouse/keyboard injection, key storage, settings, auto-update and code signing.

## Architecture

- **Shell: Tauri 2.13 (Rust).** Small binary, WebView2 instead of a bundled Chromium, and privileged work stays in Rust.
- **Renderer: React 19 + TypeScript + Vite 8.** One screen, no router, fonts self-hosted through Fontsource (Bricolage Grotesque for display, Instrument Sans for text).
- **Rust layout.** `src-tauri/src/lib.rs` owns commands, menu, tray, shortcut and window lifecycle. `src-tauri/core` is the platform-neutral crate (`windfall-core`) holding serialisable readiness logic so it can be unit-tested without GUI libraries; later automation logic belongs there too.
- **IPC surface (Phase 1).** One command, `get_readiness() -> Readiness` (camelCase JSON). Rust emits `windfall://stop` for the global shortcut and `windfall://menu` with `"check" | "stop"` for menu items. The renderer has no command that changes OS state.
- **Renderer bridge.** `src/bridge.ts` calls `invoke`/`listen` only when Tauri is present. The Vite dev server uses a clearly labelled preview response so the page can be inspected in a browser; a production browser build reports the desktop bridge as offline.
- **Security model.** Production CSP is `default-src 'self'` with scripts limited to self, no frames, no remote connections and IPC only. Capabilities are scoped to the `main` window and include only core defaults, visibility helpers and `window-state:default`. No filesystem, shell, process, HTTP or dialog permissions are granted. Dev CSP adds only localhost Vite HMR and inline bootstrap.
- **Native vs web.** Menus, tray, global shortcut, window state, quit and readiness are native. Layout, copy, provider selection and stop feedback are web UI. Later, auto-act must run in Rust so a frozen renderer cannot block the kill switch.
- **Provider secrets (Phase 2).** Keys go into Windows Credential Manager from the Rust side and are never kept in `localStorage`, logs or the repository. Calls will leave the machine from Rust only, never from the webview.
- **Storage.** `localStorage` holds only the non-secret provider id (`windfall.provider.v1`). Window bounds live in Tauri's window-state file.
- **Release.** `.github/workflows/windows-installer.yml` runs on `windows-latest` for version tags and manual dispatch: tests, Tauri build, upload `NSIS/*.exe` and `MSI/*.msi`. Code signing certificates are not in the repo.
- **Desktop shell config.** `src-tauri/tauri.conf.json` defines the single `main` window (1240x880, min 960x680), production and dev CSP, the `main-window` capability, and NSIS/MSI `currentUser` bundles. `src-tauri/capabilities/default.json` scopes permissions to `main` (core defaults, window show/hide/focus/unminimize, window state). `src-tauri/tauri.windows.conf.json` holds SHA-256 signing digest and timestamp settings with no certificate. Window-state flags and the menu, tray and global-shortcut setup live in `src-tauri/src/lib.rs`.
- **Update strategy.** Manual update check in the console (`src-tauri/src/updater.rs`): CI publishes `windfall-update.json` (version, installer URL, SHA-256, size) with the release and passes `VITE_UPDATE_FEED` from `github.repository` into the build; the app verifies the SHA-256 before saving the installer. Release signing uses CI secrets only; nothing certificate-shaped is stored in the repo.

## Risks and assumptions

- **Assumed:** “Act automatically” means no approval per click or keystroke; the panic shortcut is the control. Reversible guardrails can be added later without changing that default.
- **Assumed:** the product name is Windfall (a Windows-first nod to Freefall); the reference is used for behaviour, not copied code or branding.
- **Assumed:** target is 64-bit Windows 10/11 with the WebView2 runtime (installed by default on current Windows 11).
- **Biggest product risk:** letting a model drive real mouse and keyboard. Phase 3 must keep the stop path in Rust, cancel in-flight actions, and log every action locally.
- **Biggest delivery risk:** this workspace is Linux with no Windows desktop session, so native runtime behaviour (menu, tray, shortcut registration, WebView2 rendering) cannot be exercised here. CI on `windows-latest` and a real laptop smoke test are required before calling the desktop behaviour verified.
- **Signing:** unsigned installers will show a SmartScreen warning until a code-signing certificate is configured in CI.
- **Network:** provider calls and optional cloud speech need outbound HTTPS from the installed app; the Phase 1 shell itself makes no network calls.

## Phase 1: Desktop shell and operator console

Goal: an installable Windows console with a working stop path, real machine check and saved provider choice.

- [x] Tauri 2 + React/TS shell builds and the renderer tests pass.
- [x] Console screen: hero, stop control, live system check, five provider choices, runbook band.
- [x] Native menu, tray, hide-on-close, persisted window bounds and graceful quit.
- [x] Global `Ctrl+Alt+Esc` shortcut and double-Esc stop event wired to the console.
- [x] Typed `get_readiness` IPC with scoped capability and strict CSP; Rust core tests pass.
- [x] Windows packaging config and `windows-latest` installer workflow.
- [x] Windows executable and installer produced (cross-build here or via CI), with any unverified native behaviour stated plainly.
- **Built 2026-12-20 (cross-compiled on Linux with x86_64-pc-windows-gnu + NSIS 3.08):** `src-tauri/target/x86_64-pc-windows-gnu/release/windfall.exe` and `src-tauri/target/x86_64-pc-windows-gnu/release/bundle/nsis/Windfall_0.1.0_x64-setup.exe` (unsigned; `WebView2Loader.dll` sits beside the exe and is bundled by the installer). **Not run on Windows:** menu, tray, hide-on-close, window-state restore, tray/shortcut events and Credential Manager code compile for Windows but have not been exercised on a Windows machine.

Acceptance: launching the Windows app shows the Windfall console; “Stop everything,” double-Esc and the tray “Stop Everything” item raise the halt banner; “Run check again” refreshes real machine facts; the chosen provider survives a restart; the installer artifact exists.

## Phase 2: Voice, sight and model connections

Goal: ask a real question and see a correct next-step plan without any click being sent.

- [x] Push-to-talk capture with an on-device transcription path and a clear microphone indicator.
  - **Status 2026-12-20:** `src-tauri/src/recorder.rs` records 16 kHz mono PCM with winmm on push-to-talk press/release and transcribes on-device through System.Speech (`powershell`), never uploading audio; `src-tauri/core/src/voice.rs` builds the WAV container and rejects silence/long clips; the console shows a recording indicator and fills the task box from `windfall://transcript`. Not run on Windows.
- [x] Active-window capture plus UI Automation tree and screenshot, with the window name shown before planning.
  - **Status 2026-12-20:** GDI capture now covers the whole virtual desktop (multi-monitor), sets per-monitor DPI awareness, records the foreground process name and walks the active window's UI Automation control tree (`src-tauri/src/platform.rs`). Not run on Windows.
- [x] OpenAI, Anthropic, Gemini, OpenRouter and Ollama adapters in Rust; keys in Windows Credential Manager.
  - **Note:** adapters and redaction are covered by core tests; live provider calls and Credential Manager were not exercised on Windows.
- [x] Typed plan schema (one action at a time), prompt budget and redaction of obvious secrets.
- [x] Dry-run view showing the proposed action and its target, with no input injected.

Acceptance: on a Windows laptop, holding the talk key produces a transcript, a chosen provider returns “type this in the reply body” or “click Send,” and nothing is clicked yet.

## Phase 3: Hands and the auto-act loop

Goal: Windfall completes a multi-step task while the panic stop remains instant.

- [x] Rust `SendInput` and UI Automation actions: click, double-click, type, key chord, scroll, focus window.
  - **Status 2026-12-20:** click, double-click, type (with key-up), key chord (with key-up and stop check), signed scroll and focus window are implemented via `SendInput`; clicks and double-clicks resolve the named target through UI Automation (`uia_find_target`) and fall back to coordinates. Not run on Windows.
- [x] Agent loop: read screen, plan one action, act, re-read; stop on done, stuck, or uncertain target.
- [x] Panic stop cancels the loop and releases held keys; target under 250 ms from shortcut to halt.
  - **Note:** panic stop sets the flag, releases tracked held keys and aborts between steps and mid-chord; the 250 ms budget was not measured on Windows.
- [x] Local action journal and “what it did” view; no secrets or full screenshots retained by default.
  - **Note:** the journal is saved to app data (redacted, no screenshots) after each run; the support bundle shows it.
- [x] Dangerous-surface policy (payments, permanent deletes, credential prompts) with an explicit stop-and-ask exception if the user enables it.

Acceptance: a spoken task such as drafting a reply and attaching a local file completes unattended, and `Ctrl+Alt+Esc` halts it mid-action from any window.

## Phase 4: Laptop-ready release

Goal: a signed, updatable installer a non-developer can keep using.

- **Status 2026-12-20:** 3 of 5 Phase 4 items are checked. All Linux-runnable checks pass on the current source: `npm test` 13/13, `npm run build`, `cargo fmt --check`, Clippy with `-D warnings` on Linux and `x86_64-pc-windows-gnu`, `cargo check` on Linux and `x86_64-pc-windows-gnu`, `cargo test` core 41/41 and shell 0 tests. The `windows-latest` CI workflow now runs automatically on pushes and pull requests to `main` (`.github/workflows/windows-installer.yml`), so every pushed commit gets a check run; the push-triggered run 50634682731 on commit `4a45100` passed all steps (Rust and console tests, NSIS and MSI build, display smoke test, feed write, artifact upload), as did the earlier manual run 50627142058 on `bbdd9df`. The Windows exe (5,771,264 bytes) and NSIS installer (2,421,858 bytes) were rebuilt locally from this code at 11:40 UTC, unsigned. Open items: signed builds and the updater flow (no signing secrets configured, so CI skipped signing; updater never run on Windows), and the real-laptop smoke test at 150% scaling and with multiple monitors (see the last two bullets), which this Linux workspace cannot perform.

- [x] First-run onboarding: WebView2 check, microphone permission, provider test, shortcut conflict check.
  - **Status 2026-12-20:** checklist now checks WebView2 runtime (registry), microphone privacy consent (registry), that the panic and push-to-talk keys registered and do not conflict with each other or Windows-reserved keys (core `settings.rs`), and a live provider test request from the console (`test_provider`). Not run on Windows.
- [x] Settings for provider, model, push-to-talk key, launch at login and pause-on-battery.
  - **Status 2026-12-20:** provider, model, push-to-talk key, max steps, pause-on-battery, launch-at-login and allow-hazardous are saved from the console; launch at login is applied via the Windows Run registry key and pause-on-battery blocks runs on battery (both Windows-only, not yet run on Windows).
- [ ] Signed NSIS and MSI builds via CI; Tauri updater with signed manifest and rollback to previous installer.
  - **Status 2026-12-20 (open):** CI imports `WINDOWS_CERTIFICATE`/`WINDOWS_CERTIFICATE_PASSWORD`, signs NSIS/MSI with SHA-256 timestamping when set, publishes `windfall-update.json` (version, URL, SHA-256, size) and `latest.json` on tag pushes, and injects `VITE_UPDATE_FEED` from `github.repository` so the built console checks this repo's releases; `src-tauri/src/updater.rs` checks the HTTPS feed, verifies SHA-256 before writing the installer, and keeps the previous installer for rollback. A build without `VITE_UPDATE_FEED` shows "No update feed is configured in this build." instead of querying another repository. The console's "Download and install" button downloads the manifest's installer and calls `install_update` (`src-tauri/src/updater.rs`), which validates the file is inside the updater's own `updates` folder with the expected `Windfall_<version>_x64-setup.exe` name, records a rollback point to the current version's installer left there by an earlier download, runs the installer silently (`/S`) and exits the app after 2 s so it can replace the executable in place; rollback does the same for the recorded previous installer. On a first update from a manually installed build there is no previous installer in the `updates` folder, so no new rollback point is recorded for that step. MSI and NSIS were built on `windows-latest` by run 50627142058 (commit `bbdd9df`), unsigned because no signing secrets are set. None of the updater flow was run on Windows. The feed is integrity-checked by SHA-256 only and has no cryptographic signature (`latest.json` carries one only when `TAURI_SIGNING_PRIVATE_KEY` is set, and Windfall's updater does not read it). Signed artifacts remain unverified until the CI signing secrets exist; the installer built locally and the one from run 50614867755 are unsigned.
- [x] Crash and support bundle that excludes keys and screenshots.
  - **Status 2026-12-20:** `get_support_bundle` returns redacted journal plus environment header. A panic hook in `src-tauri/src/lib.rs` writes a redacted crash report (version, location, first 400 chars of the panic message) to `crash/last-crash.txt` in the app data folder via `src-tauri/core/src/crash.rs`, and the support bundle appends the latest report when present. Native OS-level crash dumps are not captured; crashes outside the Rust runtime (WebView2) are not caught. Not run on Windows.
- [ ] Windows 10/11, 100% and 150% display scaling, and multi-monitor smoke tests.
  - **Status 2026-12-20:** smoke harness added. `scripts/smoke-windows.ps1` checks the Windows build, every monitor's scale, the virtual desktop union and a physical-pixel virtual-desktop capture, launches `Windfall.exe`, and moves its window onto every monitor to confirm per-monitor DPI; it writes a JSON report and exits non-zero on failure, and CI runs it on `windows-latest` after the build. `src-tauri/core/src/display.rs` holds the same rules with 13 unit tests (100%, 150%, negative-origin multi-monitor, off-screen window, DPI-scaled capture), and onboarding's screen check plus the support bundle now record OS build, DPI awareness, monitor scales and virtual desktop size. The script parses cleanly with PowerShell 7.7.1 and its embedded C# compiles; the Windows release exe was rebuilt from the current code. Verified on `windows-latest` (run 50627142058, commit `bbdd9df`): the "Smoke-test displays on the Windows runner" step passed (one virtual monitor at 100%). Still open: running the 150% scaling and multi-monitor (mixed scaling) passes on a real Windows 10/11 laptop, which this Linux workspace cannot do. `WINDOWS_SMOKE_TEST.md` was added 2026-12-20 with the environment, display configurations, script parameters, manual checklist M1-M17, the results log (CI single-display 100% pass; 150% and multi-monitor rows still not run) and troubleshooting.

Acceptance: a new user downloads a signed installer, completes onboarding, updates to a newer version in place, and can uninstall without leftover shortcuts or startup entries. **Status 2026-12-20: not yet met** — the signed-installer and update-in-place parts are open, and none of the flow has been run on a real Windows laptop.

- **Uninstall check:** the stock Tauri NSIS uninstaller removes the desktop and Start menu shortcuts it created and runs `DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Windfall"` (confirmed in the generated `installer.nsi`), which matches the value written by `set_launch_at_login` in `src-tauri/src/engine.rs`. Not run on Windows.
