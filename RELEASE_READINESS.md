# Release readiness — 2026-12-20

Result: **BLOCKED** for a public signed release; all code and workflow work that
can be done without credentials and physical hardware is complete and passes
its checks. Nothing in this table is reported as PASS unless it was run.

## Status table

| Item | Status | Evidence / what is missing |
| --- | --- | --- |
| Console tests (`npm test`) | PASS | 2 files, 13 tests passed, exit 0 |
| Console build (`npm run build`, `tsc --noEmit && vite build`) | PASS | Built `dist/` successfully, exit 0 |
| Rust core tests (`cargo test --offline --manifest-path src-tauri/core/Cargo.toml`) | PASS | 47 passed, 0 failed — includes 9 new update/signature/rollback tests |
| Rust formatting (`cargo fmt --check`) | PASS | Clean after formatting |
| Clippy (`-D warnings`, Linux, core and shell) | PASS | No warnings |
| Tauri shell compile (`cargo check --offline` on Linux with GTK sysroot) | PASS | Finished `dev` profile |
| Workflow YAML parse | PASS | `yaml.safe_load` accepted `.github/workflows/windows-installer.yml` |
| Smoke script parse (`Parser::ParseFile` in PowerShell 7.7.1) | PASS | 4,681 tokens, 0 errors |
| Windows build on `windows-latest` | PASS | Run 50652998861 on `83dced5`: tests, NSIS/MSI build, signature-verification step (unsigned path), display smoke test and update-feed check all succeeded; signing/publish steps skipped without secrets |
| Windows compile of the new updater (cross-target locally) | NOT RUN | `x86_64-pc-windows-gnu` Rust target is not installed and `/opt/rustup` is read-only; CI `windows-latest` compiles it |
| Authenticode signing of NSIS and MSI | BLOCKED | `WINDOWS_CERTIFICATE` and `WINDOWS_CERTIFICATE_PASSWORD` not configured in GitHub |
| Signed updater feed (`windfall-update.json`, `latest.json`) | BLOCKED | `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `WINDFALL_UPDATER_PUBKEY` not configured in GitHub |
| Tagged release (`v*`) through CI | BLOCKED | Same credentials as above; a tag build now fails clearly and lists the missing names instead of publishing unsigned output |
| Updater end-to-end on Windows (signed update, tamper rejection, rollback) | NOT RUN | Needs a real signed release and a Windows machine; manual item M16 in `WINDOWS_SMOKE_TEST.md` |
| Physical display validation at 100% and 150% | BLOCKED | Needs a physical Windows 10/11 laptop; the `windows-latest` runner is a virtual display and reports `BLOCKED` for physical validation |
| Multi-monitor mixed-DPI validation (`-MixedDpi`) | BLOCKED | Needs a physical Windows 10/11 laptop with 2+ extended displays |
| Manual checklist M1-M17 | NOT RUN | Needs a real Windows 10/11 laptop |
| GitHub Actions Windows workflow on the new commit | PASS | https://github.com/manav0-1/windfall/actions/runs/50652998861 — success on `83dced5` |

## What changed to resolve the issues

1. **Update signing and verification** — `src-tauri/core/src/update.rs` now uses
   `minisign-verify` 0.2 (the Tauri updater's own library). Every feed requires
   metadata and installer signatures; missing, malformed, tampered or
   wrong-key signatures are rejected; downgrades are not offered; rollback only
   accepts a previously signature-verified installer and re-verifies it before
   launch. `src-tauri/src/updater.rs` pins the public key at build time
   (`WINDFALL_UPDATER_PUBKEY`, fallback `plugins.updater.pubkey`), fails closed
   when no key is pinned, and stores verified manifests beside downloads.
2. **Signing workflow** — `.github/workflows/windows-installer.yml` validates
   credentials per channel. Tag builds require the certificate and updater key
   and fail with the missing names if absent; pushes/PRs produce clearly labeled
   `unsigned-test` artifacts and an unsigned feed the app rejects. Signed builds
   verify Authenticode status, signer thumbprint and timestamp for NSIS and MSI,
   sign the canonical metadata with `tauri signer sign`, match the signature key
   id to the pinned public key, and publish only from a tag when both signing
   modes succeeded. Timestamp URL is HTTPS.
3. **Smoke tests** — `scripts/smoke-windows.ps1` gained PASS/FAIL/BLOCKED/NOT RUN
   statuses, physical vs virtual display detection, `-MixedDpi`,
   `-ManualResults`, `-RequirePhysical`, `-SkipApp`, UI work-area fit checks, and
   timestamped JSON + Markdown reports. `WINDOWS_SMOKE_TEST.md` documents all of
   it, including the M16 update/rollback procedure.
4. **Documentation** — `SIGNING_SETUP.md` covers secrets, key generation,
   verification rules, publishing and rotation.
5. **Recurring stored check errors** — see below.

## Recurring stored check errors

Two stored checks in the ML AI Code chat/check list keep failing before they run
anything:

- `Confirm why ... setup.exe was missing ... Then run a clean verification pass`
- `Investigate and resolve the 2 inconclusive items ... Run cargo test ...`

Their stored command is an English instruction sentence passed straight to
bash, so bash stops on line 1 with `syntax error near unexpected token '('`.
No repository change can make that text a valid command. They are stored in the
chat's check list, not in this repository (the repository has no configuration
for them), so they must be corrected or removed in the ML AI Code UI where they
were saved. Replace each with the concrete command it describes, for example:

```bash
cargo test --offline --manifest-path src-tauri/core/Cargo.toml
```

or

```bash
set -o pipefail; npm test 2>&1 | tail -6; npm run build 2>&1 | tail -3; cargo test --offline --manifest-path src-tauri/core/Cargo.toml 2>&1 | tail -3
```

The `src-tauri/target/x86_64-pc-windows-gnu/release/nsis/x64/setup.exe` path in
the first check was never a Tauri output; the NSIS installer is written to
`src-tauri/target/x86_64-pc-windows-gnu/release/bundle/nsis/Windfall_<version>_x64-setup.exe`
(or `src-tauri/target/release/bundle/nsis/` on a native Windows build).

## Exact steps to unblock the remaining items

1. Add the secrets/variable listed in `SIGNING_SETUP.md` under **Settings >
   Secrets and variables > Actions**: `WINDOWS_CERTIFICATE`,
   `WINDOWS_CERTIFICATE_PASSWORD`, `TAURI_SIGNING_PRIVATE_KEY`,
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and the `WINDFALL_UPDATER_PUBKEY`
   variable.
2. Push a tag `v*` (the workflow fails until step 1 is done, and will then build,
   sign, verify and publish NSIS + MSI + feeds).
3. On a physical Windows 10/11 laptop, run the three smoke commands in
   `WINDOWS_SMOKE_TEST.md`, complete M1-M17 into `manual-results.json`, and keep
   the JSON and Markdown reports.
