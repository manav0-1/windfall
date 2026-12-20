// Manual updater: reads the signed release feed published by CI, authenticates
// the manifest metadata and the installer with the pinned minisign public key,
// verifies the SHA-256 checksum before writing the installer, and keeps the
// previous verified installer on disk so a bad update can be rolled back.

use tauri::Manager;
use windfall_core::update::{
    check, installer_file_name, parse_feed, record_update, rollback_installer, verify_download,
    verify_manifest, verify_rollback_installer, ReleaseManifest, RollbackRecord, UpdateCheck,
};

/// Public key compiled into release builds by the release workflow
/// (`WINDFALL_UPDATER_PUBKEY`). The public key is not secret.
const BUILD_UPDATER_PUBKEY: Option<&str> = option_env!("WINDFALL_UPDATER_PUBKEY");

fn config_updater_pubkey() -> String {
    let raw: serde_json::Value = match serde_json::from_str(include_str!("../tauri.conf.json")) {
        Ok(value) => value,
        Err(_) => return String::new(),
    };
    raw.pointer("/plugins/updater/pubkey")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Trusted minisign public key for update verification. A build without a
/// pinned key refuses to check, download or install signed updates.
fn pinned_pubkey() -> Result<String, String> {
    let key = BUILD_UPDATER_PUBKEY
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_string)
        .unwrap_or_else(config_updater_pubkey);
    if key.is_empty() {
        return Err(
            "this build has no trusted update signing key pinned; rebuild with \
             WINDFALL_UPDATER_PUBKEY or set plugins.updater.pubkey in tauri.conf.json"
                .into(),
        );
    }
    Ok(key)
}

fn http_get(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("update downloads must use https".into());
    }
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.new_agent();
    let mut response = agent
        .get(url)
        .call()
        .map_err(|e| format!("could not reach {url}: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("update server returned {status}"));
    }
    response
        .body_mut()
        .with_config()
        .limit(256 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("could not download update: {e}"))
}

fn state_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("update-state.json"))
}

fn manifest_sidecar(installer: &std::path::Path) -> std::path::PathBuf {
    let mut name = installer.as_os_str().to_os_string();
    name.push(".manifest.json");
    std::path::PathBuf::from(name)
}

fn read_verified_manifest(
    installer: &std::path::Path,
    pubkey: &str,
) -> Result<ReleaseManifest, String> {
    let raw = std::fs::read_to_string(manifest_sidecar(installer)).map_err(|e| {
        format!(
            "verified manifest for {} is missing: {e}",
            installer.display()
        )
    })?;
    let manifest = parse_feed(&raw)?;
    verify_manifest(&manifest, pubkey)?;
    Ok(manifest)
}

#[tauri::command]
pub fn check_update(
    app: tauri::AppHandle,
    feed_url: String,
) -> Result<Option<ReleaseManifest>, String> {
    let pubkey = pinned_pubkey()?;
    let raw = http_get(&feed_url)?;
    let text = String::from_utf8(raw).map_err(|_| "update feed is not text".to_string())?;
    let manifest = parse_feed(&text)?;
    verify_manifest(&manifest, &pubkey)?;
    let current = app.package_info().version.to_string();
    match check(&current, &manifest)? {
        UpdateCheck::Available(manifest) => Ok(Some(manifest)),
        UpdateCheck::UpToDate => Ok(None),
    }
}

#[tauri::command]
pub fn download_update(app: tauri::AppHandle, manifest: ReleaseManifest) -> Result<String, String> {
    let pubkey = pinned_pubkey()?;
    check(&manifest.version, &manifest)?;
    verify_manifest(&manifest, &pubkey)?;
    let bytes = http_get(&manifest.url)?;
    verify_download(&manifest, &bytes, &pubkey)?;
    let dir = updates_dir(&app)?;
    let path = dir.join(installer_file_name(&manifest.version));
    let partial = path.with_extension("exe.part");
    std::fs::write(&partial, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, &path).map_err(|e| e.to_string())?;
    let sidecar = manifest_sidecar(&path);
    std::fs::write(
        &sidecar,
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

fn updates_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Verifies an installer stored under the updater folder against its sidecar
/// manifest and returns that manifest.
fn verified_updates_installer(
    dir_canon: &std::path::Path,
    installer: &std::path::Path,
    pubkey: &str,
) -> Result<ReleaseManifest, String> {
    let file_canon = installer
        .canonicalize()
        .map_err(|e| format!("update installer is missing: {e}"))?;
    if !file_canon.starts_with(dir_canon) {
        return Err("that installer was not downloaded by the updater".into());
    }
    let manifest = read_verified_manifest(&file_canon, pubkey)?;
    let bytes = std::fs::read(&file_canon).map_err(|e| e.to_string())?;
    verify_download(&manifest, &bytes, pubkey)?;
    Ok(manifest)
}

/// Records the rollback point and starts the downloaded installer, then exits
/// so the installer can replace the running executable in place.
#[tauri::command]
pub fn install_update(
    app: tauri::AppHandle,
    manifest: ReleaseManifest,
    installer_path: String,
) -> Result<(), String> {
    let pubkey = pinned_pubkey()?;
    check(&manifest.version, &manifest)?;
    let dir = updates_dir(&app)?;
    let dir_canon = dir.canonicalize().map_err(|e| e.to_string())?;
    let file = std::path::Path::new(&installer_path);
    let verified = verified_updates_installer(&dir_canon, file, &pubkey)?;
    if verified != manifest {
        return Err("that installer does not match the verified update manifest".into());
    }
    if file.file_name().and_then(|n| n.to_str()) != Some(&installer_file_name(&manifest.version)) {
        return Err("that installer was not downloaded by the updater".into());
    }
    let current = app.package_info().version.to_string();
    let previous = dir.join(installer_file_name(&current));
    let previous_manifest = if previous.exists() {
        // A previous installer that cannot be verified is refused rather than
        // left as an unverified rollback target.
        Some(verified_updates_installer(&dir_canon, &previous, &pubkey)?)
    } else {
        None
    };
    save_rollback_point_inner(
        &app,
        previous.to_string_lossy().to_string(),
        manifest.version.clone(),
        previous_manifest,
    )?;
    #[cfg(windows)]
    {
        std::process::Command::new(&file)
            .arg("/S")
            .spawn()
            .map_err(|e| format!("could not start the update installer: {e}"))?;
        schedule_exit(app);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = file;
        Err("update installers only run on Windows".into())
    }
}

/// Gives the spawned installer time to start before the app quits.
#[cfg(windows)]
fn schedule_exit(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        app.exit(0);
    });
}

#[tauri::command]
pub fn get_rollback(app: tauri::AppHandle) -> Option<RollbackRecord> {
    let raw = std::fs::read_to_string(state_path(&app).ok()?).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_rollback_point_inner(
    app: &tauri::AppHandle,
    previous_installer: String,
    next_version: String,
    previous_manifest: Option<ReleaseManifest>,
) -> Result<RollbackRecord, String> {
    let existing = get_rollback(app.clone());
    let current = app.package_info().version.to_string();
    let record = record_update(
        existing.as_ref(),
        &current,
        &previous_installer,
        &next_version,
        previous_manifest,
    );
    let raw = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    std::fs::write(state_path(app)?, raw).map_err(|e| e.to_string())?;
    Ok(record)
}

#[tauri::command]
pub fn save_rollback_point(
    app: tauri::AppHandle,
    previous_installer: String,
    next_version: String,
) -> Result<RollbackRecord, String> {
    let pubkey = pinned_pubkey()?;
    let dir = updates_dir(&app)?;
    let dir_canon = dir.canonicalize().map_err(|e| e.to_string())?;
    let previous_manifest = verified_updates_installer(
        &dir_canon,
        std::path::Path::new(&previous_installer),
        &pubkey,
    )?;
    save_rollback_point_inner(
        &app,
        previous_installer,
        next_version,
        Some(previous_manifest),
    )
}

#[tauri::command]
pub fn run_rollback(app: tauri::AppHandle, installer_path: String) -> Result<String, String> {
    let pubkey = pinned_pubkey()?;
    let record = match get_rollback(app.clone()) {
        Some(record) if record.previous_installer == installer_path => record,
        _ => return Err("that installer is not the recorded rollback point".into()),
    };
    let path = verify_rollback_installer(&record, &pubkey)?;
    let _ = rollback_installer(&record)?;
    #[cfg(windows)]
    {
        std::process::Command::new(&path)
            .arg("/S")
            .spawn()
            .map_err(|e| format!("could not start the previous installer: {e}"))?;
        schedule_exit(app);
        Ok(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("rollback installers only run on Windows".into())
    }
}
