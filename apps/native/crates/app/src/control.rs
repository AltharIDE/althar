//! What the app answers when the runtime asks it something on the control channel, as Electron's main answers today
//! (docs/plans/native/main.md, 1), and what it does when the runtime says how it stands.
//!
//! Sealing and opening a sign-in
//! with the system's keyring, usage, crashes and the answers to the app's own asks are the shell's services'
//! (`althar_shell::services`), which hear every event before the window does. The screenshots the agents' browser tools
//! take and the pages they drive are the app's web content's (pages.rs), and the computer they use is computer.rs's,
//! which hears it all first.

use althar_shell::runtime::FromRuntime;

/// What becomes of something the runtime said.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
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
    /// The runtime gave up on a call: its agent stopped, or it waited too long.
    PageCancel(String),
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
        FromRuntime::PageCancel { request_id } => {
            Heard::Pages(PagesAsk::PageCancel(request_id.clone()))
        }
        FromRuntime::Listening { ports } => Heard::Pages(PagesAsk::Listening(ports.clone())),
        FromRuntime::Settled { owners } => Heard::Pages(PagesAsk::Settled(owners.clone())),
        FromRuntime::ProfileInUse { reason } => Heard::Stopped(Stop::ProfileInUse {
            reason: reason.clone(),
        }),
        FromRuntime::StoreFailed { reason, .. } => Heard::Stopped(Stop::StoreFailed {
            reason: reason.clone(),
        }),
        // The computer is computer.rs's; seals, usage and crashes are the services' (above); a window the runtime
        // closes is one the shell already closed.
        _ => Heard::Passed,
    }
}

#[cfg(test)]
mod tests {
    use althar_shell::runtime::Hidden;
    use serde_json::json;

    use super::*;

    #[test]
    fn hands_the_pages_what_is_theirs_and_leaves_what_is_the_services() {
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
