use crate::redact::redact_text;
use std::path::{Path, PathBuf};

pub const CRASH_FILE_NAME: &str = "last-crash.txt";

pub fn format_crash(message: &str, location: &str, version: &str) -> String {
    let short: String = message.chars().take(400).collect();
    let body = format!(
        "Windfall crash report\nversion: {version}\nlocation: {location}\nmessage: {short}\n"
    );
    redact_text(&body)
}

pub fn write_crash(
    dir: &Path,
    message: &str,
    location: &str,
    version: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(CRASH_FILE_NAME);
    std::fs::write(&path, format_crash(message, location, version)).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn read_crash(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(CRASH_FILE_NAME)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_and_limits_message() {
        let long = format!(
            "failed with key sk-abcdef123456 password: hunter2 {}",
            "x".repeat(600)
        );
        let report = format_crash(&long, "src/main.rs:10:5", "0.1.0");
        assert!(!report.contains("sk-abcdef123456"));
        assert!(!report.contains("hunter2"));
        assert!(report.contains("src/main.rs:10:5"));
        assert!(report.len() < 600);
    }

    #[test]
    fn writes_and_reads_crash_report() {
        let dir = std::env::temp_dir().join(format!("windfall-crash-{}", std::process::id()));
        let path = write_crash(&dir, "boom", "src/lib.rs:1:1", "0.1.0").unwrap();
        assert!(path.exists());
        let text = read_crash(&dir).unwrap();
        assert!(text.contains("message: boom"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
