use crate::action::Action;

const HAZARD_PHRASES: &[(&str, &str)] = &[
    ("card number", "payment details"),
    ("credit card", "payment details"),
    ("cvv", "payment details"),
    ("bank account", "payment details"),
    ("place order", "a purchase"),
    ("buy now", "a purchase"),
    ("pay now", "a payment"),
    ("delete permanently", "permanent deletion"),
    ("permanently delete", "permanent deletion"),
    ("format disk", "disk formatting"),
    ("reset this pc", "a system reset"),
    ("uninstall", "an uninstall"),
    ("enter your password", "a password prompt"),
    ("confirm password", "a password prompt"),
    ("transfer funds", "a money transfer"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hazard {
    None,
    NeedsConfirmation(String),
}

pub fn assess(screen_text: &str, action: &Action, operator_approved: bool) -> Hazard {
    if operator_approved
        || action.is_terminal()
        || matches!(
            action,
            Action::Wait { .. } | Action::Scroll { .. } | Action::FocusWindow { .. }
        )
    {
        return Hazard::None;
    }
    let lower = screen_text.to_lowercase();
    for (phrase, label) in HAZARD_PHRASES {
        if lower.contains(phrase) {
            return Hazard::NeedsConfirmation(format!(
                "The screen shows {label}; confirm before Windfall acts."
            ));
        }
    }
    if let Action::KeyChord { keys } = action {
        let joined = keys.join("+").to_lowercase();
        if joined.contains("delete") && joined.contains("shift") {
            return Hazard::NeedsConfirmation(
                "Shift+Delete deletes permanently; confirm before Windfall acts.".into(),
            );
        }
    }
    Hazard::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_hazardous_screens_until_approved() {
        let click = Action::Click {
            x: 1,
            y: 2,
            target: None,
        };
        assert_eq!(
            assess("Shopping cart - Place Order", &click, false),
            Hazard::NeedsConfirmation(
                "The screen shows a purchase; confirm before Windfall acts.".into()
            )
        );
        assert_eq!(
            assess("Shopping cart - Place Order", &click, true),
            Hazard::None
        );
        assert_eq!(assess("Notepad", &click, false), Hazard::None);
        let del = Action::KeyChord {
            keys: vec!["Shift".into(), "Delete".into()],
        };
        assert!(matches!(
            assess("File Explorer", &del, false),
            Hazard::NeedsConfirmation(_)
        ));
        let done = Action::Done {
            summary: "x".into(),
        };
        assert_eq!(assess("Place Order", &done, false), Hazard::None);
    }
}
