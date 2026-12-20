use crate::action::Action;
use crate::policy::{assess, Hazard};
use std::sync::atomic::{AtomicU8, Ordering};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StopReason {
    Done,
    Asked,
    StepLimit,
    Stuck,
    Cancelled,
    Hazard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Act(Action),
    Finish { summary: String },
    Ask { question: String },
    Stop { reason: StopReason, message: String },
}

pub struct LoopGuard {
    pub max_steps: usize,
    steps: usize,
    last_signature: Option<String>,
    repeats: u32,
}

impl LoopGuard {
    pub fn new(max_steps: usize) -> Self {
        Self {
            max_steps: max_steps.clamp(1, 50),
            steps: 0,
            last_signature: None,
            repeats: 0,
        }
    }

    pub fn steps(&self) -> usize {
        self.steps
    }

    pub fn decide(
        &mut self,
        action: Action,
        screen_text: &str,
        operator_approved: bool,
        cancelled: bool,
    ) -> Decision {
        if cancelled {
            return Decision::Stop {
                reason: StopReason::Cancelled,
                message: "Stopped by the panic key.".into(),
            };
        }
        match action {
            Action::Done { summary } => return Decision::Finish { summary },
            Action::Ask { question } => {
                return Decision::Stop {
                    reason: StopReason::Asked,
                    message: question.clone(),
                }
            }
            ref other => {
                if let Hazard::NeedsConfirmation(reason) =
                    assess(screen_text, other, operator_approved)
                {
                    return Decision::Stop {
                        reason: StopReason::Hazard,
                        message: reason,
                    };
                }
            }
        }
        if self.steps >= self.max_steps {
            return Decision::Stop {
                reason: StopReason::StepLimit,
                message: format!(
                    "Reached the {}-step limit without finishing.",
                    self.max_steps
                ),
            };
        }
        let signature = action.signature();
        if self.last_signature.as_deref() == Some(signature.as_str()) {
            self.repeats += 1;
        } else {
            self.repeats = 0;
            self.last_signature = Some(signature);
        }
        if self.repeats >= 2 {
            return Decision::Stop {
                reason: StopReason::Stuck,
                message: "The same action repeated with no visible change; stopping.".into(),
            };
        }
        self.steps += 1;
        Decision::Act(action)
    }
}

// Hold a permit across provider awaits so resuming cannot revive an old task.
#[derive(Default)]
pub struct RunControl(AtomicU8);

const ACTIVE: u8 = 1;
const STOPPED: u8 = 2;

pub struct RunPermit<'a>(&'a AtomicU8);

impl RunControl {
    pub const fn new() -> Self { Self(AtomicU8::new(0)) }
    pub fn begin(&self) -> Result<RunPermit<'_>, String> {
        self.0.compare_exchange(0, ACTIVE, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| RunPermit(&self.0))
            .map_err(|_| "The operator is stopped or already running.".into())
    }

    pub fn stop(&self) {
        self.0.fetch_or(STOPPED, Ordering::SeqCst);
    }

    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst) & STOPPED != 0
    }

    pub fn resume(&self) -> Result<(), String> {
        match self.0.compare_exchange(STOPPED, 0, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) | Err(0) => Ok(()),
            Err(_) => Err("Wait for the previous task to finish stopping, then resume.".into()),
        }
    }
}

impl Drop for RunPermit<'_> {
    fn drop(&mut self) {
        self.0.fetch_and(!ACTIVE, Ordering::SeqCst);
    }
}

#[test]
fn stop_survives_pending_work_and_requires_explicit_resume() {
    let control = RunControl::default();
    let task = control.begin().unwrap();
    assert!(control.begin().is_err());
    control.stop();
    assert!(control.resume().is_err());
    assert!(control.stopped());
    drop(task);
    assert!(control.begin().is_err());
    control.resume().unwrap();
    assert!(control.begin().is_ok());
    control.stop();
    assert!(control.begin().is_err());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_until_done_and_stops_on_limit() {
        let mut guard = LoopGuard::new(3);
        let click = Action::Click {
            x: 1,
            y: 2,
            target: None,
        };
        for x in 1..=3 {
            let action = Action::Click {
                x,
                y: 2,
                target: None,
            };
            assert!(matches!(
                guard.decide(action, "", false, false),
                Decision::Act(_)
            ));
        }
        let stop = guard.decide(click, "", false, false);
        assert!(matches!(
            stop,
            Decision::Stop {
                reason: StopReason::StepLimit,
                ..
            }
        ));
        assert_eq!(
            guard.decide(
                Action::Done {
                    summary: "ok".into()
                },
                "",
                false,
                false
            ),
            Decision::Finish {
                summary: "ok".into()
            }
        );
    }

    #[test]
    fn stops_when_stuck_cancelled_or_hazardous() {
        let mut guard = LoopGuard::new(10);
        let scroll = Action::Scroll { dx: 0, dy: -200 };
        assert!(matches!(
            guard.decide(scroll.clone(), "", false, false),
            Decision::Act(_)
        ));
        assert!(matches!(
            guard.decide(scroll.clone(), "", false, false),
            Decision::Act(_)
        ));
        assert!(matches!(
            guard.decide(scroll.clone(), "", false, false),
            Decision::Stop {
                reason: StopReason::Stuck,
                ..
            }
        ));
        assert!(matches!(
            guard.decide(Action::Wait { ms: 100 }, "", false, true),
            Decision::Stop {
                reason: StopReason::Cancelled,
                ..
            }
        ));
        let click = Action::Click {
            x: 1,
            y: 2,
            target: None,
        };
        assert!(matches!(
            guard.decide(click, "Pay now", false, false),
            Decision::Stop {
                reason: StopReason::Hazard,
                ..
            }
        ));
    }
}
