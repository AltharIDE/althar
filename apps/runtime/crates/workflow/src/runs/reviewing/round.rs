//! A round's copy, thread and session (`reviewRound`, packages/runtime/src/workflow/runs/runs.ts): its reviewer reads the work
//! as it stands, on the account picked, where one was.

use std::path::Path;

use althar_domain::kinds;
use althar_kit::js::slice_to;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set};
use althar_rt_place::worktrees::review_copy::{
    evidence_folder_of, review_copy_of, snapshot_for_review,
};
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::evidence::for_review;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::super::admission::Attempt;
use super::super::capacity::{About, out_said};
use super::super::letting_go::round_start;
use super::super::record::{Planned, Run};
use super::super::service::Inner;
use super::super::stuck_info::StepKind;
use super::super::worktrees::{Tree, worktrees_of};

/// A round of review about to start.
#[derive(Clone, Debug)]
pub(in crate::runs) struct Round {
    pub round: i64,
    /// What the lead said as it settled the round before.
    pub settled: Option<String>,
    /// Who reads it, on what.
    pub step: Planned,
    pub account_id: Option<String>,
}

/// Where a round reads, as its run has it.
struct Reading {
    trees: Vec<Tree>,
    /// What the round before read, in the first of them.
    before: Option<String>,
    ships: bool,
}

impl Reading {
    fn of(
        connection: &Connection,
        device_id: &str,
        run: &Run,
        round: i64,
    ) -> Result<Self, ReadError> {
        let only = run.reviews_only(connection)?;
        let mut trees = worktrees_of(connection, device_id, &run.task)?;
        trees.retain(|tree| only.as_ref().is_none_or(|only| only.contains(&tree.id)));
        // A check after the first round reads only the fixes: from what the round before read, in the first repository.
        let before: Option<Option<String>> = match trees.first().filter(|_| round > 0) {
            None => None,
            Some(tree) => first(
                connection,
                "SELECT s.commit_sha FROM folder_snapshots s JOIN node_attempts a ON a.id = s.node_attempt_id
                  JOIN nodes n ON n.id = a.node_id
                  WHERE n.execution_id = ?1 AND n.node_key = 'review' AND s.folder_id = ?2
                  ORDER BY s.taken_at DESC, s.rowid DESC LIMIT 1",
                [&run.execution, &tree.id],
                |row| row.get(0),
            )?,
        };
        Ok(Self {
            trees,
            before: before.flatten(),
            ships: run.steps()?.ships,
        })
    }
}

/// The thread the task's reviews run in.
pub(in crate::runs) fn review_thread(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<String>, ReadError> {
    let thread =
        "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'step' AND node_key = 'review'";
    first(connection, thread, [task_id], |row| row.get(0))
}

/// The same, made where its first review starts.
fn thread_of(writing: &Writing<'_>, run: &Run) -> Result<String, ActError> {
    let there =
        writing.read(|connection| review_thread(connection, &run.task).map_err(ActError::from));
    if let Some(thread) = there? {
        return Ok(thread);
    }
    let id = writing.id::<kinds::Thread>()?;
    writing.insert(&set!("threads";
        "id" => id.clone(),
        "project_id" => run.project.clone(),
        "kind" => "step".to_owned(),
        "task_id" => run.task.clone(),
        "execution_id" => run.execution.clone(),
        "node_key" => StepKind::Review.as_str().to_owned(),
        "created_at" => writing.timestamp()?,
    ))?;
    Ok(id)
}

/// What the lead said last as it ended this step.
pub(in crate::runs) fn last_summary(
    connection: &Connection,
    run: &Run,
    step: StepKind,
) -> Result<Option<String>, ReadError> {
    let last = "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result' AND step = ?2
      ORDER BY sequence DESC LIMIT 1";
    let of = [run.thread.as_str(), step.as_str()];
    let last: Option<String> = first(connection, last, of, |row| row.get(0))?;
    let last = last.and_then(|content| Json::parse(&content).ok());
    Ok(last.and_then(|last| last.text_of("summary").map(str::to_owned)))
}

/// What a reviewer is told of a round of work after the plan: what the lead did, and how to see what changed since it started.
fn more_to_review(summary: &str, trees: &[Tree], start: &Json) -> String {
    let heads = start.get("heads");
    let from = trees.iter().filter_map(|tree| {
        let head = heads?.text_of(&tree.path)?;
        (!head.is_empty()).then(|| (tree.name.as_str(), slice_to(head, 12)))
    });
    let how = match from.collect::<Vec<_>>().as_slice() {
        [(_, head)] => format!("with `git diff {head}` in your copy"),
        many => {
            let each = many.iter();
            each.map(|(name, head)| format!("\n- {name}: `git diff {head}`"))
                .collect()
        }
    };
    format!(
        "More to review. The task's earlier work was reviewed before; since then the person asked the lead for more, and it did it:\n\n{summary}\n\nReview what changed since, {how}. Look at the earlier work only where the new work touches it."
    )
}

/// What a reviewer checking the fixes is told: what the lead said of them, how to see them, and what it showed since.
fn check_of_fixes(settled: &str, before: Option<&str>, shown: &str) -> String {
    let changed = before.map(|before| {
        let before = slice_to(before, 12);
        format!("; what the fixes changed is `git diff {before}` in it")
    });
    let shown = match shown {
        "" => String::new(),
        shown => format!("\n\nAs it stands now, in place of what you were told before:\n\n{shown}"),
    };
    format!(
        "A check of the fixes, not another review. The lead settled your findings:\n\n{settled}\n\nYour copy now holds the settled work{}. Read only the fixes, against your findings, and say whether each is settled: pass where they all are. Reopen only a finding a fix didn't settle, saying which and why, and don't raise again what the lead set aside unless you have new evidence. Don't review the rest of the change again.{shown}",
        changed.unwrap_or_default()
    )
}

/// How a round's reviewer is there.
enum Kept {
    /// The session it goes on in.
    Live(String),
    /// None: one starts, on this account where one is picked.
    Afresh(Option<String>),
}

/// What a round's reviewer is told beside its brief.
struct Told {
    /// What its command says it is of, besides the round.
    of: Option<&'static str>,
    body: String,
}

impl Inner {
    pub(super) async fn review_round(
        &self,
        run: &Run,
        attempt: &Attempt,
        on: Round,
    ) -> Result<(), SessionError> {
        let round = on.round;
        let (its, device) = (run.clone(), self.instance.device_id.clone());
        let reading = self.read(move |connection| Reading::of(connection, &device, &its, round));
        let reading = reading.await?;
        self.copies(run, attempt, &reading, round).await?;
        let its = run.clone();
        let thread = self.write(move |writing| thread_of(writing, &its)).await?;
        let kept = self.kept_on(run, &thread, &on).await?;
        let live = matches!(kept, Kept::Live(_));
        // One that starts is told what the round reads with its brief: told once it runs, its first turn could go without.
        if let Some(told) = self.told(run, &reading, &on, live).await? {
            let mut payload = fields! { "threadId" => &thread, "round" => round };
            if let Some(of) = told.of {
                payload.set_before(of, run.id.as_str(), &[]);
            }
            let envelope = self.sends_by(payload).await?;
            let mut message = Message::of(envelope, &thread, &told.body);
            message.quiet = true;
            self.sessions.send(message).await?;
        }
        let session = match kept {
            Kept::Live(session) => session,
            Kept::Afresh(account_id) => {
                let asked = Asked {
                    thread_id: thread.clone(),
                    agent_id: on.step.agent_id.clone(),
                    model: on.step.model.clone(),
                    effort: on.step.effort.clone(),
                    account_id,
                };
                let started = self.sessions.start(asked).await;
                started.map_err(|not| not.error)?
            }
        };
        self.begins(run, &attempt.id, (&session, &thread), false)
            .await?;
        // A session just started looks at its brief by itself, and one in its turn has been told: a wake kept past that turn
        // would have it go on where a usage limit ended it, whatever became of the review since.
        let in_turn = self.sessions.summary(&thread);
        if live && in_turn.is_some_and(|on| on.turn_started_at.is_none()) {
            self.sessions.wake(&thread);
        }
        Ok(self.touched(run).await?)
    }

    /// The round reads a copy of the work as it stands now, in each repository, and the record keeps which code that was
    /// (ADR-008).
    async fn copies(
        &self,
        run: &Run,
        attempt: &Attempt,
        reading: &Reading,
        round: i64,
    ) -> Result<(), ActError> {
        let mut commits = fields! {};
        for tree in &reading.trees {
            let read = snapshot_for_review(&self.git, Path::new(&tree.path), round);
            let read = read.await.map_err(ReadError::Git)?;
            commits.set_before(&tree.id, read.commit.clone(), &[]);
            let (project, folder, attempt) =
                (run.project.clone(), tree.id.clone(), attempt.id.clone());
            let keeps = self.write(move |writing| {
                writing.insert(&set!("folder_snapshots";
                    "id" => writing.id::<kinds::FolderSnapshot>()?,
                    "project_id" => project,
                    "folder_id" => folder,
                    "node_attempt_id" => attempt,
                    "commit_sha" => read.commit,
                    "tree_sha" => read.tree,
                    "reason" => "node_started".to_owned(),
                    "taken_at" => writing.timestamp()?,
                ))?;
                Ok(())
            });
            keeps.await?;
        }
        if !reading.ships {
            return Ok(());
        }
        let its = run.clone();
        self.write(move |writing| its.sets(writing, "$.ships.snapshots", &commits))
            .await
    }

    /// The reviewer still there from the round before, where this one can go on with it: on the agent, the account and the model
    /// the round is for, with usage left. Else it is stopped, and the round starts afresh.
    async fn kept_on(&self, run: &Run, thread: &str, on: &Round) -> Result<Kept, ActError> {
        // One being stopped isn't carried on with.
        let live = self.sessions.on(thread);
        let Some(live) = live.filter(|live| !live.summary().stopping) else {
            return Ok(Kept::Afresh(on.account_id.clone()));
        };
        let (agent, account) = (live.agent.id.as_str(), live.account.id.as_str());
        let limits = self.limits();
        // Handed to another agent or account, or its account out of usage, the round starts on another account where it is. Its
        // agent turned off since counts as spent: the round starts where its work goes now.
        let picked = on.account_id.as_deref();
        let elsewhere = agent != on.step.agent_id || picked.is_some_and(|picked| picked != account);
        // On a worker it reads the copy made there as it started, which has none of the work since: it starts afresh, in one that does.
        if elsewhere
            || live.summary().on_worker
            || limits.out_account(account).await?.is_some()
            || limits.agent_off(agent).await?
        {
            self.stops(thread).await;
            return Ok(Kept::Afresh(on.account_id.clone()));
        }
        // A new round, as any new step: its account nearly out for the model, it goes on another of the agent's with room.
        let model = match &on.step.model {
            Some(model) => Some(model.clone()),
            None => self.model_of(&live.session_id).await?,
        };
        let now = (agent, account, model.as_deref());
        let roomier = self.roomier_account(run, StepKind::Review, now, thread);
        if let Some((roomier, said)) = roomier.await? {
            self.stops(thread).await;
            self.say(run, out_said(said, About::Limit, false)).await?;
            return Ok(Kept::Afresh(on.account_id.clone().or(Some(roomier))));
        }
        // Kept, the reviewer is on the model its step names; one that won't move starts afresh.
        let model = on.step.model.as_deref();
        if self.on_model(thread, &live.session_id, model).await? {
            return Ok(Kept::Live(live.session_id.clone()));
        }
        self.stops(thread).await;
        Ok(Kept::Afresh(on.account_id.clone()))
    }

    /// What the round's reviewer is told beside its brief; nothing where it starts afresh on a plan's first round, as its brief
    /// says it all.
    async fn told(
        &self,
        run: &Run,
        reading: &Reading,
        on: &Round,
        live: bool,
    ) -> Result<Option<Told>, ActError> {
        let round = on.round;
        // A Ship's review reads what came after the last review: one pass over every tweak since.
        if round == 0 && reading.ships {
            return Ok(Some(Told {
                of: Some("ships"),
                body: self.changes.ship_to_review(run).await?,
            }));
        }
        // A round of work after the plan is reviewed for what it changed since it started (ADR-034); the round a quick task was
        // made a change in, for all of it, as nothing of it was reviewed before.
        if round == 0 && !run.steps()?.publishes {
            let its = run.clone();
            let since = self.read(move |connection| {
                let start = round_start(connection, &its)?;
                let last = last_summary(connection, &its, StepKind::Implement)?;
                Ok(start.map(|(_, start)| (start, last.unwrap_or_default())))
            });
            if let Some((start, summary)) = since.await? {
                return Ok(Some(Told {
                    of: Some("since"),
                    body: more_to_review(&summary, &reading.trees, &start),
                }));
            }
        }
        if !live && round == 0 {
            return Ok(None);
        }
        // A reviewer carrying on has the brief it started with: the lead's evidence as it stands now, written out again, goes with
        // the round.
        let shown = match reading.trees.first().filter(|_| live) {
            Some(tree) => self.shown(run, tree).await,
            None => String::new(),
        };
        let settled = on.settled.as_deref().unwrap_or_default();
        Ok(Some(Told {
            of: None,
            body: check_of_fixes(settled, reading.before.as_deref(), &shown),
        }))
    }

    async fn shown(&self, run: &Run, tree: &Tree) -> String {
        let folder = evidence_folder_of(&review_copy_of(Path::new(&tree.path)));
        let folder = folder.to_string_lossy();
        let given = for_review::given(&self.reads, &self.artifacts, &run.thread, (&folder, false));
        given.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not hand a reviewer the lead’s evidence again");
            String::new()
        })
    }
}
