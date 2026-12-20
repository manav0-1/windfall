use serde::{Deserialize, Serialize};
use std::fmt;

pub const MAX_SCROLL: i32 = 2000;
pub const MAX_WAIT_MS: u64 = 10_000;
pub const MAX_TYPE_CHARS: usize = 8_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Action {
    Click {
        x: i32,
        y: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    DoubleClick {
        x: i32,
        y: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    Type {
        text: String,
    },
    KeyChord {
        keys: Vec<String>,
    },
    Scroll {
        dx: i32,
        dy: i32,
    },
    FocusWindow {
        title: String,
    },
    Wait {
        ms: u64,
    },
    Done {
        summary: String,
    },
    Ask {
        question: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionError {
    Empty,
    NotJson,
    UnknownAction(String),
    OutOfBounds(i32, i32),
    BadScroll,
    BadWait,
    EmptyText,
    BadKeys,
    TooLong,
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActionError::Empty => write!(f, "the model returned an empty reply"),
            ActionError::NotJson => write!(f, "the reply did not contain a JSON action"),
            ActionError::UnknownAction(name) => write!(f, "unknown action \"{name}\""),
            ActionError::OutOfBounds(x, y) => write!(f, "point ({x}, {y}) is outside the screen"),
            ActionError::BadScroll => write!(f, "scroll amount is too large"),
            ActionError::BadWait => write!(f, "wait is longer than 10 seconds"),
            ActionError::EmptyText => write!(f, "nothing to type"),
            ActionError::BadKeys => write!(f, "a key chord needs 1 to 4 keys"),
            ActionError::TooLong => write!(f, "typed text is longer than 8000 characters"),
        }
    }
}

impl std::error::Error for ActionError {}

impl Action {
    pub fn parse(raw: &str, screen_width: i32, screen_height: i32) -> Result<Action, ActionError> {
        let cleaned = strip_fence(raw.trim());
        if cleaned.is_empty() {
            return Err(ActionError::Empty);
        }
        let value: serde_json::Value = parse_first_object(cleaned).ok_or(ActionError::NotJson)?;
        let action = match value.get("action").and_then(|v| v.as_str()) {
            Some(name) => name.to_string(),
            None => return Err(ActionError::NotJson),
        };
        let action = match action.as_str() {
            "click" | "doubleClick" | "type" | "keyChord" | "scroll" | "focusWindow" | "wait"
            | "done" | "ask" => action,
            other => return Err(ActionError::UnknownAction(other.to_string())),
        };
        let mut value = value;
        value["action"] = serde_json::Value::String(action);
        let parsed: Action = serde_json::from_value(value).map_err(|_| ActionError::NotJson)?;
        parsed.validate(screen_width, screen_height)?;
        Ok(parsed)
    }

    pub fn validate(&self, screen_width: i32, screen_height: i32) -> Result<(), ActionError> {
        match self {
            Action::Click { x, y, .. } | Action::DoubleClick { x, y, .. } => {
                if *x < 0 || *y < 0 || *x >= screen_width || *y >= screen_height {
                    return Err(ActionError::OutOfBounds(*x, *y));
                }
            }
            Action::Type { text } => {
                if text.is_empty() {
                    return Err(ActionError::EmptyText);
                }
                if text.chars().count() > MAX_TYPE_CHARS {
                    return Err(ActionError::TooLong);
                }
            }
            Action::KeyChord { keys } => {
                if keys.is_empty() || keys.len() > 4 || keys.iter().any(|k| k.trim().is_empty()) {
                    return Err(ActionError::BadKeys);
                }
            }
            Action::Scroll { dx, dy } => {
                if dx.abs() > MAX_SCROLL || dy.abs() > MAX_SCROLL {
                    return Err(ActionError::BadScroll);
                }
            }
            Action::Wait { ms } => {
                if *ms > MAX_WAIT_MS {
                    return Err(ActionError::BadWait);
                }
            }
            Action::FocusWindow { title } => {
                if title.trim().is_empty() {
                    return Err(ActionError::EmptyText);
                }
            }
            Action::Done { .. } | Action::Ask { .. } => {}
        }
        Ok(())
    }

    pub fn signature(&self) -> String {
        match self {
            Action::Click { x, y, .. } => format!("click:{x},{y}"),
            Action::DoubleClick { x, y, .. } => format!("doubleClick:{x},{y}"),
            Action::Type { text } => format!("type:{}", text.chars().take(40).collect::<String>()),
            Action::KeyChord { keys } => format!("keyChord:{}", keys.join("+")),
            Action::Scroll { dx, dy } => format!("scroll:{dx},{dy}"),
            Action::FocusWindow { title } => format!("focusWindow:{title}"),
            Action::Wait { ms } => format!("wait:{ms}"),
            Action::Done { summary } => {
                format!("done:{}", summary.chars().take(40).collect::<String>())
            }
            Action::Ask { question } => {
                format!("ask:{}", question.chars().take(40).collect::<String>())
            }
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Action::Done { .. } | Action::Ask { .. })
    }
}

fn strip_fence(text: &str) -> &str {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let rest = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        let rest = rest.trim_start();
        if let Some(end) = rest.rfind("```") {
            return rest[..end].trim();
        }
        return rest.trim();
    }
    trimmed
}

fn parse_first_object(text: &str) -> Option<serde_json::Value> {
    let bytes = text.as_bytes();
    let start = bytes.iter().position(|b| *b == b'{')?;
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, byte) in bytes[start..].iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match *byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    let end = start + offset + 1;
                    return serde_json::from_str(&text[start..end]).ok();
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_and_plain_actions() {
        let click = Action::parse(
            "```json\n{\"action\":\"click\",\"x\":10,\"y\":20}\n```",
            100,
            100,
        )
        .unwrap();
        assert_eq!(
            click,
            Action::Click {
                x: 10,
                y: 20,
                target: None
            }
        );
        let done =
            Action::parse("Sure: {\"action\":\"done\",\"summary\":\"Sent\"}", 100, 100).unwrap();
        assert!(done.is_terminal());
    }

    #[test]
    fn rejects_bad_actions_and_bounds() {
        assert_eq!(Action::parse("", 100, 100), Err(ActionError::Empty));
        assert_eq!(
            Action::parse("no json here", 100, 100),
            Err(ActionError::NotJson)
        );
        assert_eq!(
            Action::parse("{\"action\":\"teleport\"}", 100, 100),
            Err(ActionError::UnknownAction("teleport".into()))
        );
        assert_eq!(
            Action::parse("{\"action\":\"click\",\"x\":100,\"y\":5}", 100, 100),
            Err(ActionError::OutOfBounds(100, 5))
        );
        assert_eq!(
            Action::parse("{\"action\":\"keyChord\",\"keys\":[]}", 100, 100),
            Err(ActionError::BadKeys)
        );
        assert_eq!(
            Action::parse("{\"action\":\"wait\",\"ms\":60000}", 100, 100),
            Err(ActionError::BadWait)
        );
    }

    #[test]
    fn emits_camel_case_json() {
        let action = Action::DoubleClick {
            x: 1,
            y: 2,
            target: Some("Save".into()),
        };
        let value = serde_json::to_value(&action).unwrap();
        assert_eq!(value["action"], "doubleClick");
        assert_eq!(value["target"], "Save");
    }
}
