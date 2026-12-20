use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Published release feed (`windfall-update.json`). `signature` is the minisign
/// signature of the installer file; `metadata_signature` is the minisign
/// signature of `canonical_metadata(manifest)` so version, URL, size and
/// checksum cannot be swapped without the release signing key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseManifest {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub metadata_signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    UpToDate,
    Available(ReleaseManifest),
}

/// Bytes signed by `metadata_signature`. Keep this format in sync with the
/// release workflow that signs `windfall-update.meta`.
pub fn canonical_metadata(manifest: &ReleaseManifest) -> String {
    format!(
        "windfall-update-v1\nversion={}\nurl={}\nsha256={}\nsize={}\n",
        manifest.version, manifest.url, manifest.sha256, manifest.size
    )
}

pub fn check(current_version: &str, manifest: &ReleaseManifest) -> Result<UpdateCheck, String> {
    if parse_version(&manifest.version).is_none() {
        return Err(format!(
            "manifest version \"{}\" is not a version",
            manifest.version
        ));
    }
    if manifest.url.trim().is_empty() || !manifest.url.starts_with("https://") {
        return Err("update URL must use https".into());
    }
    if manifest.sha256.len() != 64 || !manifest.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("update checksum must be 64 hex characters".into());
    }
    if manifest.size == 0 {
        return Err("update size is zero".into());
    }
    if manifest.signature.trim().is_empty() {
        return Err("update manifest is missing the installer signature".into());
    }
    if manifest.metadata_signature.trim().is_empty() {
        return Err("update manifest is missing the metadata signature".into());
    }
    let current = parse_version(current_version).ok_or("current version is not parseable")?;
    let next = parse_version(&manifest.version).unwrap();
    // A manifest for the current or an older version is never offered as an
    // update, so a downgrade can only happen through the explicit rollback path.
    if next > current {
        Ok(UpdateCheck::Available(manifest.clone()))
    } else {
        Ok(UpdateCheck::UpToDate)
    }
}

/// Direct IPC calls must obey the same version policy as discovery.
pub fn require_upgrade(current: &str, manifest: &ReleaseManifest) -> Result<(), String> {
    match check(current, manifest)? {
        UpdateCheck::Available(_) => Ok(()),
        UpdateCheck::UpToDate => Err("Update must be newer than the running version.".into()),
    }
}

// Tauri wraps the entire minisign text (including comments) in base64.
fn tauri_text(encoded: &str) -> Result<String, String> {
    let bytes = STANDARD.decode(encoded.trim()).map_err(|_| "invalid Tauri base64")?;
    String::from_utf8(bytes).map_err(|_| "invalid Tauri signature text".into())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Verifies a detached minisign signature (standard or prehashed mode) against
/// the trusted public key embedded in the application.
pub fn verify_signature(data: &[u8], signature: &str, pubkey_base64: &str) -> Result<(), String> {
    let pubkey_text = pubkey_base64.trim();
    if pubkey_text.is_empty() {
        return Err("no trusted update signing key is configured in this build".into());
    }
    if signature.trim().is_empty() {
        return Err("update signature is missing".into());
    }
    let public_key = match PublicKey::from_base64(pubkey_text) {
        Ok(key) => key,
        Err(_) => PublicKey::decode(&tauri_text(pubkey_text)?)
            .map_err(|e| format!("trusted update signing key is invalid: {e}"))?,
    };
    let decoded = match Signature::decode(signature) {
        Ok(sig) => sig,
        Err(_) => Signature::decode(&tauri_text(signature)?)
            .map_err(|e| format!("update signature is malformed: {e}"))?,
    };
    public_key
        .verify(data, &decoded, true)
        .map_err(|e| format!("update signature verification failed: {e}"))
}

/// Authenticates the manifest metadata (version, URL, checksum, size) against
/// the trusted update signing key.
pub fn verify_manifest(manifest: &ReleaseManifest, pubkey_base64: &str) -> Result<(), String> {
    check("0.0.0", manifest)?;
    verify_signature(
        canonical_metadata(manifest).as_bytes(),
        &manifest.metadata_signature,
        pubkey_base64,
    )
    .map_err(|e| format!("update manifest metadata is not trusted: {e}"))
}

/// Full verification of a downloaded installer: size, SHA-256 and both
/// minisign signatures against the trusted public key.
pub fn verify_download(
    manifest: &ReleaseManifest,
    bytes: &[u8],
    pubkey_base64: &str,
) -> Result<(), String> {
    verify_manifest(manifest, pubkey_base64)?;
    if bytes.len() as u64 != manifest.size {
        return Err(format!(
            "download size {} does not match manifest {}",
            bytes.len(),
            manifest.size
        ));
    }
    let actual = sha256_hex(bytes);
    if !actual.eq_ignore_ascii_case(&manifest.sha256) {
        return Err("download checksum does not match manifest".into());
    }
    verify_signature(bytes, &manifest.signature, pubkey_base64)
        .map_err(|e| format!("installer signature is not trusted: {e}"))
}

/// Reads the update feed published by the release workflow (`windfall-update.json`).
pub fn parse_feed(raw: &str) -> Result<ReleaseManifest, String> {
    let manifest: ReleaseManifest =
        serde_json::from_str(raw).map_err(|e| format!("update feed is not valid JSON: {e}"))?;
    check("0.0.0", &manifest)?;
    Ok(manifest)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackRecord {
    pub current_version: String,
    pub previous_version: String,
    pub previous_installer: String,
    #[serde(default)]
    pub previous_manifest: Option<ReleaseManifest>,
}

/// Remembers the installer that was replaced so a bad update can be rolled back.
/// Only a previously signature-verified installer is kept as the rollback point.
pub fn record_update(
    existing: Option<&RollbackRecord>,
    current_version: &str,
    current_installer: &str,
    next_version: &str,
    previous_manifest: Option<ReleaseManifest>,
) -> RollbackRecord {
    let (previous_version, previous_installer, previous_manifest) = match existing {
        Some(record)
            if record.previous_manifest.is_some()
                && !record.previous_installer.trim().is_empty()
                && std::path::Path::new(record.previous_installer.trim()).exists() =>
        {
            (
                record.previous_version.clone(),
                record.previous_installer.clone(),
                record.previous_manifest.clone(),
            )
        }
        _ => (
            current_version.to_string(),
            current_installer.to_string(),
            previous_manifest,
        ),
    };
    RollbackRecord {
        current_version: next_version.to_string(),
        previous_version,
        previous_installer,
        previous_manifest,
    }
}

/// File name the updater stores a downloaded installer under.
pub fn installer_file_name(version: &str) -> String {
    format!("Windfall_{version}_x64-setup.exe")
}

pub fn rollback_installer(record: &RollbackRecord) -> Result<&str, String> {
    let path = record.previous_installer.trim();
    if path.is_empty() {
        return Err("no previous installer was recorded".into());
    }
    if record.previous_manifest.is_none() {
        return Err("previous installer was not signature-verified".into());
    }
    if !std::path::Path::new(path).exists() {
        return Err(format!("previous installer is missing: {path}"));
    }
    Ok(path)
}

/// Re-verifies a recorded rollback installer before it is launched.
pub fn verify_rollback_installer(
    record: &RollbackRecord,
    pubkey_base64: &str,
) -> Result<String, String> {
    let path = rollback_installer(record)?;
    let manifest = record
        .previous_manifest
        .as_ref()
        .ok_or("previous installer was not signature-verified")?;
    if manifest.version != record.previous_version {
        return Err("rollback record does not match the verified previous manifest".into());
    }
    let bytes =
        std::fs::read(path).map_err(|e| format!("could not read rollback installer: {e}"))?;
    verify_download(manifest, &bytes, pubkey_base64)?;
    Ok(path.to_string())
}

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut component = || {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        part.parse::<u64>().ok()
    };
    let version = (component()?, component()?, component()?);
    parts.next().is_none().then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Isolated TEST-ONLY keypairs and signatures. They are not secrets and must
    // never be configured in a production build.
    const TEST_PUBKEY: &str = "RWRXRlRFU1QwMXm1Vi6P5lT5QHixEuipi6eQH4U65pW+1+DjkQutBJZk";
    const OTHER_PUBKEY: &str = "RWRXRlRFU1QwMefxYqEL7FWa/qGV5NzoS2lWjV0ssJY+tEbAaF4rF/Lw";
    const INSTALLER: &[u8] = b"windfall test installer payload v0.2.0";
    const INSTALLER_SIG_PREHASHED: &str = "untrusted comment: TEST KEY ONLY - isolated test vector\nRURXRlRFU1QwMb5pVFo4Svln7nKZEVB5h66WsV4oy0XEmRZhqSOfycHVoCQJShFgh7mm2ann8jrh9KWVVTpOhaMinIHS9zxAYA8=\ntrusted comment: timestamp:1700000000\tfile:test\tprehashed\ndHtfubOJujRczwqHS1jLAdGO9wdBWF3rPBu8IEUIqgh2zOE4uPbC7CUSc390wJ79H0w9ijRUWTlDY/rwaSgEDQ==\n";
    const INSTALLER_SIG_LEGACY: &str = "untrusted comment: TEST KEY ONLY - isolated test vector\nRWRXRlRFU1QwMYFbmBLaW5Vj1ihMX5IwrZlDu42WSVYR9QO5XQLSIGog9TLHUEDX6qYe+xjFdLWl+Rc5gWB3nhPpPouSG52CeAc=\ntrusted comment: timestamp:1700000000\tfile:test\nKajJB+6FhEUe0b4sQq5eQ8TXkbC0fFAeYwhsk8EbyPYhepktFYyO+e2NbDuUv6A8c4+53EOKXKuE6nFsFCpoBA==\n";
    const META_SIG: &str = "untrusted comment: TEST KEY ONLY - isolated test vector\nRWRXRlRFU1QwMbyw33Ns6I2IELSggBWB8SKcc/NmON4aojYnqSGucxQU9HZ4mSeNvjCB4V9jPuIgnaU6m16bm0JUmKZXcM5Vnww=\ntrusted comment: timestamp:1700000000\tfile:windfall-update.meta\nDnzKhHtUpzd62cn65eyB69/eStv1C+Me5uOd+Mlzf4m6ZnIYBfbgV3E8GLoP1/BVc82Yapb9989lyK6RPlDJBg==\n";

    fn manifest(version: &str, bytes: &[u8]) -> ReleaseManifest {
        ReleaseManifest {
            version: version.into(),
            url: "https://example.com/Windfall-setup.exe".into(),
            sha256: sha256_hex(bytes),
            size: bytes.len() as u64,
            signature: INSTALLER_SIG_PREHASHED.into(),
            metadata_signature: META_SIG.into(),
        }
    }

    fn valid_manifest() -> ReleaseManifest {
        manifest("0.2.0", INSTALLER)
    }

    fn feed_json(m: &ReleaseManifest) -> String {
        serde_json::to_string(m).unwrap()
    }

    #[test]
    fn compares_versions_and_prevents_downgrades() {
        let bytes = b"installer-bytes";
        let newer = manifest("0.2.0", bytes);
        assert_eq!(
            check("0.1.0", &newer),
            Ok(UpdateCheck::Available(newer.clone()))
        );
        assert_eq!(check("0.2.0", &newer), Ok(UpdateCheck::UpToDate));
        assert_eq!(check("0.3.0", &newer), Ok(UpdateCheck::UpToDate));
    }

    #[test]
    fn direct_updates_require_a_strictly_newer_stable_version() {
        let m = valid_manifest();
        assert!(require_upgrade("0.1.0", &m).is_ok());
        assert!(require_upgrade("0.2.0", &m).is_err());
        assert!(require_upgrade("0.3.0", &m).is_err());
        for bad in ["0.3.0.exe", "0.3.0/other", "0.3.0-beta", "0.3.0.1"] {
            assert!(require_upgrade("0.1.0", &manifest(bad, INSTALLER)).is_err());
        }
    }

    #[test]
    fn accepts_tauri_files_and_rejects_mismatched_keys() {
        let public = STANDARD.encode(format!("untrusted comment: test\n{TEST_PUBKEY}\n"));
        let mut m = valid_manifest();
        m.signature = STANDARD.encode(INSTALLER_SIG_PREHASHED);
        m.metadata_signature = STANDARD.encode(META_SIG);
        verify_download(&m, INSTALLER, &public).unwrap();
        assert!(verify_download(&m, INSTALLER, OTHER_PUBKEY).is_err());
        m.signature = STANDARD.encode(META_SIG);
        assert!(verify_download(&m, INSTALLER, &public).is_err());
    }

    #[test]
    fn accepts_valid_prehashed_and_legacy_signatures() {
        let m = valid_manifest();
        assert!(verify_manifest(&m, TEST_PUBKEY).is_ok());
        assert!(verify_download(&m, INSTALLER, TEST_PUBKEY).is_ok());
        assert!(verify_signature(INSTALLER, INSTALLER_SIG_PREHASHED, TEST_PUBKEY).is_ok());
        assert!(verify_signature(INSTALLER, INSTALLER_SIG_LEGACY, TEST_PUBKEY).is_ok());
    }

    #[test]
    fn rejects_tampered_installer_and_corrupted_download() {
        let m = valid_manifest();
        let mut tampered = INSTALLER.to_vec();
        tampered[0] ^= 0xff;
        assert!(verify_download(&m, &tampered, TEST_PUBKEY).is_err());
        // Corrupted download: truncated or wrong bytes fail size/checksum.
        assert!(verify_download(&m, &INSTALLER[..INSTALLER.len() - 1], TEST_PUBKEY).is_err());
        assert!(
            verify_download(&m, b"01234567890123456789012345678901234567", TEST_PUBKEY).is_err()
        );
        // Signature checked even if the manifest checksum was recomputed for tampered bytes.
        let mut forge = m.clone();
        forge.sha256 = sha256_hex(&tampered);
        assert!(verify_download(&forge, &tampered, TEST_PUBKEY).is_err());
        let mut forge = m.clone();
        forge.size = b"short".len() as u64;
        forge.sha256 = sha256_hex(b"short");
        assert!(verify_download(&forge, b"short", TEST_PUBKEY).is_err());
    }

    #[test]
    fn rejects_wrong_public_key_and_untrusted_signature() {
        let m = valid_manifest();
        // Correct signature, wrong pinned key.
        assert!(verify_download(&m, INSTALLER, OTHER_PUBKEY).is_err());
        // Tampered signature bytes.
        let mut bad = m.clone();
        bad.signature = INSTALLER_SIG_PREHASHED.replace("dHtf", "AAAA");
        assert!(verify_download(&bad, INSTALLER, TEST_PUBKEY).is_err());
        // No trusted key configured.
        assert!(verify_manifest(&m, "").is_err());
        assert!(verify_manifest(&m, "not-a-key").is_err());
    }

    #[test]
    fn rejects_missing_and_malformed_signatures() {
        let mut m = valid_manifest();
        m.signature.clear();
        assert!(check("0.1.0", &m).is_err());
        assert!(verify_manifest(&m, TEST_PUBKEY).is_err());
        assert!(verify_download(&m, INSTALLER, TEST_PUBKEY).is_err());
        let mut m = valid_manifest();
        m.metadata_signature = "   ".into();
        assert!(check("0.1.0", &m).is_err());
        assert!(verify_manifest(&m, TEST_PUBKEY).is_err());
        let mut m = valid_manifest();
        m.signature = "RWTnot-base64".into();
        assert!(verify_download(&m, INSTALLER, TEST_PUBKEY).is_err());
        // A feed without signature fields is rejected by parse_feed.
        assert!(parse_feed("{\"version\":\"0.2.0\",\"url\":\"https://example.com/a.exe\",\"sha256\":\"00\",\"size\":1}").is_err());
    }

    #[test]
    fn rejects_tampered_manifest_metadata() {
        let m = valid_manifest();
        let mut changed_url = m.clone();
        changed_url.url = "https://evil.example.com/Windfall-setup.exe".into();
        assert!(verify_manifest(&changed_url, TEST_PUBKEY).is_err());
        let mut changed_version = m.clone();
        changed_version.version = "9.9.9".into();
        assert!(verify_manifest(&changed_version, TEST_PUBKEY).is_err());
        let mut changed_size = m.clone();
        changed_size.size += 1;
        assert!(verify_manifest(&changed_size, TEST_PUBKEY).is_err());
        let mut changed_sha = m.clone();
        changed_sha.sha256 = "0".repeat(64);
        assert!(verify_manifest(&changed_sha, TEST_PUBKEY).is_err());
    }

    #[test]
    fn rejects_insecure_or_malformed_manifests() {
        let mut bad = valid_manifest();
        bad.url = "http://example.com/setup.exe".into();
        assert!(check("0.1.0", &bad).is_err());
        let mut bad = valid_manifest();
        bad.sha256 = "abc".into();
        assert!(check("0.1.0", &bad).is_err());
        assert!(check("0.1.0", &manifest("next", b"x")).is_err());
    }

    #[test]
    fn parses_feed_and_tracks_rollback_point() {
        let m = valid_manifest();
        let parsed = parse_feed(&feed_json(&m)).unwrap();
        assert_eq!(parsed.version, "0.2.0");
        assert_eq!(parsed, m);
        assert!(parse_feed("{\"version\":\"0.2.0\"}").is_err());

        let dir = std::env::temp_dir().join(format!("windfall-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let installer = dir.join("Windfall_0.1.0_x64-setup.exe");
        std::fs::write(&installer, b"old").unwrap();
        let path = installer.to_string_lossy().to_string();
        let first = record_update(None, "0.1.0", &path, "0.2.0", None);
        assert_eq!(first.previous_version, "0.1.0");
        // Without a verified manifest the rollback installer is refused.
        assert!(rollback_installer(&first).is_err());

        let verified = record_update(None, "0.1.0", &path, "0.2.0", Some(m.clone()));
        assert_eq!(rollback_installer(&verified).unwrap(), path);
        // A later update keeps the original rollback point while it still exists.
        let second = record_update(
            Some(&verified),
            "0.2.0",
            "/missing/0.2.0.exe",
            "0.3.0",
            None,
        );
        assert_eq!(second.previous_version, "0.1.0");
        assert_eq!(second.current_version, "0.3.0");
        assert!(second.previous_manifest.is_some());
        std::fs::remove_file(&installer).unwrap();
        let missing = record_update(Some(&second), "0.3.0", "/missing/0.3.0.exe", "0.4.0", None);
        assert_eq!(missing.previous_version, "0.3.0");
        assert!(rollback_installer(&missing).is_err());
        let mut empty = verified.clone();
        empty.previous_installer = " ".into();
        assert!(rollback_installer(&empty).is_err());
        assert_eq!(installer_file_name("0.2.0"), "Windfall_0.2.0_x64-setup.exe");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_reverifies_installer_bytes_before_launch() {
        let dir =
            std::env::temp_dir().join(format!("windfall-rollback-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let installer = dir.join("Windfall_0.1.0_x64-setup.exe");
        std::fs::write(&installer, INSTALLER).unwrap();
        let path = installer.to_string_lossy().to_string();
        let record = record_update(None, "0.2.0", &path, "0.3.0", Some(valid_manifest()));
        assert_eq!(
            verify_rollback_installer(&record, TEST_PUBKEY).unwrap(),
            path
        );
        // Wrong key refuses the rollback.
        assert!(verify_rollback_installer(&record, OTHER_PUBKEY).is_err());
        // A rollback installer replaced on disk after verification is refused.
        std::fs::write(&installer, b"tampered rollback installer").unwrap();
        assert!(verify_rollback_installer(&record, TEST_PUBKEY).is_err());
        // Unverified legacy records are refused.
        let legacy = RollbackRecord {
            current_version: "0.2.0".into(),
            previous_version: "0.1.0".into(),
            previous_installer: path.clone(),
            previous_manifest: None,
        };
        assert!(verify_rollback_installer(&legacy, TEST_PUBKEY).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
