//! The brief a session starts from (packages/runtime/src/sessions/briefs; ADR-005): for a task, the task, where its
//! worktree stands (the plan, and the change so far), and the thread; for the coordinator, its role, the project, and the
//! thread. Each is read of the store at once, then of git, then said.

pub mod asked_since;
pub mod compact;
mod coordinator;
mod helper;
mod lead;
pub mod news;
pub mod opening;
pub mod parts;
mod quick;
pub mod record;
mod reviewer;

use std::path::Path;
use std::sync::Arc;

use althar_agents::paths::{dirname, join};
use althar_agents::system::System;
use althar_git::Git;
use althar_record::rusqlite::{Connection, params};
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::repository_instructions::{Copied, Instructions, read, section, told};
use althar_rt_place::reviewing::{Reviewed, Trust, review_of};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, Lane, ReadError, Reads};
use althar_wire::generated::WorksIn;
use futures_util::future::BoxFuture;
use futures_util::{FutureExt, StreamExt, stream};

use self::coordinator::coordinator_role;
use self::helper::helper_brief;
use self::lead::{Kind, kind_of};
use self::news::ModelNames;
use self::parts::{PROMPT_BUDGET, thread_so_far};
use self::quick::{artifact_brief, aside_brief, chat_brief};
use self::record::conversation::{HANDED_OVER, Recent};
use self::record::open_tasks::open_tasks_words;
use self::record::{Of, TOOK_OVER, kept};
use crate::state::thread::{
    CoordinatorThread, RepositoryCopy, TaskThread, ThreadContext, Toward, Why,
};

/// How many of the coordinator's copies are read at once.
const COPIES_AT_ONCE: usize = 4;

/// What a brief needs of the parts of the runtime beside it: which sessions work now, what the agents offer, and what only
/// another part may touch.
pub trait BriefNeeds: Send + Sync {
    /// Whether an agent is at work on a thread now.
    fn working(&self, thread_id: &str) -> bool;

    /// The agents by name and the models each offers, or why they can't be read.
    fn models(&self) -> BoxFuture<'_, Result<ModelNames, String>>;

    /// A task's evidence for its reviewer (`evidenceForReview`): written to `folder`, made again each time, and said in
    /// words, with where each piece is; empty where it couldn't be. `away` where the reviewer may run on the task's
    /// worker, which can't open what is written here: each output is then said whole.
    fn evidence<'a>(
        &'a self,
        lead_thread_id: &'a str,
        folder: &'a str,
        away: bool,
    ) -> BoxFuture<'a, String>;

    /// Runs `reading` with one of the coordinator's copies kept from being made again meanwhile.
    fn while_held<'a>(
        &'a self,
        root: &'a Path,
        reading: BoxFuture<'a, Vec<Instructions>>,
    ) -> BoxFuture<'a, Vec<Instructions>>;
}

/// Where a worktree keeps what its lead throws away: prototypes, notes, screenshots.
pub(crate) fn scratch_of(worktree: &str) -> String {
    join(System::here(), &[worktree, ".althar", "scratch"])
}

/// Where a task's reviewer reads the lead's evidence, beside the copies it reads: from one of the copies.
fn evidence_folder_of(copy: &str) -> String {
    let system = System::here();
    join(system, &[&dirname(system, copy), ".evidence"])
}

/// Whether a task is an aside the person started that is one still, on Scratch: what its lead is briefed lightly for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AsideState {
    pub aside: bool,
    /// It was brought in from another tool.
    pub brought: bool,
    /// They have said nothing in it yet: started with +, its lead waits for their first words.
    pub unsaid: bool,
}

/// How a task stands as an aside.
pub fn aside_state(connection: &Connection, task_id: &str) -> Result<AsideState, ReadError> {
    let state = first(
        connection,
        "SELECT k.shelf IS 'scratch' AND (EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state != 'replaced'
          AND json_extract(p.parameters, '$.aside') = 1)
          -- Or a conversation brought in from another tool (Elsewhere.ts), an aside with no plan of its own.
          OR EXISTS (SELECT 1 FROM brought_in i WHERE i.task_id = k.id AND i.kind = 'conversation')) AS aside,
        EXISTS (SELECT 1 FROM brought_in i WHERE i.task_id = k.id AND i.kind = 'conversation') AS brought,
        (k.request IS NULL OR trim(k.request) = '') AND NOT EXISTS (SELECT 1 FROM user_inputs u
          JOIN threads t ON t.id = u.thread_id AND t.kind = 'task' WHERE t.task_id = k.id) AS unsaid
      FROM tasks k WHERE k.id = ?1",
        [task_id],
        |row| {
            let aside = row.get::<_, Option<bool>>(0)? == Some(true);
            Ok(AsideState {
                aside,
                brought: row.get::<_, Option<bool>>(1)? == Some(true),
                unsaid: aside && row.get::<_, Option<bool>>(2)? == Some(true),
            })
        },
    )?;
    Ok(state.unwrap_or_default())
}

/// The pull request a task reviews, where reviewing is all it does, and how far its code is trusted: a task with work of
/// its own reviews what it reviews beside that, as its brief says, and reads its own code as any lead does.
pub fn reviewing_of(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
) -> Result<Option<(Reviewed, Option<Trust>)>, ReadError> {
    let Some(review) = review_of(connection, task_id)? else {
        return Ok(None);
    };
    let own: Option<i64> = first(
        connection,
        "SELECT count(*) AS n FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write'
        AND state = 'ready'",
        params![task_id, device_id],
        |row| row.get(0),
    )?;
    if own.unwrap_or(0) > 0 {
        return Ok(None);
    }
    let trusted: Option<Option<String>> = first(
        connection,
        "SELECT trust FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'read'
      ORDER BY created_at LIMIT 1",
        params![task_id, device_id],
        |row| row.get(0),
    )?;
    let trust = match trusted.flatten().as_deref() {
        Some("safe") => Some(Trust::Safe),
        Some("full") => Some(Trust::Full),
        _ => None,
    };
    Ok(Some((review.reviewed, trust)))
}

/// The branch the project works toward in each of its repositories, none for the default (ADR-093).
fn project_towards(connection: &Connection, project_id: &str) -> Result<Vec<Toward>, ReadError> {
    rows(
        connection,
        "SELECT b.display_name AS name, b.work_toward AS toward, coalesce(b.default_base_ref, 'main') AS default_branch
      FROM repository_bindings b WHERE b.project_id = ?1 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
        [project_id],
        |row| {
            Ok(Toward {
                name: row.get(0)?,
                toward: row.get(1)?,
                default_branch: row.get(2)?,
            })
        },
    )
}

/// The briefs of a runtime's sessions.
#[derive(Clone)]
pub struct SessionBriefs {
    pub(crate) instance: Instance,
    reads: Reads,
    policies: Policies,
    git: Git,
    needs: Arc<dyn BriefNeeds>,
}

impl SessionBriefs {
    pub fn new(
        instance: Instance,
        reads: Reads,
        policies: Policies,
        git: Git,
        needs: Arc<dyn BriefNeeds>,
    ) -> Self {
        Self {
            instance,
            reads,
            policies,
            git,
            needs,
        }
    }

    /// One read, all of it of one moment: the person's words wait on the brief.
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.reads.run(Lane::Interactive, read).await
    }

    /// The brief a session starts from.
    pub async fn brief_for(&self, thread: &ThreadContext, why: &Why) -> Result<String, ReadError> {
        match thread {
            ThreadContext::Coordinator(thread) => match why {
                Why::Handover { .. } => self.handover_brief(thread).await,
                _ => self.coordinator_brief(thread).await,
            },
            ThreadContext::Reviewer(thread) => self.review_brief(thread).await,
            ThreadContext::Task(thread) => match (&thread.helper, &thread.review) {
                (Some(helper), _) => {
                    let thread_id = thread.thread_id.clone();
                    let so_far = self
                        .read(move |connection| thread_so_far(connection, &thread_id))
                        .await?;
                    Ok(helper_brief(thread, helper, so_far))
                }
                (None, Some(review)) => self.review_task_brief(thread, review).await,
                (None, None) => self.task_brief(thread, why).await,
            },
        }
    }

    /// A task's session's brief: an artifact's own chat's, a chat's with no project, an aside's, or a lead's whole one.
    pub(crate) async fn task_brief(
        &self,
        thread: &TaskThread,
        why: &Why,
    ) -> Result<String, ReadError> {
        self.task_brief_of(thread, why, true).await
    }

    /// The agents by name and the models each offers ([`BriefNeeds::models`]).
    pub(crate) async fn models(&self) -> Result<ModelNames, String> {
        self.needs.models().await
    }

    /// The whole brief of a lead whose aside became work, without its thread, which its session has.
    pub async fn work_brief(&self, thread: &TaskThread) -> Result<String, ReadError> {
        self.task_brief_of(thread, &Why::Start, false).await
    }

    async fn task_brief_of(
        &self,
        thread: &TaskThread,
        why: &Why,
        replayed: bool,
    ) -> Result<String, ReadError> {
        let (of, starting) = (thread.clone(), why.clone());
        let device_id = self.instance.device_id.clone();
        let kind = self
            .read(move |connection| kind_of(connection, &device_id, &of, &starting, replayed))
            .await?;
        Ok(match kind {
            Kind::Artifact(why, canvas, read) => {
                artifact_brief(thread, &why, canvas.as_ref(), read)
            }
            Kind::Chat(why, read) => chat_brief(thread, &why, read),
            Kind::Aside {
                why,
                errands,
                brought,
                read,
            } => aside_brief(thread, &why, &errands, brought, read),
            Kind::Lead(lead) => self.lead_brief(thread, why, *lead).await,
        })
    }

    /// The coordinator's brief as a session starts: its role, the record, and as much of the thread as a brief holds.
    async fn coordinator_brief(&self, thread: &CoordinatorThread) -> Result<String, ReadError> {
        let recent = Recent {
            budget: PROMPT_BUDGET,
            last: None,
            kinds: None,
        };
        self.coordinator_brief_of(thread, Some(recent), None).await
    }

    /// A fresh coordinator's brief after its agent lost the earlier session.
    pub async fn handover_brief(&self, thread: &CoordinatorThread) -> Result<String, ReadError> {
        self.coordinator_brief_of(thread, Some(HANDED_OVER), Some(TOOK_OVER))
            .await
    }

    /// Standing instructions and current records go alongside the agent's own summary on its next ordinary turn; none for a
    /// session that isn't told them again.
    pub async fn after_compaction(
        &self,
        thread: &ThreadContext,
    ) -> Result<Option<String>, ReadError> {
        if !thread.is_told_again() {
            return Ok(None);
        }
        let brief = match thread {
            ThreadContext::Reviewer(_) => return Ok(None),
            ThreadContext::Coordinator(thread) => {
                self.coordinator_brief_of(thread, None, None).await?
            }
            ThreadContext::Task(thread) => self.task_brief(thread, &Why::Compaction).await?,
        };
        Ok(Some(format!(
            "Current Althar records after compaction. Earlier conversation is available through \
            read_thread.\n\n{brief}"
        )))
    }

    /// What the project's repositories tell the agents that work in them, from the coordinator's copies.
    async fn instructions(&self, copies: &[RepositoryCopy]) -> Option<String> {
        let read = copies.iter().map(|copy| {
            let reading = async move {
                let root = Path::new(&copy.root);
                let copied = Copied {
                    name: copy.name.clone(),
                    root: root.to_owned(),
                    within: copy.within.clone(),
                };
                let reading = async move {
                    let read = tokio::task::spawn_blocking(move || read(&copied));
                    read.await.unwrap_or_default()
                };
                self.needs.while_held(root, Box::pin(reading)).await
            };
            reading.boxed()
        });
        // Each boxed, as the stream's futures borrow what it goes over.
        let read: Vec<BoxFuture<'_, Vec<Instructions>>> = read.collect();
        let files: Vec<Vec<Instructions>> =
            stream::iter(read).buffered(COPIES_AT_ONCE).collect().await;
        section(&told(&files.concat()))
    }

    /// The coordinator's role and the project's record, with conversation history when opening a fresh session, and what a
    /// session recovering a lost one is told first.
    async fn coordinator_brief_of(
        &self,
        thread: &CoordinatorThread,
        recent: Option<Recent>,
        recovery: Option<&str>,
    ) -> Result<String, ReadError> {
        let of = Of {
            project_id: thread.project_id.clone(),
            thread_id: thread.thread_id.clone(),
            recent,
        };
        let reading = async {
            let policy = self.policies.current(&of.project_id).await;
            let rules = policy.map(|policy| policy.rules);
            // Where the project starts its tasks (ADR-091); in a worktree where its rules can't be read.
            let works_in = rules
                .as_ref()
                .map_or(WorksIn::Worktree, |rules| rules.works_in());
            let instance = self.instance.clone();
            let read = self.read(move |connection| {
                let towards = project_towards(connection, &of.project_id).unwrap_or_default();
                Ok((towards, kept(connection, &instance, &of, rules)?))
            });
            Ok::<_, ReadError>((works_in, read.await?))
        };
        let (read, models, instructions) = tokio::join!(
            reading,
            self.needs.models(),
            self.instructions(&thread.repositories)
        );
        let (works_in, (towards, kept)) = read?;
        // Models are named by what each agent says of them, or by their ids where that can't be read.
        let models = models.unwrap_or_else(|error| {
            tracing::warn!(
                error,
                "Could not read the models to name for the coordinator"
            );
            ModelNames::default()
        });
        let working = |thread_id: &str| self.needs.working(thread_id);
        let tasks = match kept.open_tasks() {
            None => None,
            Some(tasks) => Some(open_tasks_words(&self.git, &models, &working, tasks).await),
        };
        let mut sections = coordinator_role(thread, works_in, &towards);
        sections.extend(recovery.map(str::to_owned));
        sections.extend(kept.sections(instructions, tasks));
        Ok(sections.join("\n\n"))
    }
}
