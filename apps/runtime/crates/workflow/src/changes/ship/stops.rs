//! What a Ship does past its push, as far as its route goes (`readyStop`, `mergeStop`, `mergeOne`, `awaitMerge`,
//! packages/runtime/src/workflow/runs/runShipping.ts): each pull request it sent to marked ready for review, then merged once
//! the checks its target requires pass, its run under way at that stop until then.
//!
//! What it merges is what the person shipped, or saw: a head someone else moved since is refused, and said.

use std::sync::Arc;
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_kit::background::Queue;
use althar_kit::errors::ErrorCode;
use althar_record::Writing;
use althar_record::json::Json;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::ending::Over;
use super::records::{Attempt, Run, attempt_state};
use super::standing::Stood;
use super::unread::is_away;
use crate::changes::Inner;
use crate::changes::pushed::sent_to;
use crate::changes::reaching::Reached;
use crate::changes::records::{Snapshot, links_of, seen_of};
use crate::changes::shipping::{Heads, head_of};
use crate::failed::Failed;
use crate::outward::Stands;

/// How long a host may take to start a pull request's checks, from when it first refused it for them, in turns of listening:
/// ten minutes.
pub(super) const CHECKS_START_WITHIN: f64 = 20.0;

/// What a look at a Ship that waits to merge came to.
enum Turn {
    /// These it waits for still.
    Left(Vec<String>),
    /// It waits for none, or goes no further.
    Over,
    /// It was stopped, or another run took its place.
    Gone,
}

/// How far a Ship has gone with a pull request at its merge stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Going {
    /// Merged, or not with why.
    Done,
    /// It waits on its required checks.
    Waits,
    /// Not sent: the Ship goes no further than ready now, or is over.
    Rerouted,
}

/// Whether it stopped as its run no longer merges, read as its merge was to be sent.
fn is_rerouted(failed: &Failed) -> bool {
    use althar_kit::errors::ShipRefusal::NotShipping;
    let code = match failed {
        Failed::Act(ActError::Refused(code)) => code,
        _ => return false,
    };
    matches!(**code, ErrorCode::ShipRefused { why: NotShipping })
}

/// Whether its host didn't answer as it was to merge, so it may have merged or not: the next look says which.
fn is_unanswered(failed: &Failed) -> bool {
    let uncertain = matches!(failed, Failed::Act(ActError::Refused(code)) if matches!(**code, ErrorCode::OutwardUncertain));
    uncertain || is_away(failed)
}

/// Its host's plain no, or a head that moved as it merged: a denial is said as it is.
fn is_plain_no(failed: &Failed) -> bool {
    match failed {
        Failed::Host(ConnectorFailed { reason, .. }) => *reason == Reason::Rejected,
        Failed::Act(ActError::Refused(code)) => {
            matches!(**code, ErrorCode::ChangedSinceSeen { .. })
        }
        _ => false,
    }
}

impl Run {
    /// Whether it still merges: under way, its route as far as merged.
    fn still_merges(&self, writing: &Writing<'_>) -> Result<(), ActError> {
        let merges = writing.read(|connection| {
            let ship = self.ship(connection)?;
            let merges = ship.is_some_and(|ship| ship.far() == Some("merge"));
            Ok::<_, ActError>(merges && self.is_going(connection)?)
        })?;
        match merges {
            true => Ok(()),
            false => Err(super::pressing::refused(
                althar_kit::errors::ShipRefusal::NotShipping,
            )),
        }
    }

    /// What it asks as each merge's intent is kept: a new route lands before it, and nothing is sent, or after, and reads it was.
    fn stands(&self) -> Stands {
        let run = self.clone();
        Box::new(move |writing: &Writing<'_>| run.still_merges(writing))
    }
}

impl Inner {
    /// Says a line of a Ship in its task's thread, on its own.
    async fn note(&self, run: &Run, severity: &'static str, title: String) -> Result<(), Failed> {
        let run = run.clone();
        let saying = move |writing: &Writing<'_>| run.note(writing, (severity, &title));
        Ok(self.listening.ledger.write(None, saying).await?)
    }

    /// Keeps something of a Ship on its run, said at once.
    async fn keeps(&self, run: &Run, at: &'static str, value: Json) -> Result<(), Failed> {
        let run = run.clone();
        let keeping = move |writing: &Writing<'_>| {
            run.sets(writing, at, &value)?;
            touch_card(writing, &run.task)
        };
        Ok(self.listening.ledger.write(None, keeping).await?)
    }

    /// The pull requests its merge stop waits on the checks of, for its card's one wait.
    async fn waits_on(&self, run: &Run, urls: &[String]) -> Result<(), Failed> {
        let urls = Json::List(urls.iter().map(Json::from).collect());
        self.keeps(run, "$.ships.waiting", urls).await
    }

    /// Whether it goes as far as merged, as it stands now.
    pub(super) async fn goes_as_far(
        &self,
        run: &Run,
        fars: &'static [&'static str],
    ) -> Result<bool, Failed> {
        let run = run.clone();
        let read = self.listening.read(move |connection| {
            let ship = run.ship(connection)?;
            Ok(ship.is_some_and(|ship| ship.far().is_some_and(|far| fars.contains(&far))))
        });
        Ok(read.await?)
    }

    /// Its route's ready stop: each open draft it sent to is marked ready for review. One its host won't mark is said.
    pub(super) async fn ready_stop(&self, run: &Run, urls: &[String]) -> Result<(), Failed> {
        self.keeps(run, "$.ships.at", "ready".into()).await?;
        let task = run.task.clone();
        let seen = self
            .listening
            .read(move |connection| seen_of(connection, &task));
        for one in seen.await? {
            if !one.is_open() || !one.draft() || !urls.iter().any(|url| url == one.url()) {
                continue;
            }
            self.cut()?;
            if let Err(failed) = self.listening.mark_ready(&run.task, Some(one.url())).await {
                self.cut()?;
                let name = one.name();
                let why = self.said(failed);
                self.note(
                    run,
                    "warning",
                    format!("Shipped, but {name} is still a draft: {why}"),
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Its route's merge stop: each open pull request it sent to merges at what it has now, where the checks its target requires
    /// have passed (or its branch's merge queue waits for them, or its host can't say); a required check that failed leaves it
    /// ready, a line saying why. Those still waiting on their required checks, by address. Unless the lead set a finding of this
    /// Ship's review aside, which a line says, leaving Merge to the person. `told`: their wait was said already.
    pub(super) async fn merge_stop(
        self: &Arc<Self>,
        run: &Run,
        urls: &[String],
        told: bool,
    ) -> Result<Vec<String>, Failed> {
        self.keeps(run, "$.ships.at", "merge".into()).await?;
        let execution = run.execution.clone();
        let aside = self.listening.read(move |connection| {
            first::<i64>(
                connection,
                "SELECT count(*) AS n FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id JOIN nodes n ON n.id = a.node_id
            WHERE n.execution_id = ?1 AND f.state = 'set_aside'",
                [execution],
                |row| row.get(0),
            )
        });
        let aside = aside.await?.unwrap_or_default();
        if aside > 0 {
            let which = match aside {
                1 => "a finding".to_owned(),
                count => format!("{count} findings"),
            };
            let said = format!(
                "Not merged: the lead set {which} of the review aside. Read why, then merge it yourself."
            );
            self.note(run, "warning", said).await?;
            return Ok(Vec::new());
        }
        let urls = &self.on_theirs(run, urls, told).await?;
        let heads = self.merge_heads(run, urls).await?;
        let mut waiting = Vec::new();
        for url in urls {
            match self.merges_one(run, (url, &heads), told).await? {
                Going::Rerouted => {
                    self.not_merged_now(run).await?;
                    return Ok(Vec::new());
                }
                // Said as each is found to wait, so its card offers Don't merge while the rest are still read.
                Going::Waits => {
                    waiting.push(url.clone());
                    self.waits_on(run, &waiting).await?;
                }
                Going::Done => {}
            }
        }
        if waiting.is_empty() {
            self.waits_on(run, &waiting).await?;
        }
        Ok(waiting)
    }

    /// Of those at `urls`, the ones stacked on nothing that waits for the person's own Push: they would merge it without that.
    async fn on_theirs(
        &self,
        run: &Run,
        urls: &[String],
        told: bool,
    ) -> Result<Vec<String>, Failed> {
        let listening = &self.listening;
        if listening.guarded_of(&run.task).await?.is_empty() {
            return Ok(urls.to_vec());
        }
        let (_, theirs) = listening.waiting_changes(&run.task, None).await?;
        let task = run.task.clone();
        let read = listening.read(move |connection| {
            let ours = rows::<(String, String)>(
                connection,
                "SELECT c.folder_id, c.pull_request_url AS url FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            WHERE w.task_id = ?1 AND c.pull_request_url IS NOT NULL",
                [&task],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok((ours, seen_of(connection, &task)?))
        });
        let (ours, seen) = read.await?;
        let named = |url: &str| {
            let its = seen.iter().find(|one| one.url() == url);
            its.map_or_else(|| url.to_owned(), Snapshot::name)
        };
        let mut goes = Vec::new();
        for url in urls {
            let stack = listening.stack_of(&run.task, url).await?;
            let waits = |one: &&String| {
                (ours.iter()).any(|(folder, its)| its == *one && theirs.contains(folder))
            };
            match stack.iter().skip(1).find(waits) {
                None => goes.push(url.clone()),
                Some(on) if !told => {
                    let (name, on) = (named(url), named(on));
                    let said = format!(
                        "Not merged: {name} is stacked on {on}, whose commits are yours to push."
                    );
                    self.note(run, "warning", said).await?;
                }
                Some(_) => {}
            }
        }
        Ok(goes)
    }

    /// The commit each merges at, by address, those beneath them in their stacks too: what it has as the Ship comes to it, up to
    /// what was shipped; kept, so what is pushed there while its checks run isn't merged for it. Where that is neither what the
    /// person saw as they pressed nor what Althar sent since, someone else's push is on it: it stays at what they saw, and isn't
    /// merged.
    async fn merge_heads(&self, run: &Run, urls: &[String]) -> Result<Heads, Failed> {
        let ship = self.ship_of(run).await?;
        if let Some(kept) = ship.merge_heads {
            return Ok(kept);
        }
        let task = run.task.clone();
        let (stacks, _) = self.listening.stacks_of(&task, urls).await?;
        let read = self.listening.read(move |connection| {
            let links = links_of(connection, &task)?.into_iter().map(|link| {
                let seen = link.seen()?;
                let sent = sent_to(connection, &link.project_id, seen.url())?;
                Ok((seen, sent))
            });
            links.collect::<Result<Vec<_>, ReadError>>()
        });
        let read = read.await?;
        let mut heads = Heads::new();
        for url in &stacks {
            let Some((now, sent)) = read.iter().find(|(now, _)| now.url() == url) else {
                continue;
            };
            let (now, sent) = (now.head_sha(), sent.as_deref());
            let head = match &ship.seen {
                Some(seen) if now != sent && now != head_of(seen, url) => {
                    head_of(seen, url).or(sent).or(now)
                }
                _ => now,
            };
            heads.extend(head.map(|head| (url.clone(), head.to_owned())));
        }
        let kept = heads
            .iter()
            .map(|(url, head)| (url.clone(), head.as_str().into()));
        self.keeps(run, "$.ships.mergeHeads", Json::Fields(kept.collect()))
            .await?;
        Ok(heads)
    }

    /// Its route goes no further than ready now: said, and nothing more merges.
    async fn not_merged_now(&self, run: &Run) -> Result<(), Failed> {
        let said = "Not merged: the Ship goes as far as ready for review now.".to_owned();
        self.note(run, "info", said).await
    }

    /// One pull request at a Ship's merge stop. Refused already while its checks ran, its checks are read past its queue until
    /// they pass, and only then is it sent again.
    async fn merges_one(
        self: &Arc<Self>,
        run: &Run,
        (url, heads): (&str, &Heads),
        told: bool,
    ) -> Result<Going, Failed> {
        let key = format!("{} {url}", run.id);
        if head_of(heads, url).is_none() {
            let said = "Shipped, but not merged: Althar doesn’t know which commit it is at. Merge it yourself.";
            self.note(run, "warning", said.to_owned()).await?;
            return Ok(Going::Done);
        }
        let going = self.merging(run, (url, heads, &key), told).await;
        if !matches!(going, Ok(Going::Waits)) {
            self.ships.refused().remove(&key);
            self.ships.unseen().remove(&key);
            self.ships.unanswered().remove(&key);
        }
        going
    }

    /// Where one stands, with those beneath it. One with a required check that failed, that couldn't be looked at for whether
    /// Althar runs it again, waits and is looked at again, for as long as checks may take to start; then the failure stands.
    async fn stood(
        &self,
        (on, heads, key): (&Reached, &Heads, &str),
        refused: bool,
        at: i64,
    ) -> Result<(String, Stood), Failed> {
        let looked = self.listening.stack_standing(on, heads, refused).await;
        let (name, stood) = match looked {
            Ok(stood) => stood,
            Err(failed) => {
                let of = (on.link.task_id.as_str(), on.seen.url(), heads, key);
                let unread = self.unread(of, &failed, at).await?;
                return unread.ok_or(failed);
            }
        };
        let Stood::Unseen { target, on } = stood else {
            self.ships.unseen().remove(key);
            return Ok((name, stood));
        };
        let since = {
            let mut unseen = self.ships.unseen();
            let kept = unseen.entry(key.to_owned()).or_insert((at, Vec::new()));
            kept.1.clone_from(&on);
            kept.0
        };
        let stood = match ((at - since) as f64) < self.listening.every * CHECKS_START_WITHIN {
            true => Stood::Waiting {
                target,
                on,
                unstarted: false,
            },
            false => Stood::Failed(on),
        };
        Ok((name, stood))
    }

    async fn merging(
        self: &Arc<Self>,
        run: &Run,
        (url, heads, key): (&str, &Heads, &str),
        told: bool,
    ) -> Result<Going, Failed> {
        let listening = &self.listening;
        let at = listening.now();
        let on = match listening.current(&run.task, Some(url)).await {
            Ok(on) => on,
            Err(failed) => {
                let stood = match matches!(failed, Failed::Host(_)) {
                    true => {
                        self.unread((&run.task, url, heads, key), &failed, at)
                            .await?
                    }
                    false => None,
                };
                return match stood {
                    Some((name, Stood::Failed(which))) => self.failed(run, &name, &which).await,
                    Some((name, stood)) => self.held(run, (&name, &stood), told).await,
                    None => self.not_merged(run, failed).await,
                };
            }
        };
        // Its checks not started a while after its host first refused it, none will: it is sent again, and a refusal said.
        let holds = |stood: &Stood| match stood {
            Stood::Unread => true,
            Stood::Waiting { unstarted, .. } => {
                let since = self.ships.refused().get(key).copied().unwrap_or(at);
                !unstarted || ((at - since) as f64) < listening.every * CHECKS_START_WITHIN
            }
            _ => false,
        };
        let refused = self.ships.refused().contains_key(key);
        self.cut()?;
        let standing = self.stood((&on, heads, key), refused, at).await;
        // Seen green as it was sent, a refusal isn't of its checks: it is said, never sent again for them.
        let green_when_sent = matches!(standing, Ok((_, Stood::Merge { green: true })));
        match standing {
            Ok((_, Stood::Gone)) => return Ok(Going::Done),
            Ok((name, Stood::Failed(which))) => return self.failed(run, &name, &which).await,
            Ok((name, stood)) if holds(&stood) => {
                return self.held(run, (&name, &stood), told).await;
            }
            Ok((_, Stood::Moved)) => {
                let moved = ErrorCode::ChangedSinceSeen { what: None };
                return self.not_merged(run, moved.into()).await;
            }
            // To merge, or its host couldn't say: merged as it stands, where its route still goes that far as it is sent.
            Ok((_, Stood::Unseen { .. })) => return Ok(Going::Waits),
            Ok((_, Stood::Merge { .. } | Stood::Waiting { .. } | Stood::Unread)) | Err(_) => {}
        }
        let mut sent = 0;
        loop {
            sent += 1;
            self.cut()?;
            let failed = match self
                .merges_as_it_stands((&run.task, url, heads), &|| Some(run.stands()))
                .await
            {
                Ok(()) => return Ok(Going::Done),
                Err(failed) => failed,
            };
            self.cut()?;
            if is_rerouted(&failed) {
                return Ok(Going::Rerouted);
            }
            if is_unanswered(&failed) {
                let (since, first) = {
                    let mut unanswered = self.ships.unanswered();
                    let first = !unanswered.contains_key(key);
                    (*unanswered.entry(key.to_owned()).or_insert(at), first)
                };
                if ((at - since) as f64) < listening.every * CHECKS_START_WITHIN {
                    tracing::warn!(error = %failed, "A Ship’s merge had no answer: it is looked at again");
                    if first {
                        let name = on.seen.name();
                        let said = format!(
                            "{name}’s host didn’t answer as it was to merge, so Althar looks again."
                        );
                        self.note(run, "info", said).await?;
                    }
                    return Ok(Going::Waits);
                }
            }
            // Refused outright while checks it is held to run or haven't started, it waits on them after all; refused as they turned
            // green, before it read them again, it is sent once more.
            if is_plain_no(&failed)
                && let Ok(on) = listening.current(&run.task, Some(url)).await
            {
                match self.stood((&on, heads, key), true, at).await {
                    Ok((name, stood)) if holds(&stood) => {
                        self.ships.refused().entry(key.to_owned()).or_insert(at);
                        tracing::info!(error = %failed, "A Ship’s merge was refused while its checks ran: it waits on them");
                        return self.held(run, (&name, &stood), told).await;
                    }
                    Ok((_, Stood::Merge { green: true })) if !green_when_sent && sent == 1 => {
                        tracing::info!(error = %failed, "A Ship’s merge was refused as its checks turned green: it is sent again");
                        continue;
                    }
                    _ => {}
                }
            }
            return self.not_merged(run, failed).await;
        }
    }

    async fn not_merged(&self, run: &Run, failed: Failed) -> Result<Going, Failed> {
        tracing::warn!(error = %failed, "A Ship’s merge was refused");
        let why = self.said(failed);
        self.note(run, "warning", format!("Shipped, but not merged: {why}"))
            .await?;
        Ok(Going::Done)
    }

    async fn failed(&self, run: &Run, name: &str, which: &[String]) -> Result<Going, Failed> {
        let which = match which.is_empty() {
            true => "A check it requires".to_owned(),
            false => which.join(", "),
        };
        let said = format!("Not merged: {which} failed on {name}, so it stays ready for review.");
        self.note(run, "warning", said).await?;
        Ok(Going::Done)
    }

    /// Said once, as it starts to wait: what it waits on.
    async fn held(
        &self,
        run: &Run,
        (name, stood): (&str, &Stood),
        told: bool,
    ) -> Result<Going, Failed> {
        if !told {
            let said = match stood {
                Stood::Waiting { target, on, .. } => {
                    let which = match on.is_empty() {
                        true => "the checks".to_owned(),
                        false => on.join(", "),
                    };
                    let pass = if on.len() == 1 { "passes" } else { "pass" };
                    format!("{name} merges once {which} {pass}, as {target} requires.")
                }
                _ => format!("{name} merges once its host answers: Althar couldn’t look at it."),
            };
            self.note(run, "info", said).await?;
        }
        Ok(Going::Waits)
    }

    /// A Ship waiting at its merge stop: each pull request is looked at again as often as Althar listens, or at once as its
    /// route changes, and merges once its required checks pass. Over once none waits, or its route goes no further than ready; a
    /// stop, or another run, leaves it, and it waits again as Althar starts. Apart, so nothing waits on it.
    pub(super) fn awaits_merge(
        self: &Arc<Self>,
        run: Run,
        attempt: Attempt,
        over: Over,
        waiting: Vec<String>,
    ) {
        let (inner, wake) = (self.clone(), Arc::new(Queue::sliding(1)));
        self.ships.wakes().insert(run.id.clone(), wake.clone());
        let listening = &self.listening;
        listening.background.run(
            "Ship.awaitMerge",
            &listening.scope,
            move |turns| async move {
                turns.claim(&wake);
                // Changed before it could be woken, it looks again at once.
                let goes = turns.round(inner.goes_as_far(&run, &["merge"]));
                if !matches!(goes.await, Ok(true)) {
                    wake.offer(());
                }
                let every = Duration::from_millis(inner.listening.every as u64);
                let mut left = waiting.clone();
                loop {
                    if left.is_empty() {
                        break;
                    }
                    if turns.take_within(&wake, every).await.is_err() {
                        return;
                    }
                    // Each look is seen through, a stop or not, so what went to its host is in the record too.
                    let looking = {
                        let (inner, run, attempt, left) =
                            (inner.clone(), run.clone(), attempt.clone(), left.clone());
                        async move { inner.merge_turn(&run, &attempt, &left).await }
                    };
                    let background = &inner.listening.background;
                    let looking =
                        background.finish("Ship.mergeTurn", &inner.listening.scope, looking);
                    let looked =
                        turns.round(async { Ok::<_, Failed>(looking.join().await.done()) });
                    match looked.await.ok().flatten() {
                        Some(Ok(Turn::Left(next))) => left = next,
                        Some(Ok(Turn::Over)) => break,
                        Some(Ok(Turn::Gone)) => {
                            inner.forgets(&run, &waiting);
                            return;
                        }
                        None => return,
                        Some(Err(_)) if inner.cut().is_err() => return,
                        Some(Err(error)) => {
                            tracing::warn!(%error, "Could not wait to merge a Ship");
                            break;
                        }
                    }
                }
                inner.forgets(&run, &waiting);
                let ending = {
                    let inner = inner.clone();
                    async move {
                        let ending = async {
                            let ended = inner.ship_over(&run, &attempt, &over).await;
                            let Err(error) = ended else { return };
                            // What it waited for is done: its end is kept a moment later, or as Althar starts again.
                            tracing::warn!(%error, "Could not end a Ship that merged");
                            if let Err(error) = inner.ship_over(&run, &attempt, &over).await {
                                tracing::warn!(%error, "Could not end a Ship that merged, tried again");
                            }
                        };
                        inner.listening.locks.with_lock(&run.task, ending).await;
                    }
                };
                let background = &inner.listening.background;
                let ending = background.finish("Ship.over", &inner.listening.scope, ending);
                let ending = async { drop(ending.join().await) };
                turns.round(ending).await;
            },
        );
    }

    fn forgets(&self, run: &Run, waiting: &[String]) {
        self.ships.wakes().remove(&run.id);
        for url in waiting {
            let key = format!("{} {url}", run.id);
            self.ships.refused().remove(&key);
            self.ships.unseen().remove(&key);
        }
    }

    /// One look at what a Ship waits to merge: what is left to wait for.
    async fn merge_turn(
        self: &Arc<Self>,
        run: &Run,
        attempt: &Attempt,
        left: &[String],
    ) -> Result<Turn, Failed> {
        let looking = async {
            let (its, id) = (run.clone(), attempt.id.clone());
            let still = self.listening.read(move |connection| {
                let state = attempt_state(connection, &id)?;
                Ok(state.as_deref() == Some("running") && its.is_going(connection)?)
            });
            if !still.await? {
                return Ok(Turn::Gone);
            }
            if !self.goes_as_far(run, &["merge"]).await? {
                self.not_merged_now(run).await?;
                return Ok(Turn::Over);
            }
            let heads = self.merge_heads(run, left).await?;
            let mut next = Vec::new();
            for url in left {
                match self.merges_one(run, (url, &heads), true).await? {
                    Going::Rerouted => {
                        self.not_merged_now(run).await?;
                        return Ok(Turn::Over);
                    }
                    Going::Waits => next.push(url.clone()),
                    Going::Done => {}
                }
            }
            if next.len() != left.len() {
                self.waits_on(run, &next).await?;
            }
            Ok(Turn::Left(next))
        };
        self.listening.locks.with_lock(&run.task, looking).await
    }
}
