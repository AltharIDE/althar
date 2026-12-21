//! A part of a screen as the window's workspace lets this window have it (the renderer's `WorkspaceHolds`). A workspace
//! says which calls a window on another computer may make (`GetConnectionInfo`'s `calls`), and the window shows no more
//! than that: where it won't show a part, a calm line on what is there; where it shows it but won't take a change from
//! here, the part as it stands, held. Where it is because the workspace is of an older release (`workspace_too_old_for`),
//! its update in the line's place. In this computer's own window every call is the window's, and the part is itself.

use althar_contract::ConnectionInfo;
use althar_contract::client::workspace_too_old_for;

/// How a part shows on the window's workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holding {
    /// Itself: every call it makes, the workspace takes from this window.
    Itself,
    /// Not shown, the workspace keeping what it reads: a calm line on what is there and still works there.
    Unshown,
    /// Not shown, the workspace being of a release without what it reads: its update instead.
    Behind,
    /// Shown as it stands, unchangeable: under its update where the workspace is older (`behind`), else one quiet line.
    Held { behind: bool },
}

/// Whether this window may make `tag` (the renderer's `canCall`): any on this computer's own runtime (`info` none); on
/// another computer's workspace, one it has and lists for this connection. One from before it listed allows none.
pub fn can_call(info: Option<&ConnectionInfo>, tag: &str) -> bool {
    info.is_none_or(|info| {
        let has = info
            .has
            .as_ref()
            .is_none_or(|has| has.iter().any(|call| call == tag));
        has && info
            .calls
            .as_ref()
            .is_some_and(|calls| calls.iter().any(|call| call == tag))
    })
}

/// Whether the workspace lacks `tag` for being older (the renderer's `workspaceLacksCall`).
pub fn lacks_call(info: Option<&ConnectionInfo>, tag: &str) -> bool {
    info.is_some_and(|info| workspace_too_old_for(info, tag))
}

/// How a part reading with `reads` and changing with `changes` shows on the workspace `info` describes.
pub fn holding(info: Option<&ConnectionInfo>, reads: &[&str], changes: &[&str]) -> Holding {
    if info.is_none() {
        return Holding::Itself;
    }
    let older = |tags: &[&str]| tags.iter().any(|tag| lacks_call(info, tag));
    if reads.iter().any(|tag| !can_call(info, tag)) {
        return match older(reads) {
            true => Holding::Behind,
            false => Holding::Unshown,
        };
    }
    if changes.iter().all(|tag| can_call(info, tag)) {
        return Holding::Itself;
    }
    Holding::Held {
        behind: older(changes),
    }
}
