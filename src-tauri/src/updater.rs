// Manual updater: reads the signed release feed published by CI, verifies the
// SHA-256 checksum before writing the installer, and keeps the previous
// installer on disk so a bad update can be rolled back.

use tauri::Manager;
use windfall_core::update::{
    check, installer_file_name, parse_feed, record_update, rollback_installer, verify_download,
    ReleaseManifest, RollbackRecord, UpdateCheck,
};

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

#[tauri::command]
pub fn check_update(
    app: tauri::AppHandle,
    feed_url: String,
) -> Result<Option<ReleaseManifest>, String> {
    let raw = http_get(&feed_url)?;
    let text = String::from_utf8(raw).map_err(|_| "update feed is not text".to_string())?;
    let manifest = parse_feed(&text)?;
    let current = app.package_info().version.to_string();
    match check(&current, &manifest)? {
        UpdateCheck::Available(manifest) => Ok(Some(manifest)),
        UpdateCheck::UpToDate => Ok(None),
    }
}

#[tauri::command]
pub fn download_update(app: tauri::AppHandle, manifest: ReleaseManifest) -> Result<String, String> {
    check(&manifest.version, &manifest)?;
    let bytes = http_get(&manifest.url)?;
    verify_download(&manifest, &bytes)?;
    let dir = updates_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(installer_file_name(&manifest.version));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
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

/// Records the rollback point and starts the downloaded installer, then exits
/// so the installer can replace the running executable in place.
#[tauri::command]
pub fn install_update(
    app: tauri::AppHandle,
    manifest: ReleaseManifest,
    installer_path: String,
) -> Result<(), String> {
    check(&manifest.version, &manifest)?;
    let dir = updates_dir(&app)?;
    let dir_canon = dir.canonicalize().map_err(|e| e.to_string())?;
    let file = std::path::Path::new(&installer_path);
    let file_canon = file
        .canonicalize()
        .map_err(|e| format!("update installer is missing: {e}"))?;
    if !file_canon.starts_with(&dir_canon)
        || file.file_name().and_then(|n| n.to_str())
            != Some(&installer_file_name(&manifest.version))
    {
        return Err("that installer was not downloaded by the updater".into());
    }
    let current = app.package_info().version.to_string();
    let previous = dir.join(installer_file_name(&current));
    if previous.exists() {
        save_rollback_point(
            app.clone(),
            previous.to_string_lossy().to_string(),
            manifest.version.clone(),
        )?;
    }
    #[cfg(windows)]
    {
        std::process::Command::new(&file_canon)
            .arg("/S")
            .spawn()
            .map_err(|e| format!("could not start the update installer: {e}"))?;
        schedule_exit(app);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = file_canon;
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

#[tauri::command]
pub fn save_rollback_point(
    app: tauri::AppHandle,
    previous_installer: String,
    next_version: String,
) -> Result<RollbackRecord, String> {
    let existing = get_rollback(app.clone());
    let current = app.package_info().version.to_string();
    let record = record_update(
        existing.as_ref(),
        &current,
        &previous_installer,
        &next_version,
    );
    let raw = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    std::fs::write(state_path(&app)?, raw).map_err(|e| e.to_string())?;
    Ok(record)
}

#[tauri::command]
pub fn run_rollback(app: tauri::AppHandle, installer_path: String) -> Result<String, String> {
    let record = match get_rollback(app.clone()) {
        Some(record) if record.previous_installer == installer_path => record,
        _ => return Err("that installer is not the recorded rollback point".into()),
    };
    let path = rollback_installer(&record)?.to_string();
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
