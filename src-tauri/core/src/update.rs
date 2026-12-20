use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseManifest {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    UpToDate,
    Available(ReleaseManifest),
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
    let current = parse_version(current_version).ok_or("current version is not parseable")?;
    let next = parse_version(&manifest.version).unwrap();
    if next > current {
        Ok(UpdateCheck::Available(manifest.clone()))
    } else {
        Ok(UpdateCheck::UpToDate)
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn verify_download(manifest: &ReleaseManifest, bytes: &[u8]) -> Result<(), String> {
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
    Ok(())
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
}

/// Remembers the installer that was replaced so a bad update can be rolled back.
pub fn record_update(
    existing: Option<&RollbackRecord>,
    current_version: &str,
    current_installer: &str,
    next_version: &str,
) -> RollbackRecord {
    let (previous_version, previous_installer) = match existing {
        Some(record)
            if !record.previous_installer.trim().is_empty()
                && std::path::Path::new(record.previous_installer.trim()).exists() =>
        {
            (
                record.previous_version.clone(),
                record.previous_installer.clone(),
            )
        }
        _ => (current_version.to_string(), current_installer.to_string()),
    };
    RollbackRecord {
        current_version: next_version.to_string(),
        previous_version,
        previous_installer,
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
    if !std::path::Path::new(path).exists() {
        return Err(format!("previous installer is missing: {path}"));
    }
    Ok(path)
}

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let trimmed = text.trim().trim_start_matches('v');
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch_text = parts.next()?;
    let patch_num: String = patch_text
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let patch = patch_num.parse().ok()?;
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str, bytes: &[u8]) -> ReleaseManifest {
        ReleaseManifest {
            version: version.into(),
            url: "https://example.com/Windfall-setup.exe".into(),
            sha256: sha256_hex(bytes),
            size: bytes.len() as u64,
        }
    }

    #[test]
    fn compares_versions_and_verifies_downloads() {
        let bytes = b"installer-bytes";
        let newer = manifest("0.2.0", bytes);
        assert_eq!(
            check("0.1.0", &newer),
            Ok(UpdateCheck::Available(newer.clone()))
        );
        assert_eq!(check("0.2.0", &newer), Ok(UpdateCheck::UpToDate));
        assert_eq!(check("0.3.0", &newer), Ok(UpdateCheck::UpToDate));
        assert!(verify_download(&newer, bytes).is_ok());
        assert!(verify_download(&newer, b"tampered-bytes!").is_err());
    }

    #[test]
    fn rejects_insecure_or_malformed_manifests() {
        let mut bad = manifest("0.2.0", b"x");
        bad.url = "http://example.com/setup.exe".into();
        assert!(check("0.1.0", &bad).is_err());
        let mut bad = manifest("0.2.0", b"x");
        bad.sha256 = "abc".into();
        assert!(check("0.1.0", &bad).is_err());
        assert!(check("0.1.0", &manifest("next", b"x")).is_err());
    }

    #[test]
    fn parses_feed_and_tracks_rollback_point() {
        let bytes = b"installer-bytes";
        let feed = format!(
            "{{\"version\":\"0.2.0\",\"url\":\"https://example.com/Windfall.exe\",\"sha256\":\"{}\",\"size\":{}}}",
            sha256_hex(bytes),
            bytes.len()
        );
        let parsed = parse_feed(&feed).unwrap();
        assert_eq!(parsed.version, "0.2.0");
        assert!(parse_feed("{\"version\":\"0.2.0\"}").is_err());

        let dir = std::env::temp_dir().join(format!("windfall-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let installer = dir.join("Windfall_0.1.0_x64-setup.exe");
        std::fs::write(&installer, b"old").unwrap();
        let path = installer.to_string_lossy().to_string();
        let first = record_update(None, "0.1.0", &path, "0.2.0");
        assert_eq!(first.previous_version, "0.1.0");
        assert_eq!(rollback_installer(&first).unwrap(), path);
        // A later update keeps the original rollback point while it still exists.
        let second = record_update(Some(&first), "0.2.0", "/missing/0.2.0.exe", "0.3.0");
        assert_eq!(second.previous_version, "0.1.0");
        assert_eq!(second.current_version, "0.3.0");
        std::fs::remove_file(&installer).unwrap();
        let missing = record_update(Some(&second), "0.3.0", "/missing/0.3.0.exe", "0.4.0");
        assert_eq!(missing.previous_version, "0.3.0");
        assert!(rollback_installer(&missing).is_err());
        let empty = RollbackRecord {
            current_version: "0.2.0".into(),
            previous_version: "0.1.0".into(),
            previous_installer: " ".into(),
        };
        assert!(rollback_installer(&empty).is_err());
        assert_eq!(installer_file_name("0.2.0"), "Windfall_0.2.0_x64-setup.exe");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
