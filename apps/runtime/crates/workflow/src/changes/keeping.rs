//! What Althar saw of a task's change, kept, and the person taking one off what is listened to (packages/runtime/src/
//! workflow/changes/changePublishing.ts, `keepSeen` to `stopListening`).

use althar_connectors::model::ChangeState;
use althar_domain::AggregateType;
use althar_git::Git;
use althar_record::states::links::{Seen, keep_snapshot};
use althar_record::{Cause, Fact, Set, Writing, fields, set, sql};
use althar_rt_store::cards::touch_card;
use althar_rt_store::follow_ups::{ChangeClosed, End, FollowUps, Owed};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use std::path::Path;

use super::records::{Link, Snapshot, links_of};
use crate::conflicts::rounds::{self, Round};

/// What else a kept change's link takes with it: nothing.
pub fn nothing_else() -> Set {
    set!("external_links";)
}

/// A pull request as its host has it now, kept, and its task's card told. `by` is whose write it is.
pub fn keep_seen(
    writing: &Writing<'_>,
    system_id: &str,
    link: &Link,
    snapshot: &Snapshot,
    by: &'static str,
    set: Set,
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    let set = set.with("updated_at", at.clone());
    let seen = Seen {
        snapshot: snapshot.json().clone(),
        set,
        by,
    };
    let revision = keep_snapshot(writing, &link.id, seen)?;
    let json = snapshot.json();
    let outcome = json
        .get("checks")
        .and_then(|checks| checks.text_of("outcome"));
    writing.record(&Fact {
        project_id: Some(&link.project_id),
        aggregate_type: AggregateType::ExternalLink,
        aggregate_id: &link.id,
        revision,
        kind: "external_link.seen",
        payload: fields! {
            "state" => json.text_of("state"),
            "draft" => snapshot.draft(),
            "checks" => outcome,
        },
        actor_id: system_id,
        command_id: None,
    })?;
    let state = match snapshot.state() {
        ChangeState::Open if snapshot.draft() => "draft",
        ChangeState::Open => "ready",
        ChangeState::Merged => "merged",
        ChangeState::Closed => "closed",
    };
    writing.run(
        sql!(
            "UPDATE repository_changes SET pull_request_state = ?1, updated_at = ?2, revision = revision + 1
            WHERE pull_request_url = ?3 AND project_id = ?4"
        ),
        (state, at, snapshot.url(), &link.project_id),
    )?;
    touch_card(writing, &link.task_id)
}

/// A pull request's page moved, as its repository was renamed: what Althar has by its address goes with it, in the task it is
/// of, so what is looked up by it is found still.
pub fn moved(
    writing: &Writing<'_>,
    link: &Link,
    before: &Snapshot,
    after: &Snapshot,
) -> Result<Set, ActError> {
    let (was, is) = (before.url(), after.url());
    if was == is {
        return Ok(nothing_else());
    }
    writing.run(
        sql!(
            "UPDATE repository_changes SET pull_request_url = ?1, revision = revision + 1
            WHERE pull_request_url = ?2 AND (folder_id IN (SELECT id FROM folders WHERE task_id = ?3)
              OR change_set_id IN (SELECT id FROM change_sets WHERE task_id = ?3))"
        ),
        (is, was, &link.task_id),
    )?;
    writing.run(
        sql!(
            "UPDATE conflict_resolutions SET pull_request_url = ?1, revision = revision + 1
            WHERE pull_request_url = ?2 AND task_id = ?3"
        ),
        (is, was, &link.task_id),
    )?;
    Ok(set!("external_links"; "url" => is.to_owned()))
}

/// As [`keep_seen`], for a pull request listening heard close on its host: what follows is owed in the same transaction, so a
/// restart, or a look its host couldn't answer, doesn't lose it.
pub fn keep_closed(
    writing: &Writing<'_>,
    follow_ups: &FollowUps,
    system_id: &str,
    link: &Link,
    snapshot: &Snapshot,
    by: &'static str,
    set: Set,
) -> Result<Option<Owed>, ActError> {
    keep_seen(writing, system_id, link, snapshot, by, set)?;
    let thread: Option<String> = writing.read(|connection| {
        let of_task = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
        first(connection, of_task, [&link.task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    let Some(thread_id) = thread else {
        return Ok(None);
    };
    let closed = End::ChangeClosed(ChangeClosed {
        thread_id,
        task_id: link.task_id.clone(),
        link_id: link.id.clone(),
    });
    Ok(Some(follow_ups.owe(writing, &link.project_id, closed)?))
}

/// The repositories a round is on, each with its folder here, where it has one.
type Branches = Vec<(String, Option<String>)>;

/// The person has a task's change at `url` listened to no more: nothing said on it is heard, and a round of its lead resolving
/// its conflict ends, as nobody would hear how it went.
pub async fn stop_listening(
    (reads, git): (&Reads, &Git),
    ledger: &althar_record::Ledger,
    instance: &Instance,
    cause: Cause,
    (task_id, url): (&str, &str),
) -> Result<(), ActError> {
    // Where the branches of a conflict stand, read before the write, which waits for nothing.
    let (task, at) = (task_id.to_owned(), url.to_owned());
    let device = instance.device_id.clone();
    let there = move |connection: &althar_record::rusqlite::Connection| {
        let mut found: Vec<(Round, Branches)> = Vec::new();
        for round in rounds::under_way(connection, &task, Some(&at))? {
            let mut branches = Vec::new();
            for slug in round.repositories()? {
                let path = rounds::worktree_of(connection, &device, &task, &slug)?;
                branches.push((slug, path));
            }
            found.push((round, branches));
        }
        Ok::<_, ReadError>(found)
    };
    let mut ended = Vec::new();
    for (round, branches) in reads.run(Lane::Interactive, there).await? {
        let mut heads = Vec::new();
        for (slug, path) in branches {
            let head = match path {
                Some(path) => git
                    .commit_of(Path::new(&path), "HEAD")
                    .await
                    .unwrap_or_default(),
                None => String::new(),
            };
            heads.push((slug, head));
        }
        ended.push((round.id, heads));
    }
    let (task_id, url) = (task_id.to_owned(), url.to_owned());
    let (person_id, system_id) = (instance.person_id.clone(), instance.system_id.clone());
    let stopping = move |writing: &Writing<'_>| {
        let links =
            writing.read(|connection| Ok::<_, ActError>(links_of(connection, &task_id)?))?;
        for link in links.iter().filter(|link| link.listening) {
            if link.seen()?.url() != url {
                continue;
            }
            let set =
                set!("external_links"; "listening" => 0, "updated_at" => writing.timestamp()?);
            let revision = writing.change(&link.id, &set)?;
            writing.record(&Fact {
                project_id: Some(&link.project_id),
                aggregate_type: AggregateType::ExternalLink,
                aggregate_id: &link.id,
                revision,
                kind: "external_link.stopped_listening",
                payload: fields! {},
                actor_id: &person_id,
                command_id: None,
            })?;
            touch_card(writing, &task_id)?;
        }
        let under_way = writing.read(|connection| {
            Ok::<_, ActError>(rounds::under_way(connection, &task_id, Some(&url))?)
        })?;
        for round in under_way {
            let heads = ended.iter().find(|(id, _)| *id == round.id);
            let heads = heads.map(|(_, heads)| heads.clone()).unwrap_or_default();
            rounds::unfollowed(writing, &system_id, &round, heads)?;
        }
        Ok::<_, ActError>(())
    };
    ledger.write(Some(cause), stopping).await
}
