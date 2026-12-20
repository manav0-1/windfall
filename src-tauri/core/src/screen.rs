use crate::redact::redact_text;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenContext {
    pub window_title: String,
    pub app_name: String,
    pub width: i32,
    pub height: i32,
    pub controls: Vec<String>,
    pub visible_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot_base64: Option<String>,
    pub captured_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenSummary {
    pub window_title: String,
    pub app_name: String,
    pub width: i32,
    pub height: i32,
    pub has_screenshot: bool,
    pub controls: Vec<String>,
    pub visible_text: String,
    pub truncated: bool,
}

impl ScreenContext {
    pub fn summary(&self, max_chars: usize) -> ScreenSummary {
        let mut budget = max_chars;
        let mut controls = Vec::new();
        for control in &self.controls {
            let clean = redact_text(control.trim());
            if clean.is_empty() {
                continue;
            }
            if clean.chars().count() > budget {
                break;
            }
            budget -= clean.chars().count();
            controls.push(clean);
        }
        let full_text = redact_text(&self.visible_text);
        let total = full_text.chars().count();
        let visible_text: String = full_text.chars().take(budget).collect();
        let truncated = visible_text.chars().count() < total;
        ScreenSummary {
            window_title: redact_text(&self.window_title),
            app_name: redact_text(&self.app_name),
            width: self.width,
            height: self.height,
            has_screenshot: self.screenshot_base64.is_some(),
            controls,
            visible_text,
            truncated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_and_truncates_screen_summary() {
        let screen = ScreenContext {
            window_title: "Mail - Password: hunter2".into(),
            app_name: "Outlook".into(),
            width: 1920,
            height: 1080,
            controls: vec!["Reply".into(), "Send".into(), "sk-abcdefghijklmnop".into()],
            visible_text: "a".repeat(200),
            screenshot_base64: None,
            captured_at_ms: 1_700_000_000_000,
        };
        let summary = screen.summary(60);
        assert!(!summary.window_title.contains("hunter2"));
        assert!(!summary.visible_text.contains("sk-"));
        assert!(summary.visible_text.chars().count() <= 60);
        assert!(summary.truncated);
        assert!(!summary.has_screenshot);
    }
}
