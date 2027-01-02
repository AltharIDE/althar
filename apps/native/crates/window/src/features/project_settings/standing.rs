//! Where Althar stands with what a project's work goes to (the renderer's `features/projectSettings/standing.ts`): on a
//! product's server, connected there as someone, never connected, or signed out; and whether any of it waits on the
//! person, which the project's Settings say with a dot, on Settings in its header and beside Code and issues.

use althar_contract::{ConnectionList, ConnectionSummaryState, ProjectRepository};

use crate::features::project::front::{Tracker, host_name_of};
use crate::shared::repositories::projects_here::connections_of;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Connected {
        login: String,
    },
    NotConnected,
    /// By the connection to sign in to again.
    SignedOut {
        login: String,
        connection_id: String,
    },
}

/// Althar's standing with a tracker. Where its issues name the connections they are read and moved through, by those
/// alone, as its issues go on through them whoever else is signed in there: one signed out is, and one removed leaves
/// them not connected, until the same account or workspace is connected again, which they then go through. Where they
/// name none, by its server, as an issue is read next: a connection to another server of the same product doesn't count.
pub fn standing_of(list: Option<&ConnectionList>, tracker: &Tracker) -> Standing {
    let connected = |login: &str| Standing::Connected {
        login: login.to_owned(),
    };
    if !tracker.connections.is_empty() {
        let used: Vec<_> = tracker
            .connections
            .iter()
            .map(|id| connections_of(list).find(|one| one.id == *id))
            .collect();
        let known = || used.iter().copied().flatten();
        // A signed-out one first, as signing in again is the person's to do; then one removed.
        if let Some(out) = known().find(|one| one.state == ConnectionSummaryState::ReauthRequired) {
            return Standing::SignedOut {
                login: out.account.login.clone(),
                connection_id: out.id.clone(),
            };
        }
        let ready = known().find(|one| one.state == ConnectionSummaryState::Ready);
        return match ready {
            Some(ready) if used.iter().all(Option::is_some) => connected(&ready.account.login),
            _ => Standing::NotConnected,
        };
    }
    let there: Vec<_> = connections_of(list)
        .filter(|one| {
            one.product == tracker.product
                && (tracker.at.is_none() || host_name_of(Some(&one.web_url)) == tracker.at)
        })
        .collect();
    let is = |state| there.iter().find(|one| one.state == state);
    if let Some(ready) = is(ConnectionSummaryState::Ready) {
        return connected(&ready.account.login);
    }
    match is(ConnectionSummaryState::ReauthRequired) {
        Some(out) => Standing::SignedOut {
            login: out.account.login.clone(),
            connection_id: out.id.clone(),
        },
        None => Standing::NotConnected,
    }
}

/// Whether something the project's work goes to waits on the person: a code host whose sign-in stopped working, or a
/// tracker its tasks' issues are on that Althar can't reach. A code host never connected doesn't: its branches push with
/// the person's own git, as they chose.
pub fn connections_need_you(
    repositories: Option<&[ProjectRepository]>,
    trackers: &[Tracker],
    list: Option<&ConnectionList>,
) -> bool {
    repositories
        .unwrap_or_default()
        .iter()
        .filter_map(|one| one.host.as_ref()?.account.as_ref())
        .any(|account| account.state != ConnectionSummaryState::Ready)
        || trackers
            .iter()
            .any(|one| !matches!(standing_of(list, one), Standing::Connected { .. }))
}
