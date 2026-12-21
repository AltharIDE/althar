//! What the app answers when the runtime asks it something on the control channel, as Electron's main answers today
//! (docs/plans/native/main.md, 1), and what it does when the runtime says how it stands.
//!
//! Most of what main does for the runtime comes in later waves, and is refused until then. Sealing and opening a sign-in
//! with the system's keyring, usage, crashes and the answers to the app's own asks are the shell's services'
//! (`althar_shell::services`), which hear every event before the window does. The screenshots the agents' browser tools
//! take and the pages they drive are the app's web content's (pages.rs); the computer they use (wave 5) is refused with
//! a reason the runtime logs.

use althar_shell::runtime::{Answer, FromRuntime, ToRuntime};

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
    /// For the pages beside the conversations and the screenshots agents take (pages.rs).
    Pages(PagesAsk),
    /// Nothing the app does yet.
    Passed,
}

/// What the runtime asks of the app's web content.
#[derive(Clone, Debug, PartialEq)]
pub enum PagesAsk {
    /// A call of the agents' browser tools on its owner's page.
    Page {
        request_id: String,
        owner: serde_json::Value,
        call: serde_json::Value,
    },
    /// A screenshot of a page, offscreen.
    Shot {
        request_id: String,
        shot: serde_json::Value,
    },
    /// The ports Althar's runtime listens on, which no canvas may reach.
    Listening(Vec<u16>),
    /// Tasks over and projects removed: their pages close, and what the pages kept goes.
    Settled(Vec<String>),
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
        FromRuntime::Screenshot { request_id, shot } => Heard::Pages(PagesAsk::Shot {
            request_id: request_id.clone(),
            shot: shot.clone(),
        }),
        FromRuntime::Page {
            request_id,
            owner,
            call,
        } => Heard::Pages(PagesAsk::Page {
            request_id: request_id.clone(),
            owner: owner.clone(),
            call: call.clone(),
        }),
        FromRuntime::Listening { ports } => Heard::Pages(PagesAsk::Listening(ports.clone())),
        FromRuntime::Settled { owners } => Heard::Pages(PagesAsk::Settled(owners.clone())),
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
        // What streams, cancels and settles goes to the pages and the computer (wave 5); seals, usage and crashes are
        // the services' (above); the listening ports go to the previews (wave 5); a window the runtime closes is one
        // the shell already closed.
        _ => Heard::Passed,
    }
}

/// Why the native app refuses what Electron's main does: not yet, and which wave brings it. The runtime logs it with the
/// request it fails, and says its own words where a person sees the failure.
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
        // A seal is the services' to answer, with the keyring: nothing is answered here.
        assert_eq!(
            hear(&FromRuntime::Seal {
                request_id: "r1".into(),
                value: Hidden("secret".into()),
            }),
            Heard::Passed
        );
        assert_eq!(
            hear(&FromRuntime::Page {
                request_id: "r2".into(),
                owner: json!("task_1"),
                call: json!({ "op": "state" }),
            }),
            Heard::Pages(PagesAsk::Page {
                request_id: "r2".into(),
                owner: json!("task_1"),
                call: json!({ "op": "state" }),
            })
        );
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
            Heard::Pages(PagesAsk::Listening(vec![1]))
        );
    }
}
