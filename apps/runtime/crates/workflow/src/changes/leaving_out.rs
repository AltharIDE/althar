//! The commits after a merged task's last pull requests, in none yet, which the person leaves out (`leaveOut`,
//! packages/runtime/src/workflow/changes/shipping.ts, and packages/runtime/src/workflow/tasks/tasks.ts).

use std::path::PathBuf;
use std::sync::Arc;

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::ledger::Table;
use althar_record::rusqlite::Connection;
use althar_record::{Cause, Fact, Writing, fields};
use althar_rt_place::going::Going;
use althar_rt_read::standing::LEFT_OUT;
use althar_rt_read::thread::course;
use althar_rt_read::thread::held::{Held, HeldSessions};
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::heard::line;
use super::publishing::After;
use super::settling::counted;
use super::turns::Listening;
use super::{Changes, Inner};
use crate::course::letting_go::release_holds;
use crate::failed::Failed;

/// The turns under way, as a task's course asks: nothing more of its sessions says whether its work may be left out.
struct AtTurn(Arc<dyn Going>);

impl HeldSessions for AtTurn {
    fn on(&self, thread_id: &str) -> Option<Held> {
        self.0.at_turn(thread_id).then(|| Held {
            turn_running: true,
            ..Held::default()
        })
    }

    fn handing_over(&self, _: &str) -> Option<LeadChoice> {
        None
    }
}

/// What is marked in git as left out: where, by which ref, and what that was before.
type Marked = (PathBuf, String, Option<String>);

/// The task they are left out of.
struct Of {
    project_id: String,
    thread_id: String,
    is_open: bool,
}

fn of(connection: &Connection, task_id: &str) -> Result<Of, ReadError> {
    let found = first(
        connection,
        "SELECT k.project_id, t.id AS thread_id, k.state = 'open' FROM tasks k
            JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1",
        [task_id],
        |row| {
            Ok(Of {
                project_id: row.get(0)?,
                thread_id: row.get(1)?,
                is_open: row.get(2)?,
            })
        },
    )?;
    found.ok_or_else(|| gone(task_id))
}

fn gone(task_id: &str) -> ReadError {
    ReadError::NotFound {
        kind: "task",
        id: task_id.to_owned(),
    }
}

impl Changes {
    /// The person abandons a merged task, and so leaves out the commits after its last pull requests that are in none yet.
    /// `cause` is the command it is recorded with; all else it writes is caused by what is being answered, which may be another,
    /// as a card of the coordinator's.
    pub async fn leave_out(&self, cause: Cause, task_id: String) -> Result<(), Failed> {
        const NAME: &str = "Changes.leaveOut";
        let leaving = move |of: Arc<Inner>, task_id: String| async move {
            of.listening.leave_out(&task_id, &cause).await
        };
        match Cause::answered() {
            Some(answered) => self.asked(answered, NAME, task_id, leaving).await,
            None => self.in_turn(NAME, task_id, leaving).await,
        }
    }
}

impl Listening {
    /// Where each worktree is now is kept, so they are history and only what is committed after counts again (ADR-034). They
    /// stay on its branch, in its worktree, as abandoning keeps them. Then it settles as a merge does: done, its settled time
    /// kept where it was done already. Whether there is anything to leave out, and whether an open task's pull requests all
    /// merged, are git's and its host's to say: they are read again as it is pressed.
    async fn leave_out(&self, task_id: &str, cause: &Cause) -> Result<(), Failed> {
        let (task, turns) = (task_id.to_owned(), AtTurn(self.going.clone()));
        let stands = self
            .read(move |connection| course(connection, &task, &turns)?.ok_or_else(|| gone(&task)));
        if !stands.await?.actions(true, true).contains(&"leaveOut") {
            return Ok(());
        }
        let after = self.unshipped_of(task_id).await?;
        if after.is_empty() {
            return Ok(());
        }
        let task = task_id.to_owned();
        let of = self.read(move |connection| of(connection, &task)).await?;
        // Open, it is merged only where every repository of it is, as settling it asks: else abandoning it is abandoning, not
        // this, and what waits for Ship waits on.
        if of.is_open {
            let (left, some_merged) = self.left_of(task_id).await?;
            if !some_merged || !left.is_after_alone() {
                return Ok(());
            }
        }
        let mut marked = Vec::new();
        let kept = self.keeps_left_out((task_id, &of), cause, (&after, &mut marked));
        if let Err(error) = kept.await {
            self.unmarks(marked).await;
            return Err(error);
        }
        if of.is_open {
            return self.settle_as(task_id, None, &cause.actor_id).await;
        }
        // Done already, it settles again without them: what its lead did since stops.
        let going = self.going.clone();
        going
            .task_settled(of.project_id, task_id.to_owned(), false)
            .await;
        Ok(())
    }

    /// Keeps where each worktree is now, in git and then in the record, what was marked in git said in `marked` as it is.
    async fn keeps_left_out(
        &self,
        (task_id, of): (&str, &Of),
        cause: &Cause,
        (after, marked): (&[After], &mut Vec<Marked>),
    ) -> Result<(), Failed> {
        let commits = after.iter().map(|one| one.commits.len()).sum();
        let mut left = Vec::new();
        for one in after {
            let folder = one.folder_id.clone();
            let named = "SELECT b.display_name, w.branch, w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
                WHERE w.id = ?1";
            let worktree = self.read(move |connection| {
                first(connection, named, [folder], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
            });
            let worktree: Option<(String, String, String)> = worktree.await?;
            let Some((repository, branch, path)) = worktree else {
                continue;
            };
            let kept = format!("{LEFT_OUT}{}", one.folder_id);
            let path = PathBuf::from(path);
            let at = self.git.commit_of(&path, "HEAD").await?;
            let before = self.git.commit_of(&path, &kept).await.ok();
            marked.push((path.clone(), kept.clone(), before));
            self.git.git(&path, ["update-ref", &kept, &at]).await?;
            left.push(fields! {
                "repository" => repository,
                "branch" => branch,
                "at" => at,
                "commits" => one.commits.len() as f64,
            });
        }
        let (task, instance, said) = (task_id.to_owned(), self.instance.clone(), cause.clone());
        let at = At::of(&of.project_id, &of.thread_id);
        let leaving = move |writing: &Writing<'_>| {
            // What waited for Ship is left out with the rest: it stays on the branch, and nothing holds it.
            release_holds(writing, &instance, &task, None)?;
            let revision = writing.read(|connection| {
                let revision = "SELECT revision FROM tasks WHERE id = ?1";
                let revision = first(connection, revision, [&task], |row| row.get::<_, i64>(0))?;
                revision.ok_or_else(|| ActError::from(gone(&task)))
            })?;
            writing.record(&Fact {
                project_id: Some(&at.project_id),
                aggregate_type: AggregateType::Task,
                aggregate_id: &task,
                revision: writing.bump(Table::Tasks, &task, revision)?,
                kind: "task.left_out",
                payload: fields! { "left" => Json::List(left) },
                actor_id: &said.actor_id,
                command_id: said.command_id.as_deref(),
            })?;
            let said = format!("Abandoned {}.", counted(commits, "commit"));
            add_item(writing, &at, &line(said))?;
            touch_card(writing, &task)
        };
        Ok(self.ledger.write(None, leaving).await?)
    }

    /// Marked in git, what the record doesn't say is left out would read as left out all the same, and pressing it again would
    /// find nothing to leave out: the marks go back as they were.
    async fn unmarks(&self, marked: Vec<Marked>) {
        for (path, kept, before) in marked {
            let back = match &before {
                Some(before) => vec!["update-ref", &kept, before],
                None => vec!["update-ref", "-d", &kept],
            };
            if let Err(error) = self.git.git(&path, back).await {
                tracing::warn!(%error, "Could not take back what was marked as left out");
            }
        }
    }
}
