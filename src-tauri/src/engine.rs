use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{Emitter, Manager};
use windfall_core::action::Action;
use windfall_core::agent::{Decision, LoopGuard, StopReason};
use windfall_core::journal::Journal;
use windfall_core::onboarding::{evaluate, OnboardingInput, OnboardingReport};
use windfall_core::prompt::{build_user_prompt, SYSTEM_PROMPT};
use windfall_core::providers::{
    build_http_request, parse_model_action, ModelRequest, ProviderKind,
};
use windfall_core::screen::ScreenContext;
use windfall_core::settings::Settings;
use windfall_core::voice::Transcript;

use crate::PanicShortcut;

#[derive(Default)]
pub struct ProviderTested(pub AtomicBool);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepResult {
    pub step: usize,
    pub action: String,
    pub outcome: String,
    pub screen_text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentReport {
    pub stop_reason: String,
    pub message: String,
    pub steps: Vec<StepResult>,
    pub journal: Journal,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn provider_from(settings: &Settings) -> Result<ProviderKind, String> {
    settings
        .provider_kind()
        .ok_or_else(|| format!("unknown provider \"{}\"", settings.provider))
}

#[cfg(windows)]
mod secrets {
    use super::windows_sys_shim::*;
    use std::ptr;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn set(provider: &str, secret: &str) -> Result<(), String> {
        let target = to_wide(&format!("windfall:provider:{provider}"));
        let mut blob = secret.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_ptr() as *mut u16,
            Comment: ptr::null_mut(),
            LastWritten: FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: ptr::null_mut(),
            TargetAlias: ptr::null_mut(),
            UserName: ptr::null_mut(),
        };
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            return Err(format!(
                "could not save key: {}",
                std::io::Error::last_os_error()
            ));
        }
        blob.iter_mut().for_each(|b| *b = 0);
        Ok(())
    }

    pub fn get(provider: &str) -> Result<Option<String>, String> {
        let target = to_wide(&format!("windfall:provider:{provider}"));
        let mut cred: PCREDENTIALW = ptr::null_mut();
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(1168) {
                return Ok(None);
            }
            return Err(format!("could not read key: {err}"));
        }
        let result = unsafe {
            let c = &*cred;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            String::from_utf8(bytes.to_vec()).ok()
        };
        unsafe { CredFree(cred as *mut std::ffi::c_void) };
        Ok(result)
    }

    pub fn clear(provider: &str) -> Result<(), String> {
        let target = to_wide(&format!("windfall:provider:{provider}"));
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(1168) {
                return Ok(());
            }
            return Err(format!("could not remove key: {err}"));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod secrets {
    pub fn set(_provider: &str, _secret: &str) -> Result<(), String> {
        Err(
            "API keys are stored in Windows Credential Manager; unavailable on this platform"
                .into(),
        )
    }
    pub fn get(_provider: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    pub fn clear(_provider: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(windows)]
mod windows_sys_shim {
    #![allow(clippy::upper_case_acronyms)]
    use std::ffi::c_void;
    pub const CRED_TYPE_GENERIC: u32 = 1;
    pub const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;

    #[allow(non_snake_case)]
    #[repr(C)]
    pub struct FILETIME {
        pub dwLowDateTime: u32,
        pub dwHighDateTime: u32,
    }

    #[allow(non_snake_case)]
    #[repr(C)]
    pub struct CREDENTIALW {
        pub Flags: u32,
        pub Type: u32,
        pub TargetName: *mut u16,
        pub Comment: *mut u16,
        pub LastWritten: FILETIME,
        pub CredentialBlobSize: u32,
        pub CredentialBlob: *mut u8,
        pub Persist: u32,
        pub AttributeCount: u32,
        pub Attributes: *mut c_void,
        pub TargetAlias: *mut u16,
        pub UserName: *mut u16,
    }

    pub type PCREDENTIALW = *mut CREDENTIALW;

    #[link(name = "advapi32")]
    extern "system" {
        pub fn CredWriteW(cred: *const CREDENTIALW, flags: u32) -> i32;
        pub fn CredReadW(target: *const u16, kind: u32, flags: u32, cred: *mut PCREDENTIALW)
            -> i32;
        pub fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        pub fn CredFree(buffer: *mut c_void);
    }
}

#[tauri::command]
pub fn set_provider_key(provider: String, key: String) -> Result<(), String> {
    ProviderKind::parse(&provider).ok_or_else(|| format!("unknown provider \"{provider}\""))?;
    let key = key.trim();
    if key.is_empty() {
        return Err("key is empty".into());
    }
    secrets::set(&provider, key)
}

#[tauri::command]
pub fn has_provider_key(provider: String) -> Result<bool, String> {
    Ok(secrets::get(&provider)?
        .map(|k| !k.is_empty())
        .unwrap_or(false))
}

#[tauri::command]
pub fn clear_provider_key(provider: String) -> Result<(), String> {
    secrets::clear(&provider)
}

fn settings_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

#[tauri::command]
pub fn get_settings(app: tauri::AppHandle) -> Settings {
    std::fs::read_to_string(settings_path(&app).unwrap_or_default())
        .ok()
        .and_then(|raw| serde_json::from_str::<Settings>(&raw).ok())
        .and_then(|s| s.normalized().ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn save_settings(
    app: tauri::AppHandle,
    settings: Settings,
    tested: tauri::State<'_, ProviderTested>,
) -> Result<Settings, String> {
    let settings = settings.normalized()?;
    let path = settings_path(&app)?;
    let raw = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())?;
    set_launch_at_login(settings.launch_at_login)?;
    tested.0.store(false, Ordering::SeqCst);
    Ok(settings)
}

#[cfg(windows)]
fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            key: isize,
            subkey: *const u16,
            options: u32,
            access: u32,
            result: *mut isize,
        ) -> i32;
        fn RegSetValueExW(
            key: isize,
            value: *const u16,
            reserved: u32,
            kind: u32,
            data: *const u8,
            len: u32,
        ) -> i32;
        fn RegDeleteValueW(key: isize, value: *const u16) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }
    const HKEY_CURRENT_USER: isize = -2147483647; // 0x80000001 as signed
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    let wide = |s: &str| -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(Some(0))
            .collect()
    };
    let subkey = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = wide("Windfall");
    let mut key: isize = 0;
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status != 0 {
        return Err(format!(
            "could not open startup registry key (code {status})"
        ));
    }
    let result = if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value = wide(&format!("\"{}\"", exe.display()));
        unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr() as *const u8,
                (value.len() * 2) as u32,
            )
        }
    } else {
        let status = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        if status == 2 {
            0
        } else {
            status
        }
    };
    unsafe { RegCloseKey(key) };
    if result != 0 {
        return Err(format!("could not update launch at login (code {result})"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn set_launch_at_login(_enabled: bool) -> Result<(), String> {
    Ok(())
}

pub fn apply_launch_at_login(enabled: bool) {
    if let Err(error) = set_launch_at_login(enabled) {
        eprintln!("Windfall: {error}");
    }
}

#[cfg(windows)]
fn on_battery() -> bool {
    #[repr(C)]
    struct SYSTEM_POWER_STATUS {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(status: *mut SYSTEM_POWER_STATUS) -> i32;
    }
    let mut status = SYSTEM_POWER_STATUS {
        ac_line_status: 255,
        battery_flag: 0,
        battery_life_percent: 0,
        system_status_flag: 0,
        battery_life_time: 0,
        battery_full_life_time: 0,
    };
    let ok = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    ok && status.ac_line_status == 0
}

#[cfg(not(windows))]
fn on_battery() -> bool {
    false
}

fn call_provider(
    settings: &Settings,
    goal: &str,
    screen: &ScreenContext,
    dry_run: bool,
) -> Result<(Action, String), String> {
    let provider = provider_from(settings)?;
    let key = if provider.needs_key() {
        secrets::get(&settings.provider)?
    } else {
        None
    };
    let summary = screen.summary(settings.prompt_char_budget);
    let user = build_user_prompt(goal, &summary, settings.prompt_char_budget);
    let request = ModelRequest {
        provider,
        model: settings.model.clone(),
        api_key: key,
        system: SYSTEM_PROMPT.into(),
        user,
        image_base64: if dry_run {
            None
        } else {
            screen.screenshot_base64.clone()
        },
        base_url: None,
    };
    let http = build_http_request(&request)?;
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.new_agent();
    let mut builder = agent.post(&http.url);
    for (name, value) in &http.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let mut response = builder
        .send(http.body)
        .map_err(|e| format!("could not reach {}: {e}", http.url))?;
    let status = response.status();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("could not read provider reply: {e}"))?;
    if !status.is_success() {
        let trimmed: String = body.chars().take(300).collect();
        return Err(format!("provider returned {status}: {trimmed}"));
    }
    let action = parse_model_action(provider, &body, screen.width, screen.height)?;
    Ok((action, summary.visible_text))
}

#[tauri::command]
pub async fn plan_next(
    goal: String,
    dry_run: bool,
    settings: Settings,
) -> Result<serde_json::Value, String> {
    let settings = settings.normalized()?;
    let screen = capture_screen()?;
    let (action, visible) = tauri::async_runtime::spawn_blocking(move || {
        call_provider(&settings, &goal, &screen, dry_run)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(serde_json::json!({
        "action": action,
        "screenText": windfall_core::redact::redact_text(&visible).chars().take(4000).collect::<String>(),
    }))
}

#[tauri::command]
pub fn perform_action(app: tauri::AppHandle, action: Action) -> Result<(), String> {
    let _permit = crate::CONTROL.begin()?;
    let screen = capture_screen()?;
    let settings = get_settings(app);
    let hazard =
        windfall_core::policy::assess(&screen.visible_text, &action, settings.allow_hazardous);
    if let windfall_core::policy::Hazard::NeedsConfirmation(reason) = hazard {
        return Err(reason);
    }
    act(&action)
}

#[tauri::command]
pub async fn run_agent(
    goal: String,
    app: tauri::AppHandle,
    shortcut: tauri::State<'_, PanicShortcut>,
) -> Result<AgentReport, String> {
    let settings = get_settings(app.clone()).normalized()?;
    if settings.pause_on_battery && on_battery() {
        return Err(
            "paused on battery: plug in or turn off \"Pause on battery\" in settings".into(),
        );
    }
    let _permit = crate::CONTROL.begin()?;
    let mut guard = LoopGuard::new(settings.max_steps);
    let mut journal = Journal::new();
    let mut steps = Vec::new();
    let mut step = 0usize;
    let (reason, message) = loop {
        let _ = &shortcut;
        if crate::CONTROL.stopped() {
            release_input();
            break (StopReason::Cancelled, "Stopped by you.".to_string());
        }
        let screen = capture_screen()?;
        let (action, _) = {
            let settings = settings.clone();
            let goal = goal.clone();
            let screen_clone = screen.clone();
            tauri::async_runtime::spawn_blocking(move || {
                call_provider(&settings, &goal, &screen_clone, false)
            })
            .await
            .map_err(|e| e.to_string())??
        };
        let cancelled = crate::CONTROL.stopped();
        if cancelled {
            release_input();
        }
        let decision = guard.decide(
            action.clone(),
            &screen.visible_text,
            settings.allow_hazardous,
            cancelled,
        );
        match decision {
            Decision::Act(next) => {
                step += 1;
                let outcome = match act(&next) {
                    Ok(()) => "done".to_string(),
                    Err(e) => e,
                };
                journal.push(step, &next, &outcome, now_ms());
                steps.push(StepResult {
                    step,
                    action: windfall_core::journal::describe(&next),
                    outcome,
                    screen_text: screen.summary(400).visible_text,
                });
            }
            Decision::Finish { summary } => break (StopReason::Done, summary),
            Decision::Ask { question } => break (StopReason::Asked, question),
            Decision::Stop { reason, message } => break (reason, message),
        }
    };
    if let Err(e) = save_journal(&app, &journal) {
        steps.push(StepResult {
            step: steps.len(),
            action: "save journal".into(),
            outcome: e,
            screen_text: String::new(),
        });
    }
    Ok(AgentReport {
        stop_reason: serde_json::to_value(reason)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "done".into()),
        message,
        steps,
        journal,
    })
}

#[tauri::command]
pub fn get_onboarding(
    shortcut: tauri::State<'_, PanicShortcut>,
    ptt: tauri::State<'_, crate::PushToTalk>,
    settings: Settings,
    tested: tauri::State<'_, ProviderTested>,
) -> OnboardingReport {
    let provider_ok = settings.provider_kind();
    let needs_key = provider_ok.map(|p| p.needs_key()).unwrap_or(true);
    let has_key = secrets::get(&settings.provider).ok().flatten().is_some();
    let mic = microphone_available();
    let panic_active = shortcut.0.load(Ordering::SeqCst);
    let ptt_active = ptt.0.load(Ordering::SeqCst);
    evaluate(&OnboardingInput {
        has_provider_key: has_key,
        provider_needs_key: needs_key,
        model_configured: !settings.model.trim().is_empty(),
        panic_shortcut_active: panic_active,
        push_to_talk_registered: ptt_active,
        mic_available: mic,
        screen_capture_ok: screen_capture_ok(),
        webview2_available: crate::platform::webview2_available(),
        mic_permission_ok: mic && crate::platform::microphone_permission_ok(),
        shortcut_conflict_free: panic_active && ptt_active && settings.shortcut_conflict_free(),
        provider_tested_ok: tested.0.load(Ordering::SeqCst),
    })
}

#[tauri::command]
pub fn test_provider(
    settings: Settings,
    tested: tauri::State<'_, ProviderTested>,
) -> Result<String, String> {
    tested.0.store(false, Ordering::SeqCst);
    let settings = settings.normalized()?;
    let screen = ScreenContext {
        window_title: "Provider test".into(),
        app_name: "windfall".into(),
        width: 1,
        height: 1,
        controls: Vec::new(),
        visible_text: String::new(),
        screenshot_base64: None,
        captured_at_ms: now_ms(),
    };
    let (_action, reply) = call_provider(
        &settings,
        "This is a connection test. Reply with the done action and an empty summary; do not act.",
        &screen,
        true,
    )?;
    let preview: String = reply.chars().take(120).collect();
    tested.0.store(true, Ordering::SeqCst);
    Ok(format!(
        "Provider replied: {preview} ({} {})",
        settings.provider, settings.model
    ))
}

#[tauri::command]
pub fn start_recording() -> Result<(), String> {
    crate::recorder::start()
}

#[tauri::command]
pub fn stop_recording(app: tauri::AppHandle) -> Result<Transcript, String> {
    let transcript = crate::recorder::stop()?;
    let _ = app.emit("windfall://transcript", &transcript);
    Ok(transcript)
}

fn journal_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn save_journal(app: &tauri::AppHandle, journal: &Journal) -> Result<(), String> {
    let path = journal_dir(app)?.join("last-journal.json");
    let raw = serde_json::to_string_pretty(journal).map_err(|e| e.to_string())?;
    std::fs::write(path, raw).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_last_journal(app: tauri::AppHandle) -> Result<Option<Journal>, String> {
    let path = journal_dir(&app)?.join("last-journal.json");
    match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<Journal>(&raw)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub fn get_support_bundle(app: tauri::AppHandle) -> Result<String, String> {
    let journal = get_last_journal(app.clone())?.unwrap_or_else(Journal::new);
    let settings = get_settings(app.clone());
    let mut header = format!(
        "Windfall {} on {} ({})\nprovider: {}\nmodel: {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        settings.provider,
        settings.model
    );
    if let Some(probe) = crate::platform::display_probe() {
        for line in probe.summary_lines() {
            header.push_str(&line);
            header.push('\n');
        }
    }
    if let Ok(dir) = app.path().app_data_dir() {
        if let Some(crash) = windfall_core::crash::read_crash(&dir.join("crash")) {
            header.push_str("\nlatest crash:\n");
            header.push_str(&crash);
            header.push('\n');
        }
    }
    Ok(format!("{header}\n{}", journal.support_bundle()))
}

#[cfg(windows)]
fn screen_capture_ok() -> bool {
    match capture_screen() {
        Ok(screen) => match crate::platform::display_probe() {
            Some(probe) => windfall_core::display::capture_covers_desktop(
                &probe.layout,
                screen.width,
                screen.height,
            ),
            None => true,
        },
        Err(_) => false,
    }
}

#[cfg(not(windows))]
fn screen_capture_ok() -> bool {
    false
}

#[cfg(windows)]
fn capture_screen() -> Result<ScreenContext, String> {
    win::capture()
}

#[cfg(not(windows))]
fn capture_screen() -> Result<ScreenContext, String> {
    Err("screen capture is only available on Windows".into())
}

#[cfg(windows)]
fn act(action: &Action) -> Result<(), String> {
    win::act(action)
}

#[cfg(not(windows))]
fn act(_action: &Action) -> Result<(), String> {
    Err("clicking and typing are only available on Windows".into())
}

#[cfg(windows)]
pub fn release_input() {
    win::release_held_keys();
}

#[cfg(not(windows))]
pub fn release_input() {}

#[cfg(windows)]
fn microphone_available() -> bool {
    win::microphone_available()
}

#[cfg(not(windows))]
fn microphone_available() -> bool {
    false
}

#[cfg(windows)]
mod win {
    #![allow(clippy::upper_case_acronyms)]
    use super::*;
    use base64::Engine as _;
    use std::ffi::c_void;
    use std::ptr;

    #[allow(non_snake_case)]
    #[repr(C)]
    struct BITMAPINFOHEADER {
        biSize: u32,
        biWidth: i32,
        biHeight: i32,
        biPlanes: u16,
        biBitCount: u16,
        biCompression: u32,
        biSizeImage: u32,
        biXPelsPerMeter: i32,
        biYPelsPerMeter: i32,
        biClrUsed: u32,
        biClrImportant: u32,
    }

    #[allow(non_snake_case)]
    #[repr(C)]
    struct BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER,
        bmiColors: [u32; 3],
    }

    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_WHEEL: u32 = 0x0800;
    const MOUSEEVENTF_HWHEEL: u32 = 0x1000;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_UNICODE: u32 = 0x0004;
    const SRCCOPY: u32 = 0x00CC0020;
    const DIB_RGB_COLORS: u32 = 0;

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetWindowTextW(hwnd: isize, buf: *mut u16, len: i32) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
        fn SetCursorPos(x: i32, y: i32) -> i32;
        fn SendInput(count: u32, inputs: *const INPUT, size: i32) -> u32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn QueryFullProcessImageNameW(
            handle: isize,
            flags: u32,
            buf: *mut u16,
            size: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    fn process_name(hwnd: isize) -> String {
        unsafe {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return String::new();
            }
            let handle = OpenProcess(0x1000, 0, pid);
            if handle == 0 {
                return String::new();
            }
            let mut buf = vec![0u16; 512];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(handle);
            if ok == 0 {
                return String::new();
            }
            let path = String::from_utf16_lossy(&buf[..size as usize]);
            path.rsplit(['\\', '/']).next().unwrap_or("").to_string()
        }
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: isize) -> isize;
        fn CreateDIBSection(
            hdc: isize,
            bmi: *const BITMAPINFO,
            usage: u32,
            bits: *mut *mut c_void,
            section: isize,
            offset: u32,
        ) -> isize;
        fn SelectObject(hdc: isize, obj: isize) -> isize;
        fn BitBlt(
            dest: isize,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            src: isize,
            sx: i32,
            sy: i32,
            rop: u32,
        ) -> i32;
        fn DeleteObject(obj: isize) -> i32;
        fn DeleteDC(hdc: isize) -> i32;
    }

    pub fn capture() -> Result<ScreenContext, String> {
        unsafe {
            // The whole virtual desktop, so windows on any monitor are captured.
            let origin_x = GetSystemMetrics(76);
            let origin_y = GetSystemMetrics(77);
            let width = GetSystemMetrics(78);
            let height = GetSystemMetrics(79);
            if width <= 0 || height <= 0 {
                return Err("could not read screen size".into());
            }
            let hwnd = GetForegroundWindow();
            let mut title_buf = vec![0u16; 512];
            let len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
            let title = String::from_utf16_lossy(&title_buf[..len.max(0) as usize]);
            let app_name = process_name(hwnd);
            let controls = crate::platform::uia_tree(hwnd, 80);

            let screen_dc = GetDC(0);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: 0,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [0; 3],
            };
            let mut bits: *mut c_void = ptr::null_mut();
            let bitmap = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, 0, 0);
            if bitmap == 0 || bits.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(0, screen_dc);
                return Err("could not allocate screenshot buffer".into());
            }
            let old = SelectObject(mem_dc, bitmap);
            let copied = BitBlt(
                mem_dc, 0, 0, width, height, screen_dc, origin_x, origin_y, SRCCOPY,
            );
            let pixel_count = (width as usize) * (height as usize);
            let bgra = std::slice::from_raw_parts(bits as *const u8, pixel_count * 4);
            let mut rgba = Vec::with_capacity(pixel_count * 4);
            for px in bgra.chunks_exact(4) {
                rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
            SelectObject(mem_dc, old);
            DeleteObject(bitmap);
            DeleteDC(mem_dc);
            ReleaseDC(0, screen_dc);
            if copied == 0 {
                return Err("could not capture the screen".into());
            }
            let mut png_bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut png_bytes, width as u32, height as u32);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
                writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
            }
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
            Ok(ScreenContext {
                window_title: title,
                app_name,
                width,
                height,
                controls,
                visible_text: String::new(),
                screenshot_base64: Some(encoded),
                captured_at_ms: now_ms(),
            })
        }
    }

    fn vk_for(name: &str) -> Option<u8> {
        let lower = name.trim().to_lowercase();
        let known = match lower.as_str() {
            "ctrl" | "control" => 0x11,
            "alt" => 0x12,
            "shift" => 0x10,
            "win" | "meta" => 0x5B,
            "enter" | "return" => 0x0D,
            "tab" => 0x09,
            "esc" | "escape" => 0x1B,
            "space" => 0x20,
            "backspace" => 0x08,
            "delete" | "del" => 0x2E,
            "up" => 0x26,
            "down" => 0x28,
            "left" => 0x25,
            "right" => 0x27,
            "home" => 0x24,
            "end" => 0x23,
            "pageup" => 0x21,
            "pagedown" => 0x22,
            "f1" => 0x70,
            "f2" => 0x71,
            "f3" => 0x72,
            "f4" => 0x73,
            "f5" => 0x74,
            "f6" => 0x75,
            _ => {
                if lower.len() == 1 {
                    let c = lower.chars().next().unwrap().to_ascii_uppercase();
                    return Some(c as u8);
                }
                return None;
            }
        };
        Some(known)
    }

    #[derive(Clone, Copy)]
    #[allow(non_snake_case)]
    #[repr(C)]
    struct MOUSEINPUT {
        dx: i32,
        dy: i32,
        mouseData: u32,
        dwFlags: u32,
        time: u32,
        dwExtraInfo: usize,
    }

    #[derive(Clone, Copy)]
    #[allow(non_snake_case)]
    #[repr(C)]
    struct KEYBDINPUT {
        wVk: u16,
        wScan: u16,
        dwFlags: u32,
        time: u32,
        dwExtraInfo: usize,
    }

    #[repr(C)]
    union INPUT_UNION {
        mi: MOUSEINPUT,
        ki: KEYBDINPUT,
    }

    #[repr(C)]
    struct INPUT {
        r#type: u32,
        u: INPUT_UNION,
    }

    fn send_mouse(flags: u32, data: u32) {
        let input = INPUT {
            r#type: 0,
            u: INPUT_UNION {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn send_key(vk: u16, scan: u16, flags: u32) {
        let input = INPUT {
            r#type: 1,
            u: INPUT_UNION {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
        }
    }

    static HELD_KEYS: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

    fn key_down(code: u8) {
        send_key(code as u16, 0, 0);
        if let Ok(mut held) = HELD_KEYS.lock() {
            if !held.contains(&code) {
                held.push(code);
            }
        }
    }

    fn key_up(code: u8) {
        send_key(code as u16, 0, KEYEVENTF_KEYUP);
        if let Ok(mut held) = HELD_KEYS.lock() {
            held.retain(|k| *k != code);
        }
    }

    pub fn release_held_keys() {
        let codes = HELD_KEYS
            .lock()
            .map(|mut held| std::mem::take(&mut *held))
            .unwrap_or_default();
        for code in codes.into_iter().rev() {
            send_key(code as u16, 0, KEYEVENTF_KEYUP);
        }
    }

    fn stopped() -> bool {
        crate::CONTROL.stopped()
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveInGetNumDevs() -> u32;
    }

    pub fn microphone_available() -> bool {
        unsafe { waveInGetNumDevs() > 0 }
    }

    pub fn act(action: &Action) -> Result<(), String> {
        if stopped() { return Err("stopped".into()); }
        unsafe {
            match action {
                Action::Click { x, y, target } => {
                    // Prefer the UI Automation element with this name when it is on screen.
                    let (tx, ty) = match target {
                        Some(name) => crate::platform::uia_find_target(GetForegroundWindow(), name)
                            .unwrap_or((*x, *y)),
                        None => (*x, *y),
                    };
                    if stopped() { return Err("stopped".into()); }
                    SetCursorPos(tx, ty);
                    send_mouse(MOUSEEVENTF_LEFTDOWN, 0);
                    send_mouse(MOUSEEVENTF_LEFTUP, 0);
                }
                Action::DoubleClick { x, y, target } => {
                    let (tx, ty) = match target {
                        Some(name) => crate::platform::uia_find_target(GetForegroundWindow(), name)
                            .unwrap_or((*x, *y)),
                        None => (*x, *y),
                    };
                    if stopped() { return Err("stopped".into()); }
                    SetCursorPos(tx, ty);
                    for _ in 0..2 {
                        if stopped() { return Err("stopped".into()); }
                        send_mouse(MOUSEEVENTF_LEFTDOWN, 0);
                        send_mouse(MOUSEEVENTF_LEFTUP, 0);
                    }
                }
                Action::Type { text } => {
                    for unit in text.encode_utf16() {
                        if stopped() {
                            return Err("stopped".into());
                        }
                        send_key(0, unit, KEYEVENTF_UNICODE);
                        send_key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
                    }
                }
                Action::KeyChord { keys } => {
                    let mut codes = Vec::new();
                    for key in keys {
                        codes.push(vk_for(key).ok_or_else(|| format!("unknown key \"{key}\""))?);
                    }
                    for code in &codes {
                        if stopped() {
                            release_held_keys();
                            return Err("stopped".into());
                        }
                        key_down(*code);
                        // Let the target window notice the modifier before the next key.
                        std::thread::sleep(std::time::Duration::from_millis(15));
                    }
                    for code in codes.iter().rev() {
                        key_up(*code);
                    }
                }
                Action::Scroll { dx, dy } => {
                    if *dy != 0 {
                        send_mouse(MOUSEEVENTF_WHEEL, *dy as u32);
                    }
                    if *dx != 0 {
                        send_mouse(MOUSEEVENTF_HWHEEL, *dx as u32);
                    }
                }
                Action::FocusWindow { title } => {
                    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                    let hwnd = FindWindowW(ptr::null(), wide.as_ptr());
                    if hwnd == 0 {
                        return Err(format!("no window titled \"{title}\""));
                    }
                    SetForegroundWindow(hwnd);
                }
                Action::Wait { ms } => std::thread::sleep(std::time::Duration::from_millis(*ms)),
                Action::Done { .. } | Action::Ask { .. } => {}
            }
        }
        Ok(())
    }
}
