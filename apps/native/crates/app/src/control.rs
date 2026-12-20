//! What the app answers when the runtime asks it something on the control channel, as Electron's main answers today
//! (docs/plans/native/main.md, 1), and what it does when the runtime says how it stands.
//!
//! Most of what main does for the runtime comes in later waves, and is refused until then in words the runtime passes on:
//! sealing and opening sign-ins in the system's keyring (wave 4; with the fakes, sign-ins stay in memory and never
//! ask), the screenshots the agents' browser tools take, the pages they drive and the computer they use (wave 5).

use althar_shell::runtime::{Answer, FromRuntime, Sealed, ToRuntime};

/// What becomes of something the runtime said.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// An answer to post back.
    Answer(ToRuntime),
    /// How far it has come in starting: for the log, and a test waiting on it.
    Stage(String),
    /// The workspace serves the window.
    Ready,
    /// The store can't be served: the window says why, and the runtime is not asked again.
    Stopped(Stop),
    /// Nothing the app does yet.
    Passed,
}

/// Why the store isn't served.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    ProfileInUse { reason: String },
    StoreFailed { reason: String },
}

pub fn hear(said: &FromRuntime) -> Heard {
    match said {
        FromRuntime::StartupStage { stage } => Heard::Stage(stage.clone()),
        FromRuntime::RuntimeReady => Heard::Ready,
        FromRuntime::Seal { request_id, .. } | FromRuntime::Open { request_id, .. } => {
            Heard::Answer(ToRuntime::Sealed {
                request_id: request_id.clone(),
                sealed: Sealed {
                    error: Some(refused("the system's keyring (wave 4)")),
                    keyring: true,
                    ..Sealed::default()
                },
            })
        }
        FromRuntime::Screenshot { request_id, .. } => Heard::Answer(ToRuntime::ScreenshotTaken {
            request_id: request_id.clone(),
            answer: failed("screenshots (wave 5)"),
        }),
        FromRuntime::Page { request_id, .. } => Heard::Answer(ToRuntime::PageDone {
            request_id: request_id.clone(),
            answer: failed("pages (wave 5)"),
        }),
        FromRuntime::Computer { id, .. } => Heard::Answer(ToRuntime::ComputerDone {
            request_id: id.clone(),
            answer: failed("the computer (wave 5)"),
        }),
        FromRuntime::ProfileInUse { reason } => Heard::Stopped(Stop::ProfileInUse {
            reason: reason.clone(),
        }),
        FromRuntime::StoreFailed { reason, .. } => Heard::Stopped(Stop::StoreFailed {
            reason: reason.clone(),
        }),
        // What streams, cancels and settles goes to the pages and the computer (wave 5); usage and crashes to the menu
        // bar and the crash reports (wave 4); the listening ports to the previews (wave 5); a window the runtime closes
        // is one the shell already closed.
        _ => Heard::Passed,
    }
}

/// Why the native app refuses what Electron's main does: not yet, and which wave brings it. Never shown as words of
/// the app's: the runtime logs it, and says its own words where it fails.
fn refused(what: &str) -> String {
    format!("the native app has no {what} yet")
}

fn failed(what: &str) -> Answer {
    Answer {
        value: None,
        error: Some(refused(what)),
    }
}

#[cfg(test)]
mod tests {
    use althar_shell::runtime::Hidden;
    use serde_json::json;

    use super::*;

    #[test]
    fn refuses_what_it_cant_do_yet_with_the_request_it_answers() {
        let Heard::Answer(ToRuntime::Sealed { request_id, sealed }) = hear(&FromRuntime::Seal {
            request_id: "r1".into(),
            value: Hidden("secret".into()),
        }) else {
            panic!("an answer");
        };
        assert_eq!(request_id, "r1");
        assert!(sealed.keyring && sealed.value.is_none() && sealed.error.is_some());
        let Heard::Answer(ToRuntime::PageDone { request_id, answer }) = hear(&FromRuntime::Page {
            request_id: "r2".into(),
            owner: json!({}),
            call: json!({}),
        }) else {
            panic!("an answer");
        };
        assert_eq!(request_id, "r2");
        assert!(answer.error.is_some());
        assert!(matches!(
            hear(&FromRuntime::Computer {
                id: "c".into(),
                owner: json!({}),
                call: json!({})
            }),
            Heard::Answer(ToRuntime::ComputerDone { .. })
        ));
    }

    #[test]
    fn hears_how_the_runtime_stands() {
        assert_eq!(hear(&FromRuntime::RuntimeReady), Heard::Ready);
        assert_eq!(
            hear(&FromRuntime::ProfileInUse {
                reason: "held".into()
            }),
            Heard::Stopped(Stop::ProfileInUse {
                reason: "held".into()
            })
        );
        assert_eq!(
            hear(&FromRuntime::Listening { ports: vec![1] }),
            Heard::Passed
        );
    }
}
