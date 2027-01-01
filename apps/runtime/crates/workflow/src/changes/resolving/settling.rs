//! A round once its lead's turn on it is over, or its lead has gone (`settleRound`, `resumeRound`, `stoppedRounds`,
//! packages/runtime/src/workflow/conflicts/changeConflicts.ts).

use std::path::PathBuf;

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_store::ReadError;
use althar_rt_store::follow_ups::End;
use althar_rt_store::reads::first;

use super::super::conflicts::said_of;
use super::super::lead_stopped::Stopped;
use super::super::turns::Listening;
use super::Ask;
use crate::conflicts::keeping::{self, Ended, Notice};
use crate::conflicts::resolution::unresolved;
use crate::conflicts::rounds::{Round, asked_on, under_way, unfollowed, worktree_of};
use crate::conflicts::words::{ATTEMPTS, Again, Conflict, Left, change_of, note_for, where_line};
use crate::failed::Failed;

/// How a round that ended as Althar stopped failed.
pub(in crate::changes) const STOPPED_MIDWAY: &str =
    "Althar stopped while the lead was resolving it.";

/// How one failed whose lead's session was stopped.
const STOPPED_FIRST: &str = "The lead was stopped before it resolved it.";

/// How a round comes to be looked at.
#[derive(Clone, Debug, Default)]
pub(in crate::changes) struct Settling {
    /// Why it is over whatever the branch holds, where it isn't resolved.
    why: Option<String>,
    /// The person stopped its lead: it is theirs, resolved or not.
    stopped: bool,
    /// Its agent went on its own.
    lost: bool,
}

impl Settling {
    pub fn because(why: impl Into<String>) -> Self {
        Self {
            why: Some(why.into()),
            ..Self::default()
        }
    }

    fn stopped(why: impl Into<String>) -> Self {
        Self {
            stopped: true,
            ..Self::because(why)
        }
    }
}

/// What stands in the way of a round's conflicts being resolved, in each repository where something does.
struct Standing {
    failures: Vec<String>,
    /// Those where all that is left is to commit the merge.
    uncommitted: Vec<Conflict>,
    /// One's folder is gone, or git couldn't read it.
    unread: bool,
}

/// Whether the session at work on a round's thread was stopped since it was last asked.
fn ended_since(connection: &Connection, round: &Round) -> Result<bool, ReadError> {
    let sql = "SELECT 1 FROM provider_sessions WHERE thread_id = ?1 AND state = 'completed' AND ended_at >= ?2 LIMIT 1";
    let of = [&round.thread_id, &round.updated_at];
    Ok(first::<i64>(connection, sql, of, |row| row.get(0))?.is_some())
}

fn stop_since(
    connection: &Connection,
    task_id: &str,
    since: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT o.payload ->> '$.how' AS how FROM observations o JOIN external_links l ON l.id = o.subject_id
            WHERE o.subject_type = 'external_link' AND l.task_id = ?1 AND o.kind = 'taken' AND o.observed_at >= ?2
              AND how IN ('stopped', 'interrupted') ORDER BY o.observed_at DESC LIMIT 1",
        [task_id, since],
        |row| row.get(0),
    )
}

/// The round a lead whose turn or session ended was asked for, where that is looked at now: not while more waits for it on the
/// thread, which comes in its next turn, nor while it asks the person something, nor where another agent took over since.
fn looked_at(
    connection: &Connection,
    end: &End,
    running: bool,
) -> Result<Option<Round>, ReadError> {
    let Some(round) = asked_on(connection, end.thread_id())? else {
        return Ok(None);
    };
    let one = |sql: &str, of: [&str; 2]| {
        Ok::<_, ReadError>(first::<i64>(connection, sql, of, |row| row.get(0))?.is_some())
    };
    if let End::TurnEnded(turn) = end {
        let queued = "SELECT 1 FROM user_inputs WHERE thread_id = ?1 AND state = ?2 LIMIT 1";
        let taken_over = "SELECT 1 FROM turn_deliveries WHERE id = ?1 AND provider_session_id <> (SELECT id FROM provider_sessions
              WHERE thread_id = ?2 ORDER BY started_at DESC, rowid DESC LIMIT 1) LIMIT 1";
        if one(queued, [&round.thread_id, "queued"])?
            || running && one(taken_over, [&turn.turn_id, &round.thread_id])?
        {
            return Ok(None);
        }
    }
    let asking = "SELECT 1 FROM attention_requests WHERE task_id = ?1 AND kind = 'question' AND state = ?2 LIMIT 1";
    let asks = one(asking, [&round.task_id, "open"])?;
    Ok((!asks).then_some(round))
}

impl Listening {
    /// The round to look at as a lead's turn or session ends, and how: once the lead is done, after a turn. A turn the person
    /// interrupted is theirs to carry on; one its agent went in the middle of is looked at as its session ends, which says how.
    pub(in crate::changes) async fn round_ended(
        &self,
        end: &End,
    ) -> Result<Option<(Round, Settling)>, Failed> {
        let running = self.lead.running(end.thread_id());
        let how = match end {
            End::TurnEnded(turn) => {
                let why = turn.error_class.as_deref();
                if turn.state == "interrupted"
                    || matches!(why, Some("usage_limit" | "agent_exited"))
                {
                    return Ok(None);
                }
                Settling::default()
            }
            End::SessionEnded(_) if running => return Ok(None),
            End::SessionEnded(session) => match session.state.as_str() {
                "superseded" => return Ok(None),
                // Stopped by the person, it is theirs: it isn't started again to try once more. Gone on its own, it is asked again.
                "completed" => Settling::stopped(STOPPED_FIRST),
                state => Settling {
                    lost: state == "lost",
                    ..Settling::default()
                },
            },
            _ => return Ok(None),
        };
        let end = end.clone();
        let read = self.read(move |connection| looked_at(connection, &end, running));
        Ok(read.await?.map(|round| (round, how)))
    }

    /// Where each of these repositories' folders of the task is; none where it is gone.
    pub(super) async fn folders_of(
        &self,
        task_id: &str,
        slugs: Vec<String>,
    ) -> Result<Vec<Option<PathBuf>>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| {
            let each = slugs.iter().map(|slug| {
                let path = worktree_of(connection, &device, &task, slug)?;
                Ok(path.map(PathBuf::from))
            });
            each.collect::<Result<Vec<_>, ReadError>>()
        });
        Ok(read.await?)
    }

    pub(super) async fn ended_of(
        &self,
        task_id: &str,
        conflicts: &[Conflict],
    ) -> Result<Ended, Failed> {
        let slugs = conflicts.iter().map(|one| one.repository.clone()).collect();
        self.heads_of(task_id, slugs).await
    }

    async fn round_stands(
        &self,
        task_id: &str,
        conflicts: &[Conflict],
    ) -> Result<Standing, Failed> {
        let slugs = conflicts.iter().map(|one| one.repository.clone()).collect();
        let folders = self.folders_of(task_id, slugs).await?;
        let mut standing = Standing {
            failures: Vec::new(),
            uncommitted: Vec::new(),
            unread: false,
        };
        for (conflict, folder) in conflicts.iter().zip(folders) {
            let left = match folder.filter(|folder| folder.exists()) {
                None => {
                    standing.unread = true;
                    Some(Left::why("Its worktree is gone."))
                }
                // Git failing in one repository is why that one isn't resolved: the round is still settled.
                Some(folder) => match unresolved(&self.git, &folder, conflict).await {
                    Ok(left) => left,
                    Err(failed) => {
                        tracing::warn!(error = %failed, "Could not read the worktree of a conflict");
                        standing.unread = true;
                        let said = said_of(&failed);
                        Some(Left::why(format!(
                            "Althar couldn’t read its worktree: {said}"
                        )))
                    }
                },
            };
            let Some(Left { why, uncommitted }) = left else {
                continue;
            };
            standing.failures.push(match conflicts.len() {
                1 => why,
                _ => format!("{}: {why}", conflict.name),
            });
            if uncommitted {
                standing.uncommitted.push(conflict.clone());
            }
        }
        Ok(standing)
    }

    /// How the person stopped a round's lead since it was last asked, which is recorded as they press, before anything waits.
    async fn stop_since(&self, round: &Round) -> Result<Option<String>, Failed> {
        let (task, since) = (round.task_id.clone(), round.updated_at.clone());
        let read = self.read(move |connection| stop_since(connection, &task, &since));
        Ok(read.await?)
    }

    /// Looks at a round once the lead's turn on it is over. Resolving the conflict, it is resolved or not; fixing the checks that
    /// failed on what Althar pushed, a fix is committed on top of it or not. Done, it goes on, unless its lead was stopped, when
    /// it waits for the person; not, the lead is asked once more with why, unless it was stopped or has been asked enough, and
    /// then it is the person's. For whoever has its task to itself.
    pub(in crate::changes) async fn settle_round(
        &self,
        id: &str,
        looked: Settling,
    ) -> Result<(), Failed> {
        let round = self.round_now(id).await?;
        let Some(round) = round.filter(Round::is_resolving) else {
            return Ok(());
        };
        // Stopped while this waited for the task, or as Althar stopped: the round is the person's all the same.
        let how = match self.stop_since(&round).await? {
            Some(stop) if !looked.stopped => Settling::stopped(format!("You {stop} the lead.")),
            _ => looked,
        };
        let conflicts = round.on()?;
        // Not come in, the branch here isn't what the lead did: the round waits for its work, unless the person stopped the lead.
        let away = self.work_back_of(&round).await?;
        if let Some(away) = away.as_ref().filter(|_| !how.stopped) {
            return self.awaits_back(&round, &conflicts, away).await;
        }
        self.looked_for().came_back(&round.task_id);
        let Standing {
            mut failures,
            uncommitted,
            ..
        } = self.round_stands(&round.task_id, &conflicts).await?;
        // The workspace's copy may be behind the worker's, which is the branch as it is: nothing is settled, or pushed, on it.
        if let Some(away) = away {
            let why =
                format!("What the lead did on its worker didn't come back to be looked at: {away}");
            failures.insert(0, why);
        }
        let ended = self.ended_of(&round.task_id, &conflicts).await?;
        // Asked to fix the checks on what Althar pushed: what it pushed is where a fix goes on top.
        let fixing = round.pushed_head.as_deref();
        if fixing.is_some_and(|pushed| ended.iter().all(|(_, head)| head == pushed))
            && failures.is_empty()
        {
            failures.push("Nothing was committed to fix them.".to_owned());
        }
        let place = self.place_of(&round.task_id, round.url.as_deref()).await?;
        let place = place.as_deref();
        let on = where_line(&conflicts);
        if failures.is_empty() {
            // Its lead stopped, what it did is the person's to look at: nothing is pushed for it.
            if how.stopped && round.url.is_some() {
                let title = match fixing {
                    None => format!("The lead resolved the conflict with {on}."),
                    Some(_) => "The lead fixed the checks on the merge.".to_owned(),
                };
                let said =
                    Notice::info(title).saying(format!("Not pushed to {}.", change_of(place)));
                return self
                    .end_round(round, Some(ended), Some(said), fields! {})
                    .await;
            }
            return match fixing {
                None => self.resolved(&round, &conflicts, ended, place).await,
                Some(base) => self.fixed(&round, base, ended, place).await,
            };
        }
        let only_commit = uncommitted.len() == failures.len();
        let asked_before = how.why.is_some();
        failures.splice(0..0, how.why);
        let failure = failures.join(" ");
        let again = |failure: &str| {
            let left = if only_commit { &uncommitted[..] } else { &[] };
            let again = Again {
                failure,
                uncommitted: left,
            };
            note_for(&conflicts, place, Some(again), None)
        };
        // Its agent went on its own partway: that try isn't the lead's, and it is asked again, once for each.
        if how.lost && fixing.is_none() && self.rounds.first_lost(&round) {
            let said = Notice::info(format!(
                "The lead stopped before it resolved the conflict with {on}."
            ));
            self.say_of(&round, said.saying("The lead is asked again."))
                .await?;
            let body = again(&format!(
                "Your agent stopped before you were done. {failure}"
            ));
            let ask = Ask {
                by: "trying again",
                attempt: round.attempt,
                body,
                why: fields! { "failure" => failure, "lost" => true },
            };
            return Box::pin(self.ask_lead(&round.id, ask)).await;
        }
        // A fix for the checks is the lead's one more try already: only resolving the conflict is asked again.
        if fixing.is_none() && !asked_before && round.attempt < ATTEMPTS {
            let said = Notice::info(format!(
                "The conflict with {on} isn’t resolved yet: {failure}"
            ));
            self.say_of(&round, said.saying("The lead is trying once more."))
                .await?;
            // Asked to commit it where that is all that was left, not to resolve it again.
            let ask = Ask {
                by: "trying again",
                attempt: round.attempt + 1,
                body: again(&failure),
                why: fields! { "failure" => failure },
            };
            return Box::pin(self.ask_lead(&round.id, ask)).await;
        }
        let title = match fixing {
            None => format!("The lead couldn’t resolve the conflict with {on}."),
            Some(_) => "The lead couldn’t fix the checks on the merge.".to_owned(),
        };
        let said = Notice::warning(title).saying(failure.as_str());
        let system = self.instance.system_id.clone();
        let failing = move |writing: &Writing<'_>| {
            keeping::fail(writing, &system, &round, (&failure, &ended), said)
        };
        Ok(self.ledger.write(None, failing).await?)
    }

    /// A round's lead's work brought back from its worker: none where it came, or it works here; else why not, in a sentence. A
    /// worker that isn't connected is only said to be away: the round is looked at once its work comes in, with nothing for the
    /// person to try meanwhile.
    async fn work_back_of(&self, round: &Round) -> Result<Option<String>, Failed> {
        let refused = self.work_back.from_worker(&round.task_id, None).await?;
        Ok(refused.map(|refused| match refused.is_away() {
            true => format!("{} isn’t connected.", refused.name),
            false => refused.words,
        }))
    }

    /// A round whose lead's work on its worker couldn't come in waits for it: said in the thread once, for as long as the reason
    /// stays.
    async fn awaits_back(
        &self,
        round: &Round,
        conflicts: &[Conflict],
        why: &str,
    ) -> Result<(), Failed> {
        const NOT_IN: &str = "The lead’s work on its worker hasn’t come in yet.";
        let waits = format!("{NOT_IN} {why}");
        let task = round.task_id.as_str();
        let is_new = self.looked_for().wait_back(task, &round.id, waits);
        self.shows_again(task).await?;
        if !is_new {
            return Ok(());
        }
        let on = where_line(conflicts);
        let said = Notice::warning(NOT_IN).saying(format!(
            "{why} Althar looks at the conflict with {on} once it comes in, without asking the lead again."
        ));
        self.say_of(round, said).await
    }

    /// A round that waited for its lead's work, looked at again now it has come in. For whoever has its task to itself.
    pub(in crate::changes) async fn look_back_again(&self, task_id: &str) -> Result<(), Failed> {
        match self.looked_for().waits_back(task_id) {
            Some((round_id, _)) => self.settle_round(&round_id, Settling::default()).await,
            None => Ok(()),
        }
    }

    pub(super) async fn say_of(&self, round: &Round, said: Notice) -> Result<(), Failed> {
        let round = round.clone();
        let saying = move |writing: &Writing<'_>| keeping::say(writing, round.thread(), said);
        Ok(self.ledger.write(None, saying).await?)
    }

    pub(super) async fn end_round(
        &self,
        round: Round,
        ended: Option<Ended>,
        said: Option<Notice>,
        payload: Json,
    ) -> Result<(), Failed> {
        let system = self.instance.system_id.clone();
        let ending = move |writing: &Writing<'_>| {
            keeping::end(writing, &system, &round, ended.as_ref(), (said, payload))
        };
        Ok(self.ledger.write(None, ending).await?)
    }

    /// A round an earlier launch left with its lead at work. Resolved by then, it is settled so; still conflicting, its lead is
    /// asked again once it has a place, rather than the round handed to the person for Althar's own stop. One fixing the checks on
    /// what Althar pushed, or whose folder is gone, is settled as it stands. One its lead is at already, started again before this
    /// looked, is looked at as that ends.
    pub(super) async fn resume_round(&self, id: &str) -> Result<(), Failed> {
        let round = self.round_now(id).await?;
        let Some(round) = round.filter(|round| round.is_resolving() && !round.is_waiting()) else {
            return Ok(());
        };
        if !self.lead.hears() || self.lead.running(&round.thread_id) {
            return Ok(());
        }
        let conflicts = round.on()?;
        let stopped = self.stop_since(&round).await?.is_some();
        // Not brought back, the workspace's copy isn't the branch as it is: the lead is asked again rather than the round settled.
        let away = match round.pushed_head.is_some() || stopped {
            true => None,
            false => self.work_back_of(&round).await?,
        };
        let standing = self.round_stands(&round.task_id, &conflicts).await?;
        if round.pushed_head.is_some() || standing.unread || stopped {
            let how = Settling::because(STOPPED_MIDWAY);
            return self.settle_round(id, how).await;
        }
        // Its lead's work on its worker not in yet, what is here says nothing of how far it got: it waits for that.
        if let Some(away) = away {
            return self.awaits_back(&round, &conflicts, &away).await;
        }
        if standing.failures.is_empty() {
            return self.settle_round(id, Settling::default()).await;
        }
        let place = self.place_of(&round.task_id, round.url.as_deref()).await?;
        let body = note_for(&conflicts, place.as_deref(), None, None);
        let system = self.instance.system_id.clone();
        let waiting =
            move |writing: &Writing<'_>| keeping::waits_again(writing, &system, &round, body);
        Ok(self.ledger.write(None, waiting).await?)
    }

    /// A round on a pull request Althar no longer listens to: the person's, since nothing it does there is heard. Nothing where it
    /// is over meanwhile, as one the person stopped.
    pub(super) async fn unfollow_round(&self, id: &str) -> Result<(), Failed> {
        let round = self.round_now(id).await?;
        let Some(round) = round.filter(Round::is_under_way) else {
            return Ok(());
        };
        let ended = self.ended_of(&round.task_id, &round.on()?).await?;
        let system = self.instance.system_id.clone();
        let ending = move |writing: &Writing<'_>| unfollowed(writing, &system, &round, ended);
        Ok(self.ledger.write(None, ending).await?)
    }

    /// The person stopped or interrupted a task's lead, which was recorded as they did: what it was resolving waits for them, and
    /// the checks of a round waiting on them are theirs. For whoever has the task to itself.
    pub(in crate::changes) async fn stopped_rounds(
        &self,
        task_id: &str,
        how: Stopped,
    ) -> Result<(), Failed> {
        let (task, stops) = (task_id.to_owned(), how == Stopped::Stopped);
        let read = self.read(move |connection| {
            let rounds = under_way(connection, &task, None)?.into_iter();
            let each = rounds.map(|round| {
                let ended = stops && ended_since(connection, &round)?;
                Ok::<_, ReadError>((round, ended))
            });
            each.collect::<Result<Vec<_>, _>>()
        });
        let how = how.as_str();
        for (round, ended) in read.await? {
            if round.is_resolving() {
                // Its session's end settles it too, whichever comes first: both say the same.
                let why = match ended {
                    true => STOPPED_FIRST.to_owned(),
                    false => format!("You {how} the lead."),
                };
                self.settle_round(&round.id, Settling::stopped(why)).await?;
                continue;
            }
            let place = self.place_of(&round.task_id, round.url.as_deref()).await?;
            let place = change_of(place.as_deref());
            let said = format!("You {how} the lead. The checks on {place} are yours.");
            self.end_round(round, None, Some(Notice::info(said)), fields! {})
                .await?;
        }
        Ok(())
    }
}
