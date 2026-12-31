//! What a pull request's checks say of what Althar pushed for a round (`checked`, `overtaken`, packages/runtime/src/workflow/
//! conflicts/changeConflicts.ts).

use althar_connectors::dates::date_parse;
use althar_connectors::errors::Reason;
use althar_connectors::model::{ChangeRequest, ChangeState, Check, CheckState};
use althar_kit::time::span_of;
use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::checks::{ChecksSum, Outcome, checks_of};
use althar_rt_read::standing::STUCK_AFTER;
use althar_rt_read::standing::line::queue::Order;
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

use super::super::checks::{RERUN_SHOWS, ran_again};
use super::super::heard::{Heard, hear};
use super::super::look::Look;
use super::super::reruns::Rerun;
use super::super::turns::Listening;
use super::Ask;
use crate::busy::Entering;
use crate::conflicts::keeping::{self, Notice};
use crate::conflicts::rounds::{Round, checking_on, taken};
use crate::conflicts::words::{ATTEMPTS, FailedChecks, change_of, checks_failed, fix_note_for};
use crate::failed::Failed;

/// How long after a push a pull request with no checks is taken for one that has none.
const NO_CHECKS_AFTER: i64 = 2 * 60_000;

/// What failed or was cancelled, run again: how it is said, and heard.
struct Once<'a> {
    checks: &'a [&'a Check],
    said: String,
    payload: Json,
}

impl Listening {
    async fn checking_on(&self, task_id: &str, url: &str) -> Result<Option<Round>, Failed> {
        let (task, at) = (task_id.to_owned(), url.to_owned());
        let read = self.read(move |connection| checking_on(connection, &task, &at));
        Ok(read.await?)
    }

    /// A round waiting on the checks of the merge it pushed, over: what it merged moved on, and conflicts again.
    pub(in crate::changes) async fn overtakes_round(
        &self,
        task_id: &str,
        url: &str,
    ) -> Result<(), Failed> {
        let Some(round) = self.checking_on(task_id, url).await? else {
            return Ok(());
        };
        self.end_round(round, None, None, fields! { "overtaken" => true })
            .await
    }

    /// Whether a task's lead goes on with it: open, its run done.
    async fn goes_on(&self, task_id: &str) -> Result<bool, Failed> {
        let task = task_id.to_owned();
        let read = self.read(move |connection| {
            let goes: Option<i64> = first(
                connection,
                "SELECT k.state = 'open' AND ifnull((SELECT state FROM runs WHERE task_id = k.id
                      ORDER BY created_at DESC, rowid DESC LIMIT 1), '') = 'succeeded' FROM tasks k WHERE k.id = ?1",
                [task],
                |row| row.get(0),
            )?;
            Ok(goes == Some(1))
        });
        Ok(read.await?)
    }
}

impl Look<'_> {
    /// The checks that failed on the pull request as Althar last saw it, its head's, where they are its lead's to see through
    /// (ADR-070): not those the person took over, brought to them, or out of tries. Which, and the ends of their logs where the
    /// host still gives them.
    pub(in crate::changes) async fn failed_now(&self) -> Result<Option<FailedChecks>, Failed> {
        let links = self.of.listened_of(&self.link.task_id).await?;
        let Some(link) = links.iter().find(|link| link.id == self.link.id) else {
            return Ok(None);
        };
        let seen = link.seen()?;
        let failed = seen.checks().filter(|sum| {
            Some(sum.sha.as_str()) == seen.head_sha() && sum.outcome == Outcome::Failed
        });
        let Some(sum) = failed else {
            return Ok(None);
        };
        if !self.fixing().await?.is_some_and(|fixing| fixing.open) {
            return Ok(None);
        }
        Ok(Some(FailedChecks {
            logs: self.failed_logs(&sum.sha).await,
            failing: sum.failing,
        }))
    }

    /// Passed, or none once they have had time to start, the round is resolved. Failed, the lead is asked to fix them within the
    /// round, rather than as failed checks always reach it, and its fix is pushed in turn; once it has been asked enough, the
    /// round is the person's. The pull request settled, or moved on past what Althar pushed, ends the round, and what comes after
    /// is as ever. `read` is the checks on its head as this look read them, so both go by the same reading. Whether the round took
    /// the failure, so it isn't told the lead twice.
    pub(in crate::changes) async fn checked(
        &self,
        now: &ChangeRequest,
        url: &str,
        read: Option<&[Check]>,
    ) -> Result<bool, Failed> {
        let of = self.of;
        let Some(round) = of.checking_on(&self.link.task_id, url).await? else {
            return Ok(false);
        };
        if of.asks_nobody(&round.task_id).await?.is_some() {
            return Ok(false);
        }
        let Some(pushed) = round.pushed_head.clone() else {
            return Ok(false);
        };
        let folders = of.folders_of(&round.task_id, round.repositories()?).await?;
        let worktree = folders.into_iter().flatten().next();
        let head = match &now.head_sha {
            Some(head) if now.state == ChangeState::Open => head,
            _ => return self.over(round, None).await,
        };
        if *head != pushed {
            // The host may not have read the push yet: what it had before is behind what was pushed.
            let behind = match &worktree {
                Some(worktree) => of.git.is_under(worktree, head, &pushed).await,
                None => false,
            };
            return match behind {
                true => Ok(false),
                false => self.over(round, None).await,
            };
        }
        let asked;
        let all = match read {
            Some(read) => read,
            None => match self.host.checks(self.repository, head, false).await {
                Ok(read) => {
                    asked = read;
                    &asked
                }
                // Checks it can't read Althar can't see through (ADR-041): the round ends, and they are the person's.
                Err(error) if matches!(error.reason, Reason::Forbidden | Reason::NotFound) => {
                    let place = of.place_of(&round.task_id, Some(url)).await?;
                    let title = format!(
                        "Can't read the checks on what was pushed to {}.",
                        change_of(place.as_deref())
                    );
                    let payload = fields! { "message" => "Not readable." };
                    let id = format!("unreadable:{head}");
                    let heard = Heard::new("checks_unreadable", id, payload);
                    return self.given_up(round, heard, "unreadable", title).await;
                }
                Err(error) => return Err(error.into()),
            },
        };
        let sum = checks_of(head, all);
        self.stands(round, sum, all, worktree.as_deref()).await
    }

    /// How a round's checks stand, done.
    async fn stands(
        &self,
        round: Round,
        sum: ChecksSum,
        all: &[Check],
        worktree: Option<&std::path::Path>,
    ) -> Result<bool, Failed> {
        let place = self
            .of
            .place_of(&round.task_id, round.url.as_deref())
            .await?;
        let place = change_of(place.as_deref()).to_owned();
        let since = date_parse(&round.updated_at).map_or(0, |at| self.of.now() - at);
        let ready = |title: String| Notice::info(title).saying("Ready to merge.");
        match sum.outcome {
            // That run too long, neither.
            Outcome::Running if since < STUCK_AFTER => Ok(false),
            Outcome::Running => {
                let ran = span_of(since);
                let title = format!(
                    "The checks on what was pushed to {place} are still running after {ran}."
                );
                let of = fields! { "sha" => sum.sha.as_str() };
                let heard = Heard::new("checks_stuck", format!("stuck:{}", sum.sha), of);
                self.given_up(round, heard, "stuck", title).await
            }
            Outcome::None if since < NO_CHECKS_AFTER => Ok(false),
            Outcome::None => {
                let said = ready(format!("No checks ran on what was pushed to {place}."));
                self.over(round, Some(said)).await
            }
            Outcome::Passed => {
                let said = ready(format!("The checks passed on {place}."));
                self.over(round, Some(said)).await
            }
            Outcome::Failed if sum.failed == 0 => {
                let checks = all
                    .iter()
                    .filter(|check| check.state == CheckState::Cancelled);
                self.cancelled_on(round, &sum, checks.collect(), &place)
                    .await
            }
            Outcome::Failed => self.failed_on(round, sum, all, (&place, worktree)).await,
        }
    }

    /// Cancelled, a check blocks the merge, but gives the lead no failure to fix: run again once, as outside a round, then left
    /// to the person without spending a try.
    async fn cancelled_on(
        &self,
        round: Round,
        sum: &ChecksSum,
        cancelled: Vec<&Check>,
        place: &str,
    ) -> Result<bool, Failed> {
        let which = match cancelled.len() {
            1 => "a cancelled check".to_owned(),
            several => format!("{several} cancelled checks"),
        };
        let once = Once {
            checks: &cancelled,
            said: format!("Running {which} on {place} again."),
            payload: fields! { "sha" => sum.sha.as_str(), "cancelled" => true },
        };
        if self.runs_once(&sum.sha, once).await? {
            return Ok(true);
        }
        let said = Notice::warning(format!("The checks on {place} were cancelled."))
            .saying("Run them again on the host before merging.");
        self.over(round, Some(said)).await
    }

    /// Whether what ended so on a commit runs again, or was asked to and hasn't shown yet: once in all.
    async fn runs_once(&self, sha: &str, once: Once<'_>) -> Result<bool, Failed> {
        let (link, of) = (self.link.id.clone(), sha.to_owned());
        let reran = self
            .read(move |connection| ran_again(connection, &link, &of))
            .await?;
        if let Some(reran) = reran {
            let shows = date_parse(&reran.at).is_some_and(|at| self.of.now() - at <= RERUN_SHOWS);
            return Ok(!reran.started && shows);
        }
        let again = Rerun {
            id: format!("rerun:{sha}"),
            payload: once.payload,
            said: once.said,
        };
        self.rerun(sha, once.checks, again).await
    }

    async fn failed_on(
        &self,
        round: Round,
        sum: ChecksSum,
        all: &[Check],
        (place, worktree): (&str, Option<&std::path::Path>),
    ) -> Result<bool, Failed> {
        let of = self.of;
        let leaves = |round| {
            let failing = fields! { "failing" => sum.failing.clone() };
            of.end_round(round, None, None, failing)
        };
        // The lead committed something else since: the fix goes with it, for the person to push, as failed checks always do.
        let head = match worktree {
            Some(worktree) => of.git.commit_of(worktree, "HEAD").await.ok(),
            None => None,
        };
        if head != round.pushed_head {
            leaves(round).await?;
            return Ok(false);
        }
        // One may have failed by chance: run again once, as failed checks always are (ADR-041), before the lead is asked, and
        // heard again once the host shows it running, or a while after.
        let failed = all.iter().filter(|check| check.state == CheckState::Failed);
        let failed: Vec<&Check> = failed.collect();
        let which = match sum.failing.len() {
            1 => "a failed check".to_owned(),
            several => format!("{several} failed checks"),
        };
        let once = Once {
            checks: &failed,
            said: format!("Running {which} on {place} again."),
            payload: fields! { "sha" => sum.sha.as_str() },
        };
        if self.runs_once(&sum.sha, once).await? {
            return Ok(true);
        }
        let title = format!("{} on {place}.", checks_failed(&sum.failing));
        // Asked enough within the round, or the change's tries at its checks spent across rounds (FIX_ROUNDS): the person's.
        let spent = self.fixing().await?.is_some_and(|fixing| fixing.given);
        if round.attempt >= ATTEMPTS || spent {
            self.hands_over(round, &sum, Notice::warning(title)).await?;
            return Ok(true);
        }
        // A task stopped or settled meanwhile isn't its lead's to go on with: the failure goes as failed checks always do.
        if !of.goes_on(&round.task_id).await? {
            leaves(round).await?;
            return Ok(false);
        }
        let failed = FailedChecks {
            logs: self.logs_of(all).await,
            failing: sum.failing,
        };
        self.asks_to_fix(round, failed, (title, place)).await?;
        Ok(true)
    }

    /// Its lead takes a place among the agents at work on this computer to fix them, or the round keeps its ask and waits for one.
    async fn asks_to_fix(
        &self,
        round: Round,
        failed: FailedChecks,
        (title, place): (String, &str),
    ) -> Result<(), Failed> {
        let of = self.of;
        let (id, attempt) = (round.id.clone(), round.attempt + 1);
        let body = fix_note_for(Some(place), &failed);
        let why = fields! { "failing" => failed.failing.clone() };
        let (busy, system, asks) = (of.busy.clone(), of.instance.system_id.clone(), body.clone());
        let asking = move |writing: &Writing<'_>| {
            // Checks to fix: the work of a task under way.
            let entering = Entering {
                order: Order::Underway,
                ..Entering::first(&round.task_id)
            };
            let place = busy.enter(writing, &entering)?;
            let (what, how) = (
                (&failed.failing[..], asks.as_str()),
                (title, place.is_some()),
            );
            keeping::checks_fail(writing, &system, &round, what, how)?;
            Ok::<_, ActError>(place)
        };
        let Some(_place) = of.ledger.write(None, asking).await? else {
            of.busy.wake();
            return Ok(());
        };
        let ask = Ask {
            by: "checks failed",
            attempt,
            body,
            why,
        };
        of.ask_lead(&id, ask).await
    }

    /// Theirs now, as checks its lead brought to them are: this failure, heard again, doesn't wake the lead (`fixes_of`).
    async fn hands_over(&self, round: Round, sum: &ChecksSum, said: Notice) -> Result<(), Failed> {
        let failure = format!("The checks failed on it: {}.", sum.failing.join(", "));
        let ended = self.of.ended_of(&round.task_id, &round.on()?).await?;
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let sha = sum.sha.clone();
        let handing = move |writing: &Writing<'_>| {
            keeping::fail(writing, &system, &round, (&failure, &ended), said)?;
            let id = format!("handed:{sha}:{}", writing.timestamp()?);
            let payload = fields! { "sha" => sha.as_str(), "why" => failure.as_str() };
            let handed = Heard::new("checks_handed", id, payload);
            hear(writing, &system, &link, &handed, None)?;
            Ok::<_, ActError>(())
        };
        Ok(self.of.ledger.write(None, handing).await?)
    }

    /// The round is over, whatever its checks do next: its failures, if any, are told as ever.
    async fn over(&self, round: Round, said: Option<Notice>) -> Result<bool, Failed> {
        self.of.end_round(round, None, said, fields! {}).await?;
        Ok(false)
    }

    /// Althar can't see its checks through: it is over, and the change the person's from now.
    async fn given_up(
        &self,
        round: Round,
        heard: Heard,
        how: &'static str,
        title: String,
    ) -> Result<bool, Failed> {
        let (link, system) = (self.link.clone(), self.of.instance.system_id.clone());
        let giving = move |writing: &Writing<'_>| {
            hear(writing, &system, &link, &heard, None)?;
            taken(writing, &round.task_id, how)?;
            let said = Some(Notice::warning(title));
            keeping::end(writing, &system, &round, None, (said, fields! {}))
        };
        self.of.ledger.write(None, giving).await?;
        Ok(false)
    }
}
