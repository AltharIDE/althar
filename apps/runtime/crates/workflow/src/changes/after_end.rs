//! What a lead's turn ending, or its session going, is looked at for (`lookAfter`, packages/runtime/src/workflow/changes/
//! changes.ts), each once the lead is done, as it may say or commit something just after its turn: the checks it was to fix,
//! what it committed, which goes up or is held for Ship, what it did with git, and the conflict it was asked to resolve.
//!
//! After a restart a lead gone isn't asked about its checks, and what it was resolving is taken up as the runtime starts; what it committed still goes up, and its branches are still
//! followed, each from what git and the store say then, so done twice it does nothing more.

use std::collections::HashSet;
use std::fmt::Display;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::checks_words::{
    checks_gone_for_lead, checks_unsettled_for_lead, unsettled_line,
};
use althar_rt_read::standing::checks_on;
use althar_rt_store::cards::touch_card;
use althar_rt_store::follow_ups::{End, Given};
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};

use super::Inner;
use super::checks::Part;
use super::heard::{Heard, hear, line, show};
use super::holding::turn_heads_of;
use super::kept::asked_of;
use super::lead::{Idle, Telling, ToLead, checks_sent, withdraw_checks};
use super::push_left::Goes;
use super::records::{Link, Snapshot, links_of};
use super::turns::Listening;
use crate::conflicts::rounds::is_under_way;
use crate::failed::Failed;

/// How long after a turn ends an agent is given to report what it left running.
const REPORT_FOR: Duration = Duration::from_secs(2);

/// How long a lead whose turn has ended but that is still at work is waited for.
const BUSY_UP_TO: Duration = Duration::from_secs(45 * 60);

type Threads = Arc<Mutex<HashSet<String>>>;

fn locked(threads: &Mutex<HashSet<String>>) -> std::sync::MutexGuard<'_, HashSet<String>> {
    threads.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What waits for leads to be done, by thread, so each is waited for once for each thing; and the lines said this launch of
/// what they did with git.
#[derive(Default)]
pub(super) struct Ends {
    checks: Threads,
    commits: Threads,
    branches: Threads,
    rounds: Threads,
    said: Mutex<HashSet<String>>,
}

impl Ends {
    pub fn has_said(&self, key: &str) -> bool {
        locked(&self.said).contains(key)
    }

    pub fn said(&self, key: String) {
        locked(&self.said).insert(key);
    }
}

/// A thread waited for, until this is let go of.
struct Waiting {
    among: Threads,
    thread_id: String,
}

impl Waiting {
    /// None where it is waited for already.
    fn on(among: &Threads, thread_id: &str) -> Option<Self> {
        locked(among).insert(thread_id.to_owned()).then(|| Self {
            among: among.clone(),
            thread_id: thread_id.to_owned(),
        })
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        locked(&self.among).remove(&self.thread_id);
    }
}

/// Checks that fail on a pull request its lead was told to see through, with nothing done with them that shows.
struct Unsettled {
    link: Link,
    seen: Snapshot,
    sha: String,
    /// What told it, as it was heard.
    told_id: String,
}

/// When a lead was last told the checks on a commit failed, and by what.
fn told_of(
    connection: &Connection,
    link_id: &str,
    sha: &str,
) -> Result<Option<(String, String)>, ReadError> {
    first(
        connection,
        "SELECT observed_at AS at, json_extract(payload, '$.id') AS id FROM observations
            WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = 'checks_told'
              AND json_extract(payload, '$.sha') = ?2
            ORDER BY observed_at DESC, rowid DESC LIMIT 1",
        [link_id, sha],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// Whether a turn of its lead's that had a message telling it the checks on this pull request failed, sent since `since`, has
/// ended.
fn had_turn_on(connection: &Connection, link_id: &str, since: &str) -> Result<bool, ReadError> {
    for sent in checks_sent(connection, link_id, since)? {
        let ended: Option<i64> = first(
            connection,
            "SELECT 1 FROM turn_delivery_inputs i JOIN turn_deliveries d ON d.id = i.delivery_id
                WHERE i.user_input_id = ?1 AND d.ended_at IS NOT NULL LIMIT 1",
            [sent.id],
            |row| row.get(0),
        )?;
        if ended.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The task a lead's thread is of, where that is open and its checks may be looked at: not while more waits for it on the
/// thread, which comes in its next turn (with its agent gone, there is none until it is started again), nor while it asks the
/// person something, nor while it resolves a conflict.
fn checks_looked_at(
    connection: &Connection,
    thread_id: &str,
    gone: bool,
) -> Result<Option<String>, ReadError> {
    let task: Option<String> = first(
        connection,
        "SELECT t.task_id FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ?1 AND t.kind = 'task'
            AND k.state = 'open'",
        [thread_id],
        |row| row.get(0),
    )?;
    let Some(task) = task else {
        return Ok(None);
    };
    let one = |sql: &str, of: &str| first::<i64>(connection, sql, [of], |row| row.get(0));
    let queued = "SELECT 1 FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' LIMIT 1";
    let asking = "SELECT 1 FROM attention_requests WHERE task_id = ?1 AND kind = 'question' AND state = 'open' LIMIT 1";
    let busy = !gone && one(queued, thread_id)?.is_some()
        || one(asking, &task)?.is_some()
        || is_under_way(connection, &task, None)?;
    Ok((!busy).then_some(task))
}

/// What a lead's thread may have left to go up: its task, whether that is listened to, and whether a turn the person's words
/// began after the plan may have committed.
struct Left {
    task_id: String,
    project_id: String,
    listened: bool,
    talked: bool,
}

fn left_on(connection: &Connection, thread_id: &str) -> Result<Option<Left>, ReadError> {
    let left = first(
        connection,
        "SELECT t.task_id, k.project_id, k.state = 'open' AND EXISTS (SELECT 1 FROM external_links l
                WHERE l.task_id = k.id AND l.kind = 'change' AND l.listening = 1) AS listened
            FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ?1 AND t.kind = 'task'
              AND k.state IN ('open', 'done')",
        [thread_id],
        |row| {
            Ok(Left {
                task_id: row.get(0)?,
                project_id: row.get(1)?,
                listened: row.get(2)?,
                talked: false,
            })
        },
    )?;
    let Some(mut left) = left else {
        return Ok(None);
    };
    left.talked = turn_heads_of(connection, &left.task_id, thread_id, false)?.is_some();
    Ok(Some(left))
}

/// One look that couldn't be made keeps none of the others from it.
fn warned<E: Display>(done: Result<(), E>, could_not: &'static str) {
    if let Err(error) = done {
        tracing::warn!(%error, "{could_not}");
    }
}

impl Inner {
    pub(super) async fn look_after(self: &Arc<Self>, end: &End, given: &Given) {
        if !given.after_restart {
            let looked = self.look_at_round(end, given).await;
            warned(
                looked,
                "Could not look at the conflict the lead was resolving",
            );
            let looked = self.look_at_checks_after(end, given).await;
            warned(looked, "Could not look at the checks the lead was to fix");
        }
        let looked = self.look_at_commits(end.thread_id(), given).await;
        warned(looked, "Could not look at what the lead committed");
        if let End::TurnEnded(turn) = end {
            let followed = self.follow_turn(&turn.thread_id, given).await;
            warned(followed, "Could not follow what the lead did with git");
        }
    }

    /// Waits, by work of its own that the end is owed until it is over, for the lead on a thread to be done, then does `next`:
    /// nothing where it is waited for already.
    fn once_done<F>(
        self: &Arc<Self>,
        (name, among): (&'static str, &Threads),
        thread_id: &str,
        given: &Given,
        next: impl FnOnce(Arc<Self>, Idle) -> F + Send + 'static,
    ) where
        F: Future<Output = Result<(), Failed>> + Send + 'static,
    {
        let Some(waiting) = Waiting::on(among, thread_id) else {
            return;
        };
        let (inner, thread_id) = (self.clone(), thread_id.to_owned());
        let listening = &self.listening;
        let work = async move {
            let listening = &inner.listening;
            listening.clock.sleep(REPORT_FOR).await;
            let done = listening.lead.until_idle(thread_id, BUSY_UP_TO).await;
            drop(waiting);
            next(inner.clone(), done).await
        };
        let handed = (listening.follow_ups).later(given, name, &listening.scope, work);
        warned(
            handed.map(|_| ()),
            "Could not wait for a lead to be done after its turn",
        );
    }

    /// When the lead's turn ends with the checks it was to see through still failing and nothing done with them, once it is
    /// done: not where the person interrupted it, or its account had no more to give. It is asked once to fix them, run them
    /// again or say why they are the person's; ending so again, they are the person's, and the card says so, never only that
    /// they fail. Its agent going on its own meanwhile is looked at at once, the same: it is started again to be asked, once.
    /// One the person stopped was theirs to stop, and one another agent took over from carries on in that one.
    async fn look_at_checks_after(
        self: &Arc<Self>,
        end: &End,
        given: &Given,
    ) -> Result<(), Failed> {
        let listening = &self.listening;
        // Where nothing reaches a lead, what it was told is left for a runtime that does.
        if !listening.lead.hears() {
            return Ok(());
        }
        match end {
            End::TurnEnded(turn) => {
                if turn.state == "interrupted"
                    || turn.error_class.as_deref() == Some("usage_limit")
                    || listening
                        .checks_left_on(&turn.thread_id, false)
                        .await?
                        .is_none()
                {
                    return Ok(());
                }
                let name = ("Changes.checksAfterTurn", &listening.ends.checks);
                let thread_id = turn.thread_id.clone();
                self.once_done(name, &turn.thread_id, given, |inner, done| async move {
                    match done {
                        Idle::Gone => Ok(()),
                        _ => inner.listening.look_at_checks(&thread_id, false).await,
                    }
                });
                Ok(())
            }
            // Started again already, it is that session's turn ending that counts.
            End::SessionEnded(session)
                if session.state == "lost" && !listening.lead.running(&session.thread_id) =>
            {
                listening.look_at_checks(&session.thread_id, true).await
            }
            _ => Ok(()),
        }
    }

    /// When a lead's turn on a conflict ends, or its session goes, whether it is resolved is looked at, the turn's once the lead is
    /// done: it may commit just after it, as from what it left running.
    async fn look_at_round(self: &Arc<Self>, end: &End, given: &Given) -> Result<(), Failed> {
        let listening = &self.listening;
        if !listening.lead.hears() {
            return Ok(());
        }
        let Some((round, how)) = listening.round_ended(end).await? else {
            return Ok(());
        };
        if let End::SessionEnded(_) = end {
            let settling = Box::pin(listening.settle_round(&round.id, how));
            return listening.locks.with_lock(&round.task_id, settling).await;
        }
        let name = ("Changes.roundAfterTurn", &listening.ends.rounds);
        let end = end.clone();
        self.once_done(name, &round.thread_id, given, |inner, done| async move {
            let listening = &inner.listening;
            // Gone meanwhile, its session's end says how.
            if done == Idle::Gone {
                return Ok(());
            }
            // More may have come for it since, or its question to the person.
            let Some((round, how)) = listening.round_ended(&end).await? else {
                return Ok(());
            };
            let settling = Box::pin(listening.settle_round(&round.id, how));
            listening.locks.with_lock(&round.task_id, settling).await
        });
        Ok(())
    }

    /// When a lead's turn ends, or its session goes, what it committed goes up once it is done: a lead may commit just after
    /// its turn, and one still at work, such as on tests it left running, is pushed for when that ends. What a turn the
    /// person's words began committed is held for Ship first.
    async fn look_at_commits(
        self: &Arc<Self>,
        thread_id: &str,
        given: &Given,
    ) -> Result<(), Failed> {
        let (listening, thread) = (&self.listening, thread_id.to_owned());
        let read = listening.read(move |connection| left_on(connection, &thread));
        let Some(left) = read.await? else {
            return Ok(());
        };
        let pushes = left.listened
            && (listening.policies.current(&left.project_id).await?)
                .rules
                .pushes_commits();
        if !pushes && !left.talked {
            return Ok(());
        }
        let name = ("Changes.commitsAfterTurn", &listening.ends.commits);
        let (task_id, thread) = (left.task_id, thread_id.to_owned());
        self.once_done(name, thread_id, given, move |inner, done| async move {
            let listening = &inner.listening;
            let going = Box::pin(listening.commits_go(&task_id, thread, pushes, done));
            listening.locks.with_lock(&task_id, going).await
        });
        Ok(())
    }

    /// Follows what its lead did with git, once it is done: where it left each folder, then a pull request it opened itself.
    async fn follow_turn(self: &Arc<Self>, thread_id: &str, given: &Given) -> Result<(), Failed> {
        let (listening, thread) = (&self.listening, thread_id.to_owned());
        let read = listening.read(move |connection| {
            first(
                connection,
                "SELECT t.task_id FROM threads t JOIN tasks k ON k.id = t.task_id
                    WHERE t.id = ?1 AND t.kind = 'task' AND k.state IN ('open', 'done')",
                [thread],
                |row| row.get::<_, String>(0),
            )
        });
        let Some(task_id) = read.await? else {
            return Ok(());
        };
        let name = ("Changes.branchesAfterTurn", &listening.ends.branches);
        let thread = thread_id.to_owned();
        self.once_done(name, thread_id, given, move |inner, _| async move {
            let listening = &inner.listening;
            let following = Box::pin(listening.follow_branches(&task_id));
            listening.locks.with_lock(&task_id, following).await?;
            if Box::pin(listening.adopt_open(&task_id)).await? {
                inner.wake.offer(Some(task_id.clone()));
            }
            // With its pull request, what a change's own first turn left past it waits too.
            let held = Box::pin(listening.hold_turns(&task_id, &thread, false));
            let _ = listening.locks.with_lock(&task_id, held).await?;
            Ok(())
        });
        Ok(())
    }
}

impl Listening {
    /// Read again once the lead is done: what it committed just after its turn counts, and a hold comes before any push.
    async fn commits_go(
        &self,
        task_id: &str,
        thread_id: String,
        pushes: bool,
        done: Idle,
    ) -> Result<(), Failed> {
        // What couldn't be held isn't pushed either: each push looks again.
        let _ = self.hold_turns(task_id, &thread_id, false).await?;
        if pushes {
            let late = done == Idle::Late;
            let why = if late { Goes::Late } else { Goes::Itself };
            self.push_left(task_id, why).await?;
        }
        Ok(())
    }

    /// The task of a lead's thread, where checks on it are left as they were with nothing done.
    async fn checks_left_on(&self, thread_id: &str, gone: bool) -> Result<Option<String>, Failed> {
        let thread = thread_id.to_owned();
        let read = self.read(move |connection| checks_looked_at(connection, &thread, gone));
        let Some(task_id) = read.await? else {
            return Ok(None);
        };
        let left = self.unsettled_checks(&task_id, gone).await?;
        Ok((!left.is_empty()).then_some(task_id))
    }

    async fn look_at_checks(&self, thread_id: &str, gone: bool) -> Result<(), Failed> {
        let Some(task_id) = self.checks_left_on(thread_id, gone).await? else {
            return Ok(());
        };
        let settling = Box::pin(async {
            for left in self.unsettled_checks(&task_id, gone).await? {
                self.settle_checks(&left, gone).await?;
            }
            Ok(())
        });
        self.locks.with_lock(&task_id, settling).await
    }

    /// The failing checks on a task's open pull requests its lead was told to see through (ADR-070) and did nothing with that
    /// shows: no fix pushed or asked to be, no rerun since, no line for the person. Not where the person spoke since, when they
    /// are at it together. Only once a turn of its lead's that had the message saying they failed has ended: one still waiting
    /// for its turn, or in a turn under way, it hasn't done anything with yet, however late this is asked. Its agent gone, it
    /// never will.
    async fn unsettled_checks(&self, task_id: &str, gone: bool) -> Result<Vec<Unsettled>, Failed> {
        let task = task_id.to_owned();
        let read = self.queries.read(Lane::Background, move |connection, reading| {
            let (_, each) = checks_on(connection, reading, &task)?;
            let mut left = Vec::new();
            for link in links_of(connection, &task)? {
                let fixing = each.iter().find(|one| one.link_id == link.id);
                let theirs = fixing.is_some_and(|fixing| {
                    fixing.open && fixing.failing && !fixing.running && !fixing.spoken
                });
                if !link.listening || !theirs {
                    continue;
                }
                let seen = link.seen()?;
                let Some(sha) = seen.head_sha().map(str::to_owned) else {
                    continue;
                };
                let Some((at, told_id)) = told_of(connection, &link.id, &sha)? else {
                    continue;
                };
                if !gone && !had_turn_on(connection, &link.id, &at)? {
                    continue;
                }
                let reran: Option<i64> = first(
                    connection,
                    "SELECT 1 FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1
                        AND kind = 'checks_rerun' AND json_extract(payload, '$.sha') = ?2 AND observed_at >= ?3 LIMIT 1",
                    [&link.id, &sha, &at],
                    |row| row.get(0),
                )?;
                if reran.is_none() && asked_of(connection, &task, seen.url())?.is_empty() {
                    left.push(Unsettled {
                        link,
                        seen,
                        sha,
                        told_id,
                    });
                }
            }
            Ok(left)
        });
        Ok(read.await?)
    }

    /// Asked once for each time it was told, its lead is asked to finish, started again where its agent went; asked, and
    /// ending so again, or not started again, they are the person's.
    async fn settle_checks(&self, left: &Unsettled, gone: bool) -> Result<(), Failed> {
        let Unsettled {
            link, seen, sha, ..
        } = left;
        let checks = seen.checks();
        let failing = checks.as_ref().map(|sum| sum.failing.as_slice());
        let failing = failing.unwrap_or_default();
        let system = &self.instance.system_id;
        let nudged = fields! { "sha" => sha.as_str() };
        let nudged = Heard::new("checks_nudged", format!("nudged:{}", left.told_id), nudged);
        let (its, by) = (link.clone(), system.clone());
        let hearing = move |writing: &Writing<'_>| hear(writing, &by, &its, &nudged, None);
        if self.ledger.write(None, hearing).await? {
            let name = seen.name();
            let text = match gone {
                true => checks_gone_for_lead(&name, failing),
                false => checks_unsettled_for_lead(&name, failing),
            };
            let part = Part {
                text,
                of_checks: false,
            };
            let how = Telling {
                wake: true,
                note: false,
            };
            match (ToLead { of: self, link }).tell(&[part], how).await {
                Ok(true) => return Ok(()),
                // Not started again: nobody would do anything with them.
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%error, "Could not start the lead again to see its checks through");
                }
            }
        }
        let why = unsettled_line(failing, gone);
        let (link, sha, by) = (link.clone(), sha.clone(), system.clone());
        let handing = move |writing: &Writing<'_>| {
            let at = writing.timestamp()?;
            let handed = fields! { "sha" => sha.as_str(), "why" => why.as_str() };
            let handed = Heard::new("checks_handed", format!("handed:{sha}:{at}"), handed);
            hear(writing, &by, &link, &handed, None)?;
            withdraw_checks(writing, &by, &link.id)?;
            show(writing, &link, &line(why))?;
            touch_card(writing, &link.task_id)
        };
        Ok(self.ledger.write(None, handing).await?)
    }
}
