use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

pub const PANIC_SHORTCUT: &str = "Ctrl+Alt+Esc";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    pub platform: &'static str,
    pub platform_label: &'static str,
    pub arch: &'static str,
    pub logical_cores: usize,
    pub app_version: String,
    pub panic_shortcut: &'static str,
    pub panic_shortcut_active: bool,
    pub checked_at_ms: u64,
    pub bridge: &'static str,
}

impl Readiness {
    pub fn collect(app_version: impl Into<String>, panic_shortcut_active: bool) -> Self {
        let platform = std::env::consts::OS;
        Self {
            platform,
            platform_label: platform_label(platform),
            arch: arch_label(std::env::consts::ARCH),
            logical_cores: std::thread::available_parallelism()
                .map(|cores| cores.get())
                .unwrap_or(1),
            app_version: app_version.into(),
            panic_shortcut: PANIC_SHORTCUT,
            panic_shortcut_active,
            checked_at_ms: now_ms(),
            bridge: "tauri",
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

fn platform_label(platform: &str) -> &'static str {
    match platform {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        _ => "Unknown platform",
    }
}

fn arch_label(arch: &str) -> &'static str {
    match arch {
        "x86_64" => "x64",
        "aarch64" => "ARM64",
        "x86" => "x86",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_this_build_and_machine() {
        let readiness = Readiness::collect("0.1.0-test", true);

        assert_eq!(readiness.platform, std::env::consts::OS);
        assert_eq!(readiness.app_version, "0.1.0-test");
        assert!(readiness.logical_cores >= 1);
        assert_eq!(readiness.panic_shortcut, "Ctrl+Alt+Esc");
        assert!(readiness.panic_shortcut_active);
        assert_eq!(readiness.bridge, "tauri");
        assert!(readiness.checked_at_ms > 1_700_000_000_000);
    }

    #[test]
    fn keeps_the_camel_case_ipc_contract() {
        let value = serde_json::to_value(Readiness::collect("0.1.0-test", false)).unwrap();

        for key in [
            "platform",
            "platformLabel",
            "arch",
            "logicalCores",
            "appVersion",
            "panicShortcut",
            "panicShortcutActive",
            "checkedAtMs",
            "bridge",
        ] {
            assert!(value.get(key).is_some(), "missing key {key}");
        }
        assert!(value.get("panic_shortcut_active").is_none());
        assert_eq!(value["panicShortcutActive"], false);
    }

    #[test]
    fn labels_platforms_and_architectures() {
        assert_eq!(platform_label("windows"), "Windows");
        assert_eq!(platform_label("macos"), "macOS");
        assert_eq!(platform_label("linux"), "Linux");
        assert_eq!(platform_label("plan9"), "Unknown platform");
        assert_eq!(arch_label("x86_64"), "x64");
        assert_eq!(arch_label("aarch64"), "ARM64");
        assert_eq!(arch_label("riscv64"), "unknown");
    }
}
