# Signing and release setup

How to sign Windfall's Windows installers and update feed, and exactly what
happens when the credentials are missing.

## What runs in CI

`.github/workflows/windows-installer.yml` builds NSIS and MSI installers on
`windows-latest` and distinguishes two channels:

| Ref | Channel | Authenticode | Updater feed | Artifact |
| --- | --- | --- | --- | --- |
| Push or pull request to `main` | `unsigned-test-build` | unsigned | unsigned | `windfall-windows-unsigned-test-<sha>` |
| Tag `v*` | `release` | **required**, verified as `Valid` with timestamp and the imported certificate thumbprint | **required**, installer and metadata signatures checked against the pinned public key | `windfall-windows-signed-<sha>` |

A tag build **fails** in the "Validate signing credentials" step, listing the
missing names, instead of producing unsigned release output:

```text
Production release v0.2.0 cannot be signed. Missing required signing credentials: ...
See SIGNING_SETUP.md.
```

Test builds keep working without any credentials. They are labeled with
`UNSIGNED-TEST-BUILD.txt`, `build-info.json` (`"channel": "unsigned-test-build"`),
an artifact name containing `unsigned-test`, and an update feed with empty
signatures that the app's updater rejects.

## Sign a standalone EXE for Windows testing

Use this path when Windows blocks the unsigned app and you have a Microsoft
Artifact Signing **Public Trust** profile. It signs only the standalone EXE.
The ordinary NSIS/MSI test artifact remains unsigned. No GitHub release is created.
A test profile or self-signed certificate cannot stand in for public trust.

1. Complete [Microsoft identity validation and profile setup](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart).
   Check eligibility and cost first. Keep the signing key in Azure.
2. In GitHub, create the `windfall-signing` environment, restrict deployments
   to the `main` branch, and configure a required reviewer before enabling signing.
3. Follow the [action's OIDC guide](https://github.com/Azure/artifact-signing-action/blob/v2.0.0/docs/OIDC.md).
   Give the Azure application only the **Artifact Signing Certificate Profile Signer**
   role on the intended profile. Configure its federated credential for the GitHub
   environment, using the exact subject shown by GitHub for this repository and
   environment. Use the GitHub Actions issuer and Azure token exchange audience.
4. Set these environment variables under GitHub Settings → Environments →
   windfall-signing. Do not add a password or private key for this path.

| Variable | Value |
| --- | --- |
| `AZURE_CLIENT_ID` | Federated app registration client ID |
| `AZURE_TENANT_ID` | Directory ID |
| `AZURE_SUBSCRIPTION_ID` | Subscription ID |
| `SIGNING_ENDPOINT` | Regional HTTPS endpoint from the Azure signing account |
| `SIGNING_ACCOUNT` | Signing account name |
| `SIGNING_PROFILE` | Public Trust certificate profile name |
| `SIGNING_PUBLISHER` | Exact expected Windows certificate subject, including CN and other attributes, from the approved profile |

5. Open [Windows installer](https://github.com/manav0-1/windfall/actions/workflows/windows-installer.yml).
   Select **Run workflow**, branch **main**, and enable **Sign and test standalone Windfall.exe**.
   Review the commit before approving the signing job. Only that job requests
   an OIDC token. It signs the executable from the same run after checking its hash.
6. Wait for **test-signed-app** to pass. A fresh runner rechecks the signature
   and launches the signed executable without access to the signing environment.
   Download `windfall-portable-signed-<sha>` and extract it. On the target PC,
   run the following from the repository root with the approved subject and path.

```powershell
$exe = 'C:\path\to\windfall.exe'
$publisher = 'REPLACE WITH APPROVED CERTIFICATE SUBJECT'
$verified = ./scripts/verify-windows-signature.ps1 -Path $exe -ExpectedPublisher $publisher
if ($verified.status -eq 'Valid') {
    ./scripts/smoke-windows.ps1 -Exe $exe
}
```

Do not run the unsigned staging artifact. A valid signature does not override
local application policies. A virtual runner cannot validate physical displays.

## Tagged release credentials

Add these under **Settings > Secrets and variables > Actions**:

| Name | Kind | Purpose |
| --- | --- | --- |
| `WINDOWS_CERTIFICATE` | Secret | Base64 of the code-signing PFX/P12 certificate (Code Signing EKU) |
| `WINDOWS_CERTIFICATE_PASSWORD` | Secret | Password of that PFX/P12 |
| `TAURI_SIGNING_PRIVATE_KEY` | Secret | Minisign update-signing private key (base64 text or path) |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Secret | Password chosen for the update-signing key |
| `WINDFALL_UPDATER_PUBKEY` | Repository variable (or secret) | Minisign public key pinned into the app at build time (`WINDFALL_UPDATER_PUBKEY`) |

The updater public key is not secret; storing it as a variable is recommended.
The private key and certificate files never belong in the repository.

## 1. Create the Authenticode certificate

Use a certificate from a public CA (or an internal CA trusted by your test
machines) with the Code Signing extended key usage. Export it as PFX/P12, then
encode it for the secret:

```powershell
$b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes("C:\secure\windfall-codesign.pfx"))
$b64 | Set-Clipboard
```

Paste that as `WINDOWS_CERTIFICATE` and the PFX password as
`WINDOWS_CERTIFICATE_PASSWORD`. The workflow imports the PFX into
`Cert:\CurrentUser\My`, signs NSIS and MSI with SHA-256 and the timestamp server
`https://timestamp.digicert.com` (`src-tauri/tauri.windows.conf.json`), then
checks the application and both installers with `Get-AuthenticodeSignature`: status must be `Valid`,
the signer thumbprint must match the imported certificate, and a timestamp must
be present.

## 2. Create the Tauri updater signing key

From the repository root:

```powershell
npm run tauri -- signer generate --write-keys "$env:USERPROFILE\.tauri\windfall.key"
```

Enter a password when prompted. The command writes the private key
(`windfall.key`) and a public key (`windfall.key.pub`). Store:

- the contents of `windfall.key` as `TAURI_SIGNING_PRIVATE_KEY`;
- the password as `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`;
- the entire single-line contents of `windfall.key.pub` as generated by Tauri as the `WINDFALL_UPDATER_PUBKEY` variable.

Keep both files in Tauri’s original encoding. CI verifies the feed and installer
with the same Rust verifier used by the desktop app before publication.

The workflow passes `WINDFALL_UPDATER_PUBKEY` to the build as a compile-time
environment variable. To bake it in for a local build:

```powershell
$env:WINDFALL_UPDATER_PUBKEY = "<base64 public key>"
npm run tauri build
```

Alternatively, put the same base64 string in `plugins.updater.pubkey` in
`src-tauri/tauri.conf.json`; the updater reads that as a fallback when the build
variable is absent. A build with neither refuses to check, download or install
updates ("this build has no trusted update signing key pinned").

## 3. How the updater verifies an update

`src-tauri/core/src/update.rs` performs the cryptographic checks with
`minisign-verify` (the library Tauri's own updater uses):

1. **Feed metadata** — `windfall-update.json` must contain `version`, `url`
   (https), `sha256` (64 hex), `size`, `signature` and `metadataSignature`.
   `metadataSignature` is a minisign signature over
   `windfall-update-v1\nversion=…\nurl=…\nsha256=…\nsize=…\n`, so version, URL,
   checksum and size cannot be changed without the signing key.
2. **Download** — the installer bytes must match `size` and `sha256`.
3. **Installer** — `signature` (the `.sig` produced by Tauri for the installer)
   must verify over the installer bytes against the pinned public key.
4. **Downgrades** — only a manifest with a higher version is offered as an
   update; older or equal versions are `UpToDate`.
5. **Rollback** — the record stores the previous installer's verified manifest;
   rollback re-checks manifest metadata, size, SHA-256 and the installer
   signature before launching it. A legacy or missing manifest refuses rollback.

Missing signatures, an empty key, malformed signatures, a signature from
another key, tampered installer bytes or tampered metadata are all rejected.
Windows may block unsigned test builds. The updater rejects their feed.

## 4. What CI publishes

On a signed tag build the workflow writes and validates:

- `windfall-update.json` — version, URL for the tagged/commit release, SHA-256,
  size, installer `signature`, and `metadataSignature` (signed by
  `tauri signer sign windfall-update.meta`);
- `latest.json` — Tauri updater format with the same `signature` and URL;
- `installer-signatures.json` — Authenticode status, signer and timestamp per
  installer;
- `update-feed-check.json` — checksum match, signature presence and whether the
  updater will trust the feed;
- `windfall-smoke-report.json` / `.md` — display smoke report.

On a matching version tag push the release step refuses to run unless the build channel is a
release and both installer and updater signing are true, then attaches the NSIS
and MSI installers, `.exe.sig`, both feeds and the verification reports to a
GitHub release.

## 5. Rotating or replacing a key

Generate a new key, update the secrets/variable, publish a release built with
the new public key pinned, and only then retire the old key. Installed builds can
only verify updates signed by the key they were built with, so a key change
needs one release signed by the old key or a manual reinstall.

## Local checks

```powershell
cargo test --manifest-path src-tauri/core/Cargo.toml -p windfall-core
```

The `update::tests` suite uses isolated test-only keypairs (not secrets) and
covers valid prehashed and legacy signatures, missing and malformed signatures,
tampered installers, metadata tampering, wrong keys, downgrade prevention and
rollback re-verification.
