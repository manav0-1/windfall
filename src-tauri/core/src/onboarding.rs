use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingInput {
    pub has_provider_key: bool,
    pub provider_needs_key: bool,
    pub model_configured: bool,
    pub panic_shortcut_active: bool,
    pub push_to_talk_registered: bool,
    pub mic_available: bool,
    pub screen_capture_ok: bool,
    #[serde(default)]
    pub webview2_available: bool,
    #[serde(default)]
    pub mic_permission_ok: bool,
    #[serde(default)]
    pub shortcut_conflict_free: bool,
    #[serde(default)]
    pub provider_tested_ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingStep {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingReport {
    pub steps: Vec<OnboardingStep>,
    pub ready: bool,
}

pub fn evaluate(input: &OnboardingInput) -> OnboardingReport {
    let step = |id: &str, label: &str, ok: bool, required: bool| OnboardingStep {
        id: id.into(),
        label: label.into(),
        ok,
        required,
    };
    let steps = vec![
        step(
            "webview2",
            "WebView2 runtime installed",
            input.webview2_available,
            true,
        ),
        step(
            "provider-key",
            "Model provider key saved",
            !input.provider_needs_key || input.has_provider_key,
            input.provider_needs_key,
        ),
        step("model", "Model name set", input.model_configured, true),
        step(
            "provider-test",
            "Provider answered a test request",
            input.provider_tested_ok,
            false,
        ),
        step(
            "panic",
            "Panic shortcut registered",
            input.panic_shortcut_active,
            true,
        ),
        step(
            "push-to-talk",
            "Push-to-talk key registered",
            input.push_to_talk_registered,
            true,
        ),
        step(
            "shortcut-conflict",
            "Shortcut keys do not conflict",
            input.shortcut_conflict_free,
            true,
        ),
        step("mic", "Microphone available", input.mic_available, true),
        step(
            "mic-permission",
            "Microphone access allowed",
            input.mic_permission_ok,
            true,
        ),
        step(
            "screen",
            "Screen capture works",
            input.screen_capture_ok,
            true,
        ),
    ];
    let ready = steps.iter().all(|s| s.ok || !s.required);
    OnboardingReport { steps, ready }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_input() -> OnboardingInput {
        OnboardingInput {
            has_provider_key: true,
            provider_needs_key: true,
            model_configured: true,
            panic_shortcut_active: true,
            push_to_talk_registered: true,
            mic_available: true,
            screen_capture_ok: true,
            webview2_available: true,
            mic_permission_ok: true,
            shortcut_conflict_free: true,
            provider_tested_ok: true,
        }
    }

    #[test]
    fn reports_ready_and_missing_items() {
        assert!(evaluate(&ok_input()).ready);
        let mut missing = ok_input();
        missing.mic_available = false;
        let report = evaluate(&missing);
        assert!(!report.ready);
        assert!(!report.steps.iter().find(|s| s.id == "mic").unwrap().ok);
        let mut ollama = ok_input();
        ollama.provider_needs_key = false;
        ollama.has_provider_key = false;
        assert!(evaluate(&ollama).ready);
    }

    #[test]
    fn checks_webview_permission_and_conflict() {
        for field in 0..3 {
            let mut input = ok_input();
            let id = match field {
                0 => {
                    input.webview2_available = false;
                    "webview2"
                }
                1 => {
                    input.mic_permission_ok = false;
                    "mic-permission"
                }
                _ => {
                    input.shortcut_conflict_free = false;
                    "shortcut-conflict"
                }
            };
            let report = evaluate(&input);
            assert!(!report.ready, "{id} should block readiness");
            let step = report.steps.iter().find(|s| s.id == id).unwrap();
            assert!(!step.ok && step.required);
        }
        let mut untested = ok_input();
        untested.provider_tested_ok = false;
        let report = evaluate(&untested);
        assert!(report.ready);
        let step = report
            .steps
            .iter()
            .find(|s| s.id == "provider-test")
            .unwrap();
        assert!(!step.ok && !step.required);
    }
}
