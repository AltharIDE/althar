//! A sweep of a project's merge lines (`tickProject`, `tick`, packages/runtime/src/coordinator/mergeLine.ts): each looked at in
//! turn, what holds a slot brought up to date, and each step a press's word is there for taken.

use std::collections::{BTreeSet, HashMap};

use althar_kit::background::contained;
use althar_record::json::sha256_hex;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError};

use super::Line;
use super::card::{Stands, moving};
use super::entries::{Entry, entries_of, is_ready};
use super::look::{Look, Next};
use super::news::Wakes;
use super::notes::{Notes, note};
use super::reporting::is_held;
use super::words::{not_merged, row, stands, still_set};
use crate::errands::seen_in;
use crate::errands::taking::Now;
use crate::failed::Failed;
use crate::outward::lost;

/// What a sweep goes through: the merges to look at, in order, with those whose task's results have come; and the lines there
/// are.
struct Lines {
    entries: Vec<(Entry, bool)>,
    keys: Vec<String>,
}

fn lines_of(connection: &Connection, project_id: &str) -> Result<Lines, ReadError> {
    let mut entries = Vec::new();
    for entry in entries_of(connection, project_id)? {
        let ready = is_ready(connection, project_id, &entry)?;
        // An accepted merge is still read though a wait of its task's stopped being met.
        let merging =
            || Notes::of(connection, &entry.step()).map(|notes| notes.in_flight().is_some());
        if !entry.open || ready || merging()? {
            entries.push((entry, ready));
        }
    }
    let watched: Vec<String> = rows(
        connection,
        "SELECT DISTINCT subject_id FROM observations
            WHERE project_id = ?1 AND subject_type = 'merge_line' AND kind = 'landed'",
        [project_id],
        |row| row.get(0),
    )?;
    let mut keys: Vec<String> = Vec::new();
    let all = entries.iter().map(|(entry, _)| entry.line());
    for key in all.chain(watched).chain(moving(connection, project_id)?) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(Lines { entries, keys })
}

/// A branch's line as a sweep goes through it.
#[derive(Default)]
struct Going {
    stands: HashMap<String, Stands>,
    default_branch: Option<String>,
    /// One ahead holds the slot.
    held: bool,
}

impl Line {
    /// Sweeps every project with a merge waiting, or one landed lately.
    pub(super) async fn tick(&self) {
        let projects = self.read(|connection| {
            rows(
                connection,
                "SELECT DISTINCT project_id AS id FROM errand_steps WHERE state = 'waiting'
                    UNION SELECT DISTINCT project_id AS id FROM observations WHERE subject_type = 'merge_line' AND kind = 'landed'",
                [],
                |row| row.get::<_, String>(0),
            )
        });
        let projects = match projects.await {
            Ok(projects) => projects,
            Err(error) => {
                tracing::warn!(place = "MergeLine.tick", %error, "Could not read the merge lines");
                return;
            }
        };
        for project_id in projects {
            let sweeping = contained(Box::pin(self.sweep(&project_id)));
            if let Some(Err(error)) = self.locks.with_lock(&project_id, sweeping).await {
                tracing::warn!(place = "MergeLine.tick", %error, "Could not go through a project’s merge lines");
            }
        }
    }

    async fn sweep(&self, project_id: &str) -> Result<(), Failed> {
        let news = self
            .errands
            .task_news(project_id, self.hears.hears())
            .await?;
        let mut wakes = Wakes::default();
        for (thread_id, body) in news.wakes {
            wakes.push(&thread_id, body);
        }
        self.bind_task_merges(project_id).await?;
        let project = project_id.to_owned();
        let read = self.read(move |connection| lines_of(connection, &project));
        let Lines { entries, keys } = read.await?;
        for key in keys {
            if let Err(error) = self.red_watch(project_id, &key, &mut wakes).await {
                tracing::warn!(%error, "Could not read a merged branch’s checks");
            }
            let mut going = Going::default();
            let here: Vec<&(Entry, bool)> = entries
                .iter()
                .filter(|(entry, _)| entry.line() == key)
                .collect();
            for (entry, ready) in &here {
                let one = Box::pin(self.go(
                    (project_id, &entries),
                    (entry, *ready),
                    &mut going,
                    &mut wakes,
                ));
                // One that can't be read keeps its place, and the slot where it held it.
                if let Err(error) = one.await {
                    tracing::warn!(%error, number = %entry.request.number, "Could not go on with a merge");
                    going.held = true;
                }
            }
            let here = here.into_iter().map(|(entry, _)| entry.clone()).collect();
            self.show_card((project_id, &key), here, going.stands, going.default_branch)
                .await;
        }
        let ready: BTreeSet<String> = news.ready.into_iter().collect();
        let hears = self.hears.hears();
        let mut wake = |thread: &str, said: String| wakes.push(thread, said);
        let watching =
            self.projects
                .watch_releases(project_id, &self.errands, (&ready, hears), &mut wake);
        watching.await?;
        self.projects.settle_held(project_id, &self.errands).await?;
        self.tell(wakes).await;
        Ok(())
    }

    /// One merge of a line's, in its turn.
    async fn go(
        &self,
        (project_id, all): (&str, &[(Entry, bool)]),
        (entry, ready): (&Entry, bool),
        going: &mut Going,
        wakes: &mut Wakes,
    ) -> Result<(), Failed> {
        // A press the person took back with Don't merge, kept as it was said: called off, nothing done for it.
        if entry.pressed && entry.open && self.is_left(entry).await? {
            return Ok(self.errands.call_off_for_them(&entry.errand_id).await?);
        }
        let notes = self.notes(entry).await?;
        let paused = !entry.open || !ready;
        let flight = notes.in_flight().filter(|_| paused).map(|note| note.row);
        if paused && flight.is_none() {
            let merged = notes
                .last("flight_settled")
                .is_some_and(|note| note.is("merged"));
            let (state, reason) = match merged {
                true => ("merged", None),
                false => (
                    "sent_back",
                    Some("On hold. It goes back in when you say.".to_owned()),
                ),
            };
            let stands = Stands {
                state,
                reason,
                title: None,
            };
            going.stands.insert(entry.errand_id.clone(), stands);
            return Ok(());
        }
        if going.held && flight.is_none() {
            // Not read while one ahead of it holds the slot: it waits its turn, which its card says.
            return self.stand_at(project_id, entry, "behind", None).await;
        }
        let line: Vec<Entry> = all.iter().map(|(entry, _)| entry.clone()).collect();
        let seen = self.look(project_id, entry, &line).await?;
        let queued = seen.ways.queue.is_some();
        going.default_branch = Some(seen.repository.default_branch.clone());
        let (state, reason) = row(&seen);
        let shown = Stands {
            state,
            reason,
            title: Some(seen.change.title.clone()),
        };
        going.stands.insert(entry.errand_id.clone(), shown);
        // Already in the host's hands, and to end or step out of line: taken out there first, and only then said not merged.
        if seen.next == Next::Withdraw {
            return self
                .withdraw((project_id, entry), &seen, paused, going)
                .await;
        }
        // Pausing an errand cannot undo a merge the host already accepted. That is read until its end, even behind an earlier row,
        // but the pause is kept and no new step taken on its behalf.
        if let Some(flight) = flight {
            if seen.next == Next::Settle {
                let said =
                    fields! { "reason" => seen.why.as_str(), "merged" => seen.now == Now::Done };
                let id = format!("settled:{flight}");
                self.note(project_id, entry.step(), "flight_settled", id, said)
                    .await?;
            } else if self.notes(entry).await?.in_flight().is_some() {
                going.held |= !queued;
            }
            return Ok(());
        }
        // Noted as it changes: red at a head, back in once green, and red again on a rerun that fails.
        let out = matches!(
            seen.next,
            Next::Red { .. } | Next::Held | Next::Conflict | Next::Stuck { .. }
        );
        let standing = if out { "out" } else { "in" };
        if notes.last("standing").and_then(|note| note.text("state")) != Some(standing) {
            let head = seen.head().unwrap_or("null");
            let id = format!("{standing}:{head}:{}", self.timestamp());
            let said = fields! { "state" => standing };
            self.note(project_id, entry.step(), "standing", id, said)
                .await?;
        }
        // Where it stands, as a word its task's card says plainly: noted as it changes, so the card reads it.
        let why = not_merged(&seen, &entry.branch);
        let word = stands(&seen, entry.request.now);
        self.stand_at(project_id, entry, word, why.clone()).await?;
        // Pressed, what would step it out of line sends it back to the person instead, saying why: their next press puts it back.
        // One Althar tries again itself waits on, and one that ended says so as its step is taken.
        if let Some(why) = why.filter(|_| entry.pressed && out) {
            return self.send_back(project_id, entry, &why).await;
        }
        match seen.next {
            Next::Settle => {
                let said = seen.answer.as_deref().unwrap_or(seen.said()).to_owned();
                if seen.now == Now::Done {
                    going.held = !queued;
                } else if seen.change.auto_merge == Some(false) && !queued {
                    // Its host says it won't merge it any more: a press since may ask it to again.
                    self.errands.let_go(project_id, &entry.target).await?;
                }
                self.take(project_id, entry, &said, wakes).await?;
            }
            Next::Red { .. } | Next::Conflict | Next::Stuck { .. } => {
                self.say_stopped(project_id, entry, &seen, wakes).await?;
            }
            Next::Held | Next::Withdraw => {}
            Next::Update => {
                going.held = true;
                self.bring_up(project_id, entry, &seen).await?;
            }
            Next::Merge | Next::Auto | Next::Enqueue => {
                going.held = !queued;
                let said = format!("{} is {}.", seen.name, seen.why);
                self.take(project_id, entry, &said, wakes).await?;
            }
            Next::Behind | Next::Wait(_) => going.held = !queued,
        }
        Ok(())
    }

    /// Has its host let go of one that is to end or step out of line, and only then says it wasn't merged. Where the host didn't
    /// answer it is asked again next time; where it won't let go, that is said.
    async fn withdraw(
        &self,
        (project_id, entry): (&str, &Entry),
        seen: &Look,
        paused: bool,
        going: &mut Going,
    ) -> Result<(), Failed> {
        let queued = seen.ways.queue.is_some();
        let word = stands(seen, entry.request.now);
        self.stand_at(project_id, entry, word, None).await?;
        let out = seen.host.leave_queue(&seen.repository, &seen.change).await;
        if let Err(failed) = &out
            && lost(failed)
        {
            tracing::info!(%failed, number = %entry.request.number, "Could not take a merge out of its host’s hands yet");
            going.held |= !queued;
            return Ok(());
        }
        let still = !out.is_ok_and(|out| !is_held(&out));
        let why = match still {
            true => still_set(&seen.why, host_name(seen.host.as_ref())),
            false => seen.why.clone(),
        };
        let shown = Stands {
            state: if still { "queued" } else { "sent_back" },
            reason: Some(why.clone()),
            title: Some(seen.change.title.clone()),
        };
        going.stands.insert(entry.errand_id.clone(), shown);
        let pressed = entry.pressed && !paused;
        // An agent's goes on being read, and asked for, until its host lets go; a press goes back to the person.
        if still && !pressed {
            going.held |= !queued;
            return self
                .stand_at(project_id, entry, "withdraw", Some(why))
                .await;
        }
        let head = seen.head().unwrap_or("null");
        let id = format!("withdrawn:{head}:{}", self.timestamp());
        let said = fields! { "reason" => seen.why.as_str(), "merged" => false };
        self.note(project_id, entry.step(), "flight_settled", id, said)
            .await?;
        if !still {
            self.errands.let_go(project_id, &entry.target).await?;
        }
        if pressed {
            return self.send_back(project_id, entry, &why).await;
        }
        // What it ends for is read again now nothing is in flight, and said as any other's is.
        self.poke.offer(());
        Ok(())
    }

    /// A step that can be taken: a press's by Althar, now; an agent's by its thread's turn, told so again each hour it isn't
    /// taken.
    async fn take(
        &self,
        project_id: &str,
        entry: &Entry,
        why: &str,
        wakes: &mut Wakes,
    ) -> Result<(), Failed> {
        if entry.pressed {
            return self.step(project_id, entry).await;
        }
        if !self.hears.hears() {
            return Ok(());
        }
        let hour = self.now() / 3_600_000;
        let id = format!("woken:{}:{hour}", &sha256_hex(why)[..16]);
        if self
            .note(project_id, entry.step(), "woken", id, fields! {})
            .await?
        {
            let (errand, step) = (&entry.errand_id, &entry.step_key);
            wakes.push(
                &entry.thread_id,
                format!("- Errand {errand}, step {step}: {why} Take it now: merge_pull_request with errand \"{errand}\" and step \"{step}\"."),
            );
        }
        Ok(())
    }

    /// Notes where a step stands, as it changes, and tells its task's card to read it again: the card's words come from it, and
    /// nothing else need change on the task when only this does. With why it can't go on, where it can't.
    async fn stand_at(
        &self,
        project_id: &str,
        entry: &Entry,
        state: &'static str,
        why: Option<String>,
    ) -> Result<(), Failed> {
        let of = (project_id, entry.step());
        self.stand(of, entry.task_id.clone(), state, (why, None))
            .await
    }

    /// The same of a step known by its notes alone, and with which pull request that is said of, where the step names only its
    /// task.
    pub(super) async fn stand(
        &self,
        (project_id, step): (&str, String),
        task_id: Option<String>,
        state: &'static str,
        (why, url): (Option<String>, Option<String>),
    ) -> Result<(), Failed> {
        let project = project_id.to_owned();
        let standing = move |writing: &Writing<'_>| {
            let notes = seen_in(writing, |connection| Notes::of(connection, &step))?;
            let same = notes.last("stands").is_some_and(|last| {
                last.text("state") == Some(state)
                    && last.text("why") == why.as_deref()
                    && last.text("url") == url.as_deref()
            });
            if same {
                return Ok(());
            }
            let id = format!("stands:{state}:{}", writing.timestamp()?);
            let said = fields! { "state" => state, "why" if why, "url" if url };
            note(writing, (&project, &step), "stands", &id, said)?;
            match task_id {
                Some(task_id) => touch_task(writing, &task_id),
                None => Ok::<_, ActError>(()),
            }
        };
        Ok(self.ledger.write(None, standing).await?)
    }
}
