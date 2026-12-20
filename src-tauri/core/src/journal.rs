use crate::action::Action;
use crate::redact::redact_text;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub step: usize,
    pub action: String,
    pub outcome: String,
    pub at_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    entries: Vec<JournalEntry>,
}

impl Journal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, step: usize, action: &Action, outcome: &str, at_ms: u64) {
        let action_text = redact_text(&describe(action));
        let outcome_text = redact_text(outcome);
        self.entries.push(JournalEntry {
            step,
            action: action_text,
            outcome: outcome_text.chars().take(240).collect(),
            at_ms,
        });
        if self.entries.len() > 200 {
            let drop = self.entries.len() - 200;
            self.entries.drain(0..drop);
        }
    }

    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    pub fn support_bundle(&self) -> String {
        let mut out = String::from("Windfall support bundle\n");
        out.push_str("Keys, passwords and screenshots are not included.\n");
        for entry in &self.entries {
            out.push_str(&format!(
                "#{} {} -> {} ({})\n",
                entry.step, entry.action, entry.outcome, entry.at_ms
            ));
        }
        redact_text(&out)
    }
}

pub fn describe(action: &Action) -> String {
    match action {
        Action::Click { x, y, target } => {
            format!("click ({x},{y}) {}", target.as_deref().unwrap_or(""))
        }
        Action::DoubleClick { x, y, target } => {
            format!("doubleClick ({x},{y}) {}", target.as_deref().unwrap_or(""))
        }
        Action::Type { text } => {
            let short: String = text.chars().take(60).collect();
            format!("type \"{short}\"")
        }
        Action::KeyChord { keys } => format!("keyChord {}", keys.join("+")),
        Action::Scroll { dx, dy } => format!("scroll ({dx},{dy})"),
        Action::FocusWindow { title } => format!("focusWindow \"{title}\""),
        Action::Wait { ms } => format!("wait {ms}ms"),
        Action::Done { summary } => format!("done \"{summary}\""),
        Action::Ask { question } => format!("ask \"{question}\""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_and_caps_journal_and_bundle() {
        let mut journal = Journal::new();
        journal.push(
            1,
            &Action::Type {
                text: "password: hunter2".into(),
            },
            "typed sk-abcdefghijkl",
            1000,
        );
        assert!(!journal.entries()[0].action.contains("hunter2"));
        assert!(!journal.entries()[0].outcome.contains("sk-abcdef"));
        let bundle = journal.support_bundle();
        assert!(bundle.contains("screenshots are not included"));
        assert!(!bundle.contains("hunter2"));
        for i in 0..250 {
            journal.push(i, &Action::Wait { ms: 1 }, "ok", i as u64);
        }
        assert_eq!(journal.entries().len(), 200);
    }
}
