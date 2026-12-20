use crate::providers::ProviderKind;
use crate::readiness::PANIC_SHORTCUT;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub provider: String,
    pub model: String,
    pub push_to_talk: String,
    pub pause_on_battery: bool,
    pub launch_at_login: bool,
    pub allow_hazardous: bool,
    pub max_steps: usize,
    pub prompt_char_budget: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: "openai".into(),
            model: ProviderKind::Openai.default_model().into(),
            push_to_talk: "Ctrl+Space".into(),
            pause_on_battery: true,
            launch_at_login: false,
            allow_hazardous: false,
            max_steps: 12,
            prompt_char_budget: 12_000,
        }
    }
}

/// Canonical form of a key chord so "control+Space" and "Ctrl+SPACE" compare equal.
pub fn normalize_shortcut(combo: &str) -> String {
    let mut parts: Vec<String> = combo
        .split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| !part.is_empty())
        .map(|part| match part.as_str() {
            "control" | "ctl" => "ctrl".to_string(),
            "windows" | "meta" | "super" | "cmd" => "win".to_string(),
            "escape" => "esc".to_string(),
            "spacebar" => "space".to_string(),
            "option" => "alt".to_string(),
            other => other.to_string(),
        })
        .collect();
    parts.sort();
    parts.join("+")
}

pub fn shortcuts_conflict(a: &str, b: &str) -> bool {
    let left = normalize_shortcut(a);
    !left.is_empty() && left == normalize_shortcut(b)
}

/// Combinations Windows itself owns, so registration would fail or fight the OS.
pub fn is_reserved_shortcut(combo: &str) -> bool {
    const RESERVED: [&str; 7] = [
        "ctrl+alt+del",
        "ctrl+shift+esc",
        "alt+tab",
        "alt+f4",
        "alt+esc",
        "ctrl+esc",
        "win+l",
    ];
    let wanted = normalize_shortcut(combo);
    !wanted.is_empty() && RESERVED.iter().any(|r| normalize_shortcut(r) == wanted)
}

impl Settings {
    pub fn normalized(mut self) -> Result<Self, String> {
        let kind = ProviderKind::parse(&self.provider)
            .ok_or_else(|| format!("unknown provider \"{}\"", self.provider))?;
        self.model = self.model.trim().to_string();
        if self.model.is_empty() {
            self.model = kind.default_model().to_string();
        }
        self.push_to_talk = self.push_to_talk.trim().to_string();
        if self.push_to_talk.is_empty() {
            self.push_to_talk = "Ctrl+Space".into();
        }
        if shortcuts_conflict(&self.push_to_talk, PANIC_SHORTCUT) {
            return Err("the push-to-talk key cannot be the panic shortcut".into());
        }
        if is_reserved_shortcut(&self.push_to_talk) {
            return Err(format!(
                "\"{}\" is reserved by Windows; pick another push-to-talk key",
                self.push_to_talk
            ));
        }
        self.max_steps = self.max_steps.clamp(1, 50);
        self.prompt_char_budget = self.prompt_char_budget.clamp(1_000, 60_000);
        Ok(self)
    }

    pub fn provider_kind(&self) -> Option<ProviderKind> {
        ProviderKind::parse(&self.provider)
    }

    pub fn shortcut_conflict_free(&self) -> bool {
        !shortcuts_conflict(&self.push_to_talk, PANIC_SHORTCUT)
            && !is_reserved_shortcut(&self.push_to_talk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_defaults_and_rejects_panic_key() {
        let settings = Settings {
            provider: "ollama".into(),
            model: "  ".into(),
            max_steps: 999,
            ..Default::default()
        }
        .normalized()
        .unwrap();
        assert_eq!(settings.model, "llama3.2-vision");
        assert_eq!(settings.max_steps, 50);
        let bad = Settings {
            push_to_talk: "ctrl+alt+esc".into(),
            ..Default::default()
        };
        assert!(bad.normalized().is_err());
        let unknown = Settings {
            provider: "mystery".into(),
            ..Default::default()
        };
        assert!(unknown.normalized().is_err());
    }

    #[test]
    fn detects_conflicts_with_panic_and_reserved_keys() {
        assert!(shortcuts_conflict("Alt+Control+Escape", "ctrl+alt+esc"));
        assert!(!shortcuts_conflict("Control+Space", "Ctrl+Alt+Esc"));
        assert!(is_reserved_shortcut("Alt+Tab"));
        assert!(is_reserved_shortcut("ctrl+shift+escape"));
        assert!(!is_reserved_shortcut("Ctrl+Space"));
        let reserved = Settings {
            push_to_talk: "alt+f4".into(),
            ..Default::default()
        };
        assert!(reserved.normalized().is_err());
        let free = Settings {
            push_to_talk: "Control+Space".into(),
            ..Default::default()
        };
        assert!(free.clone().normalized().is_ok());
        assert!(free.shortcut_conflict_free());
    }
}
