//! What happened on the project's repositories, for a pull request's or a branch's event.

use std::collections::HashSet;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::unread::unread_words;
use althar_rt_place::connections::{HostOf, Resolved};
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError};

use super::branch::on_branch;
use super::filters::PatternTooSlow;
use super::own::Own;
use super::pull_requests::{Place, on_pull_requests};
use super::{Around, Event, Found, LookAt, Sighted, Unsighted};

const NONE_REACHED: &str = "None of the project’s repositories is on a connected code host.";

/// Why a repository couldn't be read.
pub(super) enum Unread {
    Host(ConnectorFailed),
    Slow(PatternTooSlow),
    Store(ReadError),
}

impl From<ConnectorFailed> for Unread {
    fn from(failed: ConnectorFailed) -> Self {
        Self::Host(failed)
    }
}

impl From<ReadError> for Unread {
    fn from(failed: ReadError) -> Self {
        Self::Store(failed)
    }
}

impl Unread {
    /// Whether it passes by itself: the network's failure, or the host's limit.
    fn is_passing(&self) -> bool {
        let passes = |failed: &ConnectorFailed| {
            matches!(failed.reason, Reason::Unreachable | Reason::RateLimited)
        };
        matches!(self, Self::Host(failed) if passes(failed))
    }

    fn words(&self, repository: &str, noun: &str) -> String {
        match self {
            Self::Host(failed) => unread_words(failed, noun),
            Self::Slow(slow) => slow.words(),
            Self::Store(error) => {
                tracing::warn!(error = %error, "What an automation listens to couldn't be read");
                format!("{repository} couldn't be read.")
            }
        }
    }
}

/// What the store says a look goes by.
struct Kept {
    /// Each repository's name and its remotes.
    bindings: Vec<(String, String)>,
    /// The pull requests the project's tasks follow, by their links in small letters.
    ours: HashSet<String>,
    own: Own,
}

fn kept(connection: &Connection, project_id: &str, automation_id: &str) -> Result<Kept, ReadError> {
    let bindings = "SELECT display_name, remote_fingerprints FROM repository_bindings
        WHERE project_id = ?1 AND detached_at IS NULL ORDER BY created_at, rowid";
    let ours = "SELECT lower(url) FROM external_links WHERE project_id = ?1 AND kind = 'change'";
    let ours: Vec<String> = rows(connection, ours, [project_id], |row| row.get(0))?;
    Ok(Kept {
        bindings: rows(connection, bindings, [project_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?,
        ours: ours.into_iter().collect(),
        own: Own::of(connection, automation_id)?,
    })
}

/// What a look goes by, on one repository.
async fn read(
    around: Around<'_>,
    on: &Resolved,
    kept: &Kept,
    (event, at): (&Event, &LookAt),
) -> Result<Found, Unread> {
    let (info, _) = around.connections.adapters(&on.connection_id).await?;
    let repository = on.host.repository(&on.path).await?;
    let place = Place {
        on,
        repository: &repository,
        me: &info.login.to_lowercase(),
    };
    if event.every.is_of_branch() {
        return on_branch(&place, &kept.own, event, at).await;
    }
    on_pull_requests(&place, (&kept.ours, &kept.own), event, at).await
}

pub(super) async fn on_hosts(
    around: Around<'_>,
    event: &Event,
    at: &LookAt,
) -> Result<Result<Sighted, Unsighted>, ReadError> {
    let (project, automation) = (at.project_id.clone(), at.automation_id.clone());
    let reading = move |connection: &Connection| kept(connection, &project, &automation);
    let kept = around.reads.run(Lane::Background, reading).await?;
    let mut sighted = Sighted {
        is_whole: true,
        is_passing: true,
        ..Sighted::default()
    };
    let mut has_reached = false;
    for (name, remotes) in &kept.bindings {
        let remotes: Vec<String> = serde_json::from_str(remotes).unwrap_or_default();
        let place = around.connections.host_of(&remotes, HostOf::default());
        let Some(on) = place.await? else {
            continue;
        };
        has_reached = true;
        match read(around, &on, &kept, (event, at)).await {
            Ok(found) => {
                sighted.sightings.extend(found.sightings);
                sighted.read.extend(found.read);
                sighted.is_whole &= found.is_whole;
            }
            Err(unread) => {
                sighted.is_passing &= unread.is_passing();
                sighted.is_whole = false;
                let words = unread.words(name, on.host.words().noun);
                sighted.failed.push(words);
            }
        }
    }
    Ok(if !has_reached {
        Err(Unsighted {
            why: NONE_REACHED.to_owned(),
            is_passing: false,
        })
    } else if sighted.sightings.is_empty() && !sighted.failed.is_empty() {
        Err(Unsighted {
            why: sighted.failed.join(" "),
            is_passing: sighted.is_passing,
        })
    } else {
        Ok(sighted)
    })
}
