//! What follows from a look at a pull request, once it is kept (the end of `pollThrough`, packages/runtime/src/workflow/changes/
//! listening.ts): a merge's course, whether it conflicts, then what its lead is told. A conflict is looked for before the lead is
//! told of checks that failed, so it is asked for both at once. Where that takes a fetch, the rest is told first, and the look is
//! gone on with once that is made, the task let go meanwhile ([`Rest`]).

use althar_connectors::model::{ChangeRequest, ChangeState};
use althar_kit::background::contained;
use althar_record::fields;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use super::checks::{ChecksRead, Part};
use super::conflicts::{How, Stands};
use super::heard::heard_at;
use super::lead::{Telling, ToLead};
use super::look::{Look, Looked};
use super::pushed::sent_to;
use super::pushing::is_commit;
use super::records::Snapshot;
use super::said::ForLead;
use super::turns::Listening;
use crate::conflicts::rounds::is_under_way;
use crate::conflicts::words::FailedChecks;
use crate::drafts::Came;
use crate::failed::Failed;

/// A look at a pull request done with, but for what it leaves to once what it goes into is fetched.
pub(super) struct Done {
    /// Something happened on it.
    pub happened: bool,
    pub rest: Option<Rest>,
}

impl Done {
    pub fn quiet() -> Self {
        Self {
            happened: false,
            rest: None,
        }
    }
}

/// What its lead may be told of a pull request's checks.
struct OfChecks {
    /// Those that failed, just heard, that are its to see through alone.
    failed: Option<FailedChecks>,
    alone: bool,
    rerunning: bool,
    /// They are its round's, on what Althar pushed for one.
    rounds: bool,
}

/// What a look leaves to be done once what the pull request goes into is fetched.
pub(super) struct Rest {
    now: ChangeRequest,
    held: bool,
    checks: OfChecks,
    /// That they failed, as its lead is told where no round is asked for them.
    parts: Vec<Part>,
}

/// Whether a pull request's change waits for another of its task's to merge.
fn waits_for_another(connection: &Connection, task_id: &str, url: &str) -> Result<bool, ReadError> {
    let waits: Option<i64> = first(
        connection,
        "SELECT 1 FROM repository_changes c JOIN folders w ON w.id = c.folder_id JOIN folders o ON o.id = w.waits_for
            WHERE c.pull_request_url = ?1 AND w.task_id = ?2 LIMIT 1",
        [url, task_id],
        |row| row.get(0),
    )?;
    Ok(waits.is_some())
}

impl Look<'_> {
    /// What follows from it, now that it is kept; what is left of that, where it waits for a fetch.
    pub(super) async fn follow_up(
        &self,
        looked: &Looked<'_>,
        checks: ChecksRead,
        (lead, how): (ForLead, How),
    ) -> Result<Option<Rest>, Failed> {
        let Looked { now, after, .. } = looked;
        if looked.landed {
            (self.of).issues_follow(&self.link.task_id, Came::Merged, after);
            self.of.base_moved(&self.link.project_id);
        }
        if after.state() == ChangeState::Merged {
            // Listened to still, one that had merged already is one whose look never ended.
            self.of
                .merge_follows(self.link, after, looked.landed)
                .await?;
        }
        // Checks on what Althar pushed to resolve a conflict are the round's; what fails there isn't told the lead twice.
        let checking = self.checked(now, after.url(), checks.each.as_deref());
        let rounds = match contained(Box::pin(checking)).await {
            Some(Ok(rounds)) => rounds,
            Some(Err(error)) => {
                tracing::warn!(%error, "Could not hear the checks on a resolved conflict");
                false
            }
            None => false,
        };
        let checks = OfChecks {
            failed: checks.failed,
            alone: checks.alone,
            rerunning: checks.rerunning,
            rounds,
        };
        let is_open = now.state == ChangeState::Open;
        if !is_open {
            let of = (self.link.task_id.as_str(), self.link.id.as_str());
            self.of.forget_unsent(of).await?;
        }
        let ForLead {
            parts,
            notes,
            addressed,
            ..
        } = lead;
        let notes: Vec<Part> = notes.into_iter().map(Part::said).collect();
        let note = Telling {
            wake: false,
            note: true,
        };
        if is_open && how.apart && self.fetch_due(looked, how).await {
            // What doesn't wait on whether it conflicts goes to its lead now; the checks that failed, once that is known.
            self.tell_lead(&notes, note).await?;
            let (parts, said): (Vec<_>, Vec<_>) =
                parts.into_iter().partition(|part| part.of_checks);
            let telling = Telling {
                wake: addressed,
                note: false,
            };
            self.tell_lead(&said, telling).await?;
            self.together(looked).await;
            return Ok(Some(Rest {
                now: (*now).clone(),
                held: looked.held,
                checks,
                parts,
            }));
        }
        let failed = checks.failed.clone().filter(|_| !checks.rounds);
        let began = is_open && self.conflicting(looked, failed, how).await;
        self.tell_lead(&notes, note).await?;
        self.tells(looked, &checks, parts, (addressed, began))
            .await?;
        self.together(looked).await;
        Ok(None)
    }

    /// What can't be brought together now is tried again by the next look.
    async fn together(&self, looked: &Looked<'_>) {
        if looked.now.state != ChangeState::Open || looked.held {
            return;
        }
        let bringing = Box::pin(self.bring_together(looked));
        if let Some(Err(error)) = contained(bringing).await {
            tracing::warn!(%error, "Could not have the lead bring in what was pushed to its pull request");
        }
    }

    /// Someone else pushed to the pull request, such as with the host's "Update branch": its head is neither what Althar last
    /// pushed nor on the task's branch, so the two have parted and a plain push would be refused. Its lead is told once a head to
    /// merge it in, started again if it must be, rather than leaving it to the person. Not while a conflict round is under way:
    /// the round brings the branches together itself.
    async fn bring_together(&self, looked: &Looked<'_>) -> Result<(), Failed> {
        let of = self.of;
        // Only a commit, as the card tells one moved: a head that is none can't be fetched to merge.
        let head = looked.now.head_sha.as_deref();
        let Some(head) = head.filter(|head| is_commit(head) && of.lead.hears()) else {
            return Ok(());
        };
        let (link, url) = (self.link.clone(), looked.after.url().to_owned());
        let (id, at) = (format!("parted:{head}"), head.to_owned());
        let its = id.clone();
        let read = self.read(move |connection| {
            let sent = sent_to(connection, &link.project_id, &url)?;
            // Bitbucket Cloud says a head cut short.
            Ok(sent.is_some_and(|sent| sent.starts_with(&at))
                || heard_at(connection, &link.id, "parted", &its)?.is_some()
                || is_under_way(connection, &link.task_id, None)?)
        });
        if read.await? {
            return Ok(());
        }
        let (task, url) = (&self.link.task_id, looked.after.url());
        let Some(folder) = of.worktree_of(task, url).await? else {
            return Ok(());
        };
        if of.git.on_head(&folder.path, head).await {
            return Ok(());
        }
        // Fetched first, so the lead has the commits to merge.
        let note = of.merge_note(task, Some(url)).await?;
        let telling = Telling {
            wake: true,
            note: false,
        };
        // Told before it is kept that it was: a look a stop cuts short between them says it once all the same.
        let link = self.link;
        ToLead { of, link }.tell_once(&id, note, telling).await?;
        self.hear("parted", id, fields! { "sha" => head }, None)
            .await?;
        Ok(())
    }

    /// Tells the lead what is its to act on, but the checks that failed where they are another's, or the person's since.
    async fn tells(
        &self,
        looked: &Looked<'_>,
        checks: &OfChecks,
        mut parts: Vec<Part>,
        (addressed, began): (bool, bool),
    ) -> Result<(), Failed> {
        let Looked { now, after, .. } = looked;
        let task = &self.link.task_id;
        // While a round is under way on this pull request, the checks that count are those on the merge it pushes: the round sees
        // them through. Another pull request's round leaves this one's checks to the lead.
        let rounds = checks.rounds || began || self.resolving(Some(after.url())).await?;
        // Held for Ship, the checks that failed are the pushed head's, which Ship replaces: they start no fix, and show beside
        // Ship. Waiting for another change of the task's to merge, its failures are that one's to fix: they start no fix either.
        let folder = self.of.worktree_of(task, after.url()).await?;
        let held_back = folder.is_some_and(|folder| folder.held_at.is_some());
        let (of, url) = (task.clone(), after.url().to_owned());
        let waits = self
            .read(move |connection| waits_for_another(connection, &of, &url))
            .await?;
        let for_ship = held_back || waits;
        // Read again as it is told: its person may have stopped its lead since this heard them, which waits for no look.
        let has_checks = parts.iter().any(|part| part.of_checks);
        let told = checks.failed.is_some();
        let theirs = rounds || for_ship || (has_checks && self.left_to(told).await?);
        if theirs {
            parts.retain(|part| !part.of_checks);
        }
        // Merged or closed, what is said on it after starts no turn: its lead reads it with its next one.
        let open = after.is_open();
        let telling = Telling {
            wake: addressed || (open && checks.alone && !theirs && has_checks),
            note: !open,
        };
        self.tell_lead(&parts, telling).await?;
        // Failing checks its lead was to see through but was never told, as when an earlier look heard them and ended before it
        // told the lead: told now, or handed to the person, never neither.
        let its_to_tell = !told && !checks.rerunning && !rounds && !for_ship;
        if now.state == ChangeState::Open && !looked.held && its_to_tell {
            self.tell_untold(looked).await?;
        }
        Ok(())
    }

    /// Whether checks just heard failing are no longer its lead's to be told, as it is about to be: the person stopped it since;
    /// or, where they were its to see through (`its`), it has been told them, or they are a head's before the one now.
    async fn left_to(&self, its: bool) -> Result<bool, Failed> {
        let fixing = self.fixing().await?;
        Ok(fixing.is_some_and(|fixing| fixing.stopped || (its && !fixing.unreached)))
    }

    /// Whether looking for a conflict on it fetches what it goes into first; what can't be told is left to the look.
    async fn fetch_due(&self, looked: &Looked<'_>, how: How) -> bool {
        let through = (self.host, self.repository);
        let due = self.of.fetch_due(self.link, stands(looked), through, how);
        let due = Box::pin(due).await;
        due.is_ok_and(|due| due.is_some())
    }

    /// Whether it conflicts, looked for before its lead is told the rest, and asked of it with the checks that `failed`; one that
    /// can't be keeps none of that from it. Whether a round of its lead's began.
    async fn conflicting(
        &self,
        looked: &Looked<'_>,
        failed: Option<FailedChecks>,
        how: How,
    ) -> bool {
        let through = (self.host, self.repository);
        let looking = self
            .of
            .look_for_conflict(self.link, stands(looked), through, (how, failed));
        match contained(Box::pin(looking)).await {
            Some(Ok(began)) => began,
            Some(Err(error)) => {
                tracing::warn!(%error, "Could not look for a conflict to resolve");
                false
            }
            None => false,
        }
    }

    /// The rest of a look, what the pull request goes into fetched.
    async fn finish(&self, after: &Snapshot, how: How, rest: Rest) -> Result<(), Failed> {
        let Rest {
            now,
            held,
            checks,
            parts,
        } = rest;
        let looked = Looked {
            now: &now,
            after,
            held,
            landed: false,
        };
        let mut failed = checks.failed.clone().filter(|_| !checks.rounds);
        if failed.is_some() && self.left_to(true).await? {
            failed = None;
        }
        let began = self.conflicting(&looked, failed, how).await;
        self.tells(&looked, &checks, parts, (false, began)).await
    }
}

/// How it stands, as its host has it now.
fn stands<'a>(looked: &Looked<'a>) -> Stands<'a> {
    Stands {
        url: looked.after.url(),
        target: &looked.now.target,
        conflicts: looked.now.conflicts,
        head: looked.now.head_sha.as_deref(),
    }
}

impl Listening {
    /// The rest of a look at a pull request, for whoever has its task to itself again: nothing where it merged, closed or is no
    /// longer listened to meanwhile, as there is nothing more to tell of it.
    pub(super) async fn finish_look(
        &self,
        (link_id, task_id): (&str, &str),
        how: How,
        rest: Rest,
    ) -> Result<(), Failed> {
        let links = self.listened_of(task_id).await?;
        let Some(link) = links.iter().find(|link| link.id == link_id) else {
            return Ok(());
        };
        let seen = link.seen()?;
        let Some(connection) = link.connection_id.as_ref().filter(|_| seen.is_open()) else {
            return Ok(());
        };
        let looking = Box::pin(async {
            let (_, adapters) = self.connections.adapters(connection).await?;
            let Some(host) = adapters.host else {
                return Ok(());
            };
            let repository = host.repository(&seen.repository()).await?;
            let look = Look {
                of: self,
                link,
                host: host.as_ref(),
                repository: &repository,
                name: &seen.name(),
            };
            look.finish(&seen, how, rest).await
        });
        let looked = self.connections.while_there(connection, looking).await?;
        looked.unwrap_or(Ok(()))
    }
}
