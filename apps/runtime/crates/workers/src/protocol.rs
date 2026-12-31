//! The worker protocol (packages/worker-protocol): its messages, which version of it the two sides speak, and the first words of a
//! worker's exchange. A worker's ID in a message is only a claim, checked against the certificate it came in by.

use prost::Message;

use crate::is_protocol_id;

/// The protocol's messages, as its schema has them.
#[allow(missing_debug_implementations, clippy::all, clippy::pedantic)]
pub mod wire {
    include!(concat!(env!("OUT_DIR"), "/althar.worker.v1.rs"));
}

/// The version this workspace speaks.
pub const VERSION: u32 = 2;
/// The longest a message is, either way.
pub const MOST_FRAME: usize = 4096;

/// The version a workspace that speaks `workspace` talks to a worker that speaks `least` to `most` in: the newest both speak. A
/// worker one version behind is served as well as one of its own, so one updated ahead of its workers keeps them until their own
/// updates come; none further behind, and none ahead.
pub fn version_of(least: u32, most: u32, workspace: u32) -> Option<u32> {
    let version = most.min(workspace);
    let serves = least >= 1 && least <= most && version >= least && version + 1 >= workspace;
    serves.then_some(version)
}

/// What a worker whose protocol isn't served hears: which of the two to update.
pub fn version_refused(least: u32, workspace: u32) -> &'static str {
    if least > workspace {
        "This worker’s release is newer than its workspace’s. Update Althar on the workspace."
    } else {
        "This worker’s release is too old for its workspace. Update the worker."
    }
}

/// Why a worker's first words were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelloRefused {
    Invalid(&'static str),
    WrongWorker,
}

/// Who an exchange is between, as the workspace knows it before it reads what the worker claims.
#[derive(Clone, Copy, Debug)]
pub struct Binding<'a> {
    pub workspace_id: &'a str,
    pub worker_id: &'a str,
    pub session_id: &'a str,
}

/// Answers a worker's hello: the version, and what each side says it does.
pub fn greet(bytes: &[u8], binding: Binding<'_>) -> Result<wire::HomeHello, HelloRefused> {
    let Binding {
        workspace_id,
        worker_id,
        session_id,
    } = binding;
    let ids = [
        (workspace_id, "home_"),
        (worker_id, "wrk_"),
        (session_id, "wsn_"),
    ];
    if ids.iter().any(|(id, prefix)| !is_protocol_id(id, prefix)) {
        return Err(HelloRefused::Invalid("InvalidIdentity"));
    }
    if bytes.len() > MOST_FRAME {
        return Err(HelloRefused::Invalid("OversizedFrame"));
    }
    let frame = wire::WorkerFrame::decode(bytes);
    let Ok(Some(wire::worker_frame::Payload::Hello(hello))) = frame.map(|frame| frame.payload)
    else {
        return Err(HelloRefused::Invalid("InvalidFrame"));
    };
    if hello.worker_id != worker_id {
        return Err(HelloRefused::WrongWorker);
    }
    let version = version_of(hello.min_version, hello.max_version, VERSION)
        .ok_or_else(|| HelloRefused::Invalid(version_refused(hello.min_version, VERSION)))?;
    let diagnostics = hello.accepts_diagnostics;
    let renewal = diagnostics && hello.renews_diagnostic_lease;
    let logs = renewal && hello.streams_diagnostic_logs;
    Ok(wire::HomeHello {
        home_id: workspace_id.to_owned(),
        worker_id: worker_id.to_owned(),
        session_id: session_id.to_owned(),
        version,
        supports_diagnostics: diagnostics,
        supports_diagnostic_lease_renewal: renewal,
        supports_diagnostic_logs: logs,
        supports_project_commands: logs && hello.accepts_project_commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_version_both_speak_is_spoken_and_none_far_behind_or_ahead() {
        let served = [
            ((1, 2, 2), Some(2)),
            ((1, 1, 2), Some(1)),
            ((2, 9, 2), Some(2)),
            ((1, 1, 3), None),
            ((3, 4, 2), None),
            ((0, 2, 2), None),
            ((2, 1, 2), None),
        ];
        for ((least, most, workspace), version) in served {
            assert_eq!(
                version_of(least, most, workspace),
                version,
                "{least} to {most}"
            );
        }
        assert!(
            version_refused(3, 2).contains("newer") && version_refused(1, 3).contains("too old")
        );
    }

    fn hello(worker_id: &str) -> wire::WorkerHello {
        wire::WorkerHello {
            worker_id: worker_id.to_owned(),
            min_version: 1,
            max_version: 2,
            accepts_diagnostics: true,
            renews_diagnostic_lease: true,
            streams_diagnostic_logs: false,
            accepts_project_commands: true,
        }
    }

    fn sent(hello: wire::WorkerHello) -> Vec<u8> {
        let payload = Some(wire::worker_frame::Payload::Hello(hello));
        wire::WorkerFrame { payload }.encode_to_vec()
    }

    #[test]
    fn a_hello_is_answered_with_what_both_do_and_only_as_the_worker_it_is() {
        let id = |prefix: &str| format!("{prefix}{}", "a".repeat(32));
        let (home, worker, session) = (id("home_"), id("wrk_"), id("wsn_"));
        let binding = Binding {
            workspace_id: &home,
            worker_id: &worker,
            session_id: &session,
        };
        let said = greet(&sent(hello(&worker)), binding).unwrap();
        assert_eq!((said.version, said.home_id.as_str()), (2, home.as_str()));
        assert!(said.supports_diagnostics && said.supports_diagnostic_lease_renewal);
        // A project's command only of a worker that streams what it says.
        assert!(!said.supports_diagnostic_logs && !said.supports_project_commands);
        let other = hello(&id("wrk_").replace('a', "b"));
        assert_eq!(greet(&sent(other), binding), Err(HelloRefused::WrongWorker));
        let invalid = |bytes: &[u8]| greet(bytes, binding).unwrap_err();
        assert_eq!(invalid(b"no frame"), HelloRefused::Invalid("InvalidFrame"));
        assert_eq!(invalid(b""), HelloRefused::Invalid("InvalidFrame"));
        assert_eq!(
            invalid(&[0; MOST_FRAME + 1]),
            HelloRefused::Invalid("OversizedFrame")
        );
    }
}
