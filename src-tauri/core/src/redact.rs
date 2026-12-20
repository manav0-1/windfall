const CARD_MARKER: &str = "[redacted card]";
const KEY_MARKER: &str = "[redacted key]";
const SECRET_MARKER: &str = "[redacted secret]";

pub fn redact_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for (index, line) in input.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str(&redact_line(line));
    }
    out
}

fn redact_line(line: &str) -> String {
    let mut current = line.to_string();
    if let Some(redacted) = redact_assignment(&current) {
        current = redacted;
    }
    current = redact_prefixed_tokens(&current, "sk-", KEY_MARKER);
    current = redact_prefixed_tokens(&current, "AIza", KEY_MARKER);
    current = redact_prefixed_tokens(&current, "Bearer ", SECRET_MARKER);
    redact_card_numbers(&current)
}

fn redact_assignment(line: &str) -> Option<String> {
    let lower = line.to_lowercase();
    for needle in [
        "password", "passwd", "api_key", "api key", "secret", "token",
    ] {
        let mut search_from = 0;
        while let Some(pos) = lower[search_from..].find(needle) {
            let at = search_from + pos;
            let after = &line[at + needle.len()..];
            if let Some(sep) = after.find([':', '=']) {
                let value_start = at + needle.len() + sep + 1;
                let value = &line[value_start..];
                let trimmed_start = value.len() - value.trim_start().len();
                let value_trimmed = value.trim_start();
                if value_trimmed.is_empty() {
                    search_from = at + needle.len();
                    continue;
                }
                let end = value_trimmed
                    .find(|c: char| c.is_whitespace() || c == ',')
                    .unwrap_or(value_trimmed.len());
                if end == 0 {
                    search_from = at + needle.len();
                    continue;
                }
                let start_idx = value_start + trimmed_start;
                let mut result = String::with_capacity(line.len());
                result.push_str(&line[..start_idx]);
                result.push_str(SECRET_MARKER);
                result.push_str(&line[start_idx + end..]);
                return Some(result);
            }
            search_from = at + needle.len();
        }
    }
    None
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

fn redact_prefixed_tokens(line: &str, prefix: &str, marker: &str) -> String {
    let mut result = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(pos) = rest.find(prefix) {
        result.push_str(&rest[..pos]);
        let after = &rest[pos + prefix.len()..];
        let end = after
            .find(|c: char| !is_token_char(c))
            .unwrap_or(after.len());
        if end >= 6 {
            result.push_str(marker);
            rest = &after[end..];
        } else {
            result.push_str(prefix);
            rest = after;
        }
    }
    result.push_str(rest);
    result
}

fn redact_card_numbers(line: &str) -> String {
    let mut result = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            result.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        let mut digits = Vec::new();
        let mut groups = 0;
        while i < chars.len() {
            if chars[i].is_ascii_digit() {
                digits.push(chars[i]);
                i += 1;
            } else if (chars[i] == ' ' || chars[i] == '-')
                && i + 1 < chars.len()
                && chars[i + 1].is_ascii_digit()
                && groups < 4
            {
                groups += 1;
                i += 1;
            } else {
                break;
            }
        }
        let digit_count = digits.len();
        if (13..=19).contains(&digit_count) && groups >= 2 {
            result.push_str(CARD_MARKER);
        } else {
            result.extend(&chars[start..i]);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_keys_tokens_and_passwords() {
        let text = "key sk-proj-abc123456789 here\nBearer eyJhbGciOiJIUzI1NiJ9.payload\npassword: hunter2\napi_key=AIzaSyA1234567890";
        let redacted = redact_text(text);
        assert!(!redacted.contains("sk-proj"));
        assert!(!redacted.contains("eyJhbGci"));
        assert!(!redacted.contains("hunter2"));
        assert!(!redacted.contains("AIzaSyA"));
        assert!(redacted.contains("[redacted key]"));
        assert!(redacted.contains("[redacted secret]"));
    }

    #[test]
    fn hides_card_numbers_but_keeps_dates() {
        assert_eq!(
            redact_text("card 4242 4242 4242 4242 exp 12/29"),
            "card [redacted card] exp 12/29"
        );
        assert_eq!(redact_text("order 12345 shipped"), "order 12345 shipped");
    }
}
