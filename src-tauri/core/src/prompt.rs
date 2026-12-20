use crate::screen::ScreenSummary;

pub const SYSTEM_PROMPT: &str = "You are Windfall, a Windows desktop operator. Reply with exactly one JSON object and nothing else. Allowed actions: click {x,y,target?}, doubleClick {x,y,target?}, type {text}, keyChord {keys:[...]}, scroll {dx,dy}, focusWindow {title}, wait {ms}, done {summary}, ask {question}. Coordinates are in screen pixels of the screenshot/context. Take the single next action only. Never enter payment details, delete data permanently, or type passwords: use ask instead.";

pub fn build_user_prompt(goal: &str, screen: &ScreenSummary, max_chars: usize) -> String {
    let mut out = String::new();
    out.push_str("Goal: ");
    out.push_str(goal.trim());
    out.push_str("\n\nScreen: ");
    out.push_str(&screen.app_name);
    out.push_str(" | window: ");
    out.push_str(&screen.window_title);
    out.push_str(&format!(" | size: {}x{}", screen.width, screen.height));
    if screen.has_screenshot {
        out.push_str(" | screenshot attached");
    }
    out.push('\n');
    if !screen.controls.is_empty() {
        out.push_str("Controls:\n");
        for control in &screen.controls {
            out.push_str("- ");
            out.push_str(control);
            out.push('\n');
        }
    }
    out.push_str("Visible text:\n");
    out.push_str(&screen.visible_text);
    if screen.truncated {
        out.push_str("\n[truncated]");
    }
    out.push_str("\n\nReply with the next single action as JSON.");
    truncate_chars(&out, max_chars)
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let kept: String = text.chars().take(max_chars.saturating_sub(12)).collect();
    format!("{kept}\n[truncated]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_prompt_within_budget() {
        let screen = ScreenSummary {
            window_title: "Notepad".into(),
            app_name: "Notepad".into(),
            width: 800,
            height: 600,
            has_screenshot: true,
            controls: vec!["File".into(), "Edit".into()],
            visible_text: "x".repeat(500),
            truncated: false,
        };
        let prompt = build_user_prompt("write hello", &screen, 200);
        assert!(prompt.chars().count() <= 200);
        assert!(prompt.contains("[truncated]"));
        let full = build_user_prompt("write hello", &screen, 5000);
        assert!(full.contains("Goal: write hello"));
        assert!(full.contains("File"));
        assert!(full.contains("screenshot attached"));
    }
}
