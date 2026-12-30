//! The tasks each coordinator is drafting now, as far as it has written them ([`althar_rt_store::drafts`]), told to the
//! window each time they change, so a task's card shows from the moment its draft begins (`followDrafts`, `holdDraft` and
//! what is with them, packages/runtime/src/coordinator/coordinator.ts). Each change is made of what is there now, so the
//! draft_task handler and the calls' events, each on its own way, never undo each other's.
//!
//! A task the person held while it was drafted is kept here too: propose_plan makes its plan held from the start, so it
//! never starts on its own, whatever the window is doing then.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::connection::{SessionEvent, ToolCallStatus};
use althar_kit::background::{Background, Scope};
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, params_from_iter};
use althar_record::{Lane, Ledger};
use althar_rt_read::standing::DRAFTING_MS;
use althar_rt_store::cards::{post_card, touch_task};
use althar_rt_store::drafts::{DraftStep, Drafted, Drafts, Followed, Step};
use althar_rt_store::live::{Live, LiveEvent};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, Reads};
use althar_rt_workflow::plans::{Grown, Plans};

use crate::picks::{Asked, Picks};

/// What it stands on.
pub struct Parts {
    pub live: Live,
    pub ledger: Ledger,
    pub reads: Reads,
    pub plans: Plans,
    pub picks: Picks,
    /// Told as the record grows: a task discarded while it is drafted.
    pub grown: Grown,
    pub background: Background,
    pub scope: Scope,
}

/// What is being drafted. Cloning it shares it.
#[derive(Clone)]
pub struct Drafting(Arc<Inner>);

struct Inner {
    parts: Parts,
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    /// Each thread's drafts, while its coordinator's turn lasts.
    by: HashMap<String, Drafts>,
    /// The task each draft of a thread's last turn became, by its key, kept once the turn is over and its drafts go: a window
    /// hears they went a moment later, and Hold pressed on one meanwhile still holds the task's plan.
    became: HashMap<String, HashMap<String, String>>,
    /// Tasks held while they were drafted, whose plan hasn't come.
    held: HashSet<String>,
    /// Each thread's project, where it is a coordinator's.
    projects: HashMap<String, Option<String>>,
}

/// The task whose card is in the thread, of the one asked for.
fn card_in(
    connection: &Connection,
    thread_id: &str,
    task_id: &str,
) -> Result<Option<String>, ReadError> {
    let card = "SELECT subject_id FROM thread_items WHERE thread_id = ?1 AND kind = 'task' AND subject_id = ?2 LIMIT 1";
    first(connection, card, [thread_id, task_id], |row| row.get(0))
}

/// Whether a plan was ever made for the task, whatever became of it since: a task discarded with its plan has one, and one
/// discarded before its plan came has none, though neither is a draft any more.
fn plan_made(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let plan = "SELECT 1 FROM task_plans WHERE task_id = ?1 LIMIT 1";
    Ok(first(connection, plan, [task_id], |_| Ok(()))?.is_some())
}

/// Whether the task is still a draft with no plan proposed or accepted.
pub(crate) fn still_draft(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let draft = "SELECT 1 FROM tasks k
      WHERE k.id = ?1 AND k.state = 'draft'
        AND NOT EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state IN ('proposed', 'accepted'))";
    Ok(first(connection, draft, [task_id], |_| Ok(()))?.is_some())
}

impl Drafting {
    /// Nothing drafted yet.
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            parts,
            kept: Mutex::default(),
        }))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes a thread's drafts as they are now, and says so where that changed what is shown of them.
    fn redraft<T>(&self, thread_id: &str, change: impl FnOnce(&mut Drafts) -> T) -> T {
        let mut kept = self.kept();
        let drafts = kept.by.entry(thread_id.to_owned()).or_default();
        let before = drafts.drafts.clone();
        let changed = change(drafts);
        let after = (drafts.drafts != before).then(|| drafts.drafts.clone());
        if drafts.is_over() {
            kept.by.remove(thread_id);
        }
        // Whether any task here may be discarded meanwhile.
        let drafting = |drafts: &Drafts| {
            let mut all = drafts.drafts.iter();
            all.any(|draft| draft.task_id.is_some() && !draft.discarded)
        };
        self.0.parts.grown.listen(kept.by.values().any(drafting));
        // Said with what is kept still held, so two changes are heard in the order they were made.
        if let Some(drafts) = after {
            self.0.parts.live.tell(LiveEvent::Drafting {
                thread_id: thread_id.to_owned(),
                drafts: drafts.into(),
            });
        }
        changed
    }

    /// The project of a coordinator's thread; none for any other.
    pub(crate) async fn project_of(&self, thread_id: &str) -> Result<Option<String>, ReadError> {
        if let Some(known) = self.kept().projects.get(thread_id) {
            return Ok(known.clone());
        }
        let id = thread_id.to_owned();
        let read = self
            .0
            .parts
            .reads
            .run(Lane::Interactive, move |connection| {
                let project =
                    "SELECT project_id FROM threads WHERE id = ?1 AND kind = 'coordinator'";
                first(connection, project, [&id], |row| row.get::<_, String>(0))
            });
        let project = read.await?;
        let kept = (thread_id.to_owned(), project.clone());
        self.kept().projects.extend([kept]);
        Ok(project)
    }

    /// draft_task made a task: the draft it was is that task now. Held while it was written, its plan comes held.
    pub(crate) fn made(&self, thread_id: &str, task: Drafted<'_>) {
        let held = self.redraft(thread_id, |drafts| {
            drafts.drafted(task);
            let mut all = drafts.drafts.iter();
            all.any(|draft| draft.task_id.as_deref() == Some(task.task_id) && draft.held)
        });
        if held {
            self.kept().held.insert(task.task_id.to_owned());
        }
    }

    /// Whether the person held a task while it was drafted, which its plan answers from now on.
    pub(crate) fn takes_hold(&self, task_id: &str) -> bool {
        self.kept().held.remove(task_id)
    }

    /// Whether the person held the task as it was drafted, its plan still to come.
    pub(crate) fn holds(&self, task_id: &str) -> bool {
        self.kept().held.contains(task_id)
    }

    /// The plan that was to come held didn't: the next does.
    pub(crate) fn keeps_hold(&self, task_id: &str) {
        self.kept().held.insert(task_id.to_owned());
    }

    /// The person holds a draft from its card in the coordinator's thread: its plan comes held, or, where it came already,
    /// is held now.
    pub async fn hold(
        &self,
        actor_id: &str,
        thread_id: &str,
        key: &str,
        task_id: Option<&str>,
    ) -> Result<(), ActError> {
        let live = self.redraft(thread_id, |drafts| {
            drafts.held(key);
            let mut all = drafts.drafts.iter();
            let draft = all.find(|draft| draft.key == key);
            draft.map(|draft| draft.task_id.clone())
        });
        // Its task: the live draft's, or, its turn over, the one it became; or, the workspace started again since, the
        // window's, if its card is here.
        let known = match &live {
            Some(task_id) => task_id.clone(),
            None => {
                let kept = self.kept();
                let became = kept.became.get(thread_id);
                became.and_then(|became| became.get(key)).cloned()
            }
        };
        let named = task_id.or_else(|| key.strip_prefix("task:"));
        let known = match (known, named) {
            (Some(known), _) => Some(known),
            (None, None) => None,
            (None, Some(named)) => {
                let (thread, named) = (thread_id.to_owned(), named.to_owned());
                let read = self
                    .0
                    .parts
                    .reads
                    .run(Lane::Interactive, move |connection| {
                        card_in(connection, &thread, &named)
                    });
                read.await?
            }
        };
        let Some(task_id) = known else {
            // Nothing to hold, which the window is told, so it shows the card as it was.
            return match live {
                Some(_) => Ok(()),
                None => Err(ActError::not_found("draft", key)),
            };
        };
        self.kept().held.insert(task_id.clone());
        let task = task_id.clone();
        let read = self
            .0
            .parts
            .reads
            .run(Lane::Interactive, move |connection| {
                let waiting = "SELECT id FROM task_plans WHERE task_id = ?1 AND state = 'proposed'";
                rows(connection, waiting, [&task], |row| row.get::<_, String>(0))
            });
        let mut held = false;
        for plan_id in &read.await? {
            held |= self.0.parts.plans.hold(plan_id, actor_id).await?;
        }
        if held {
            self.kept().held.remove(&task_id);
        }
        Ok(())
    }

    /// Follows the coordinators' calls as they stream, and the tasks discarded as they are drafted, for as long as its scope
    /// lasts; and wakes for every draft already waiting for its plan, as a launch finds them.
    pub fn begin(&self) {
        let Parts {
            background,
            scope,
            live,
            grown,
            ..
        } = &self.0.parts;
        let (on, heard) = (self.clone(), live.listen());
        background.run("Coordinator.drafts", scope, move |looping| async move {
            let each = |event| on.follows(event);
            Box::pin(looping.stream(&heard, each)).await.unwrap_or(())
        });
        let (on, grows) = (self.clone(), grown.woken().clone());
        background.run("Coordinator.discarded", scope, move |looping| async move {
            while looping.take(&grows).await.is_ok() {
                let round = async {
                    if let Err(error) = on.discarded().await {
                        tracing::warn!(%error, "Could not tell a discarded draft");
                    }
                };
                looping.round(round).await;
            }
        });
        let on = self.clone();
        background.fork("Coordinator.draftsLeft", scope, async move {
            if let Err(error) = on.surfaces_left().await {
                tracing::warn!(%error, "Could not find the drafts that wait for a plan");
            }
        });
    }

    async fn follows(&self, event: LiveEvent) {
        let followed = match event {
            LiveEvent::TurnEnded(turn) => self.turn_ended(&turn.thread_id).await,
            LiveEvent::Agent { thread_id, event } => match event.as_ref() {
                SessionEvent::ToolCall(call) => {
                    let said = Said {
                        call_id: &call.tool_call_id,
                        input: call.raw_input.as_ref(),
                        status: Some(call.status),
                    };
                    self.called(&thread_id, call.althar.as_deref(), said).await
                }
                SessionEvent::ToolCallUpdate(call) => {
                    let said = Said {
                        call_id: &call.tool_call_id,
                        input: call.raw_input.as_ref(),
                        status: call.status,
                    };
                    self.goes_on(&thread_id, said).await
                }
                _ => Ok(()),
            },
            _ => Ok(()),
        };
        if let Err(error) = followed {
            tracing::warn!(%error, "Could not follow a task as it was drafted");
        }
    }

    /// A draft whose plan never came keeps its card in the thread once its live one goes: it says it has no plan, or that it
    /// was discarded, and offers to plan or discard it. Posted with the draft, so a restart has it too; read again first
    /// here, as what happens now, so the thread is never without it.
    async fn turn_ended(&self, thread_id: &str) -> Result<(), ActError> {
        let Some(drafts) = self.kept().by.get(thread_id).cloned() else {
            return Ok(());
        };
        let bare = drafts.drafts.iter().filter(|draft| !draft.planned);
        let bare: Vec<String> = bare.filter_map(|draft| draft.task_id.clone()).collect();
        if let Some(project_id) = self
            .project_of(thread_id)
            .await?
            .filter(|_| !bare.is_empty())
        {
            let posted = self.0.parts.ledger.write(None, move |writing| {
                for task_id in &bare {
                    post_card(writing, &project_id, task_id)?;
                }
                Ok::<_, ActError>(())
            });
            posted.await?;
        }
        let ended = self.redraft(thread_id, std::mem::take);
        let became = (ended.drafts.into_iter())
            .filter_map(|draft| draft.task_id.map(|task_id| (draft.key, task_id)));
        let became: HashMap<String, String> = became.collect();
        self.kept().became.insert(thread_id.to_owned(), became);
        Ok(())
    }

    async fn called(
        &self,
        thread_id: &str,
        althar: Option<&str>,
        said: Said<'_>,
    ) -> Result<(), ActError> {
        let tool = match althar {
            Some("draft_task") => Followed::DraftTask,
            Some("propose_plan") => Followed::ProposePlan,
            _ => return Ok(()),
        };
        if self.project_of(thread_id).await?.is_none() {
            return Ok(());
        }
        let unique = self.0.parts.ledger.making().id_as("draft")?;
        let key = format!("{}@{unique}", said.call_id);
        self.redraft(thread_id, |drafts| {
            drafts.call_began(said.call_id, tool, &key);
        });
        self.goes_on(thread_id, said).await
    }

    async fn goes_on(&self, thread_id: &str, said: Said<'_>) -> Result<(), ActError> {
        let is_followed = |drafts: &Drafts| drafts.follows(said.call_id);
        if !(self.kept().by.get(thread_id)).is_some_and(is_followed) {
            return Ok(());
        }
        let Some(project_id) = self.project_of(thread_id).await? else {
            return Ok(());
        };
        if let Some(input) = said.input {
            let input = Json::from(input.clone());
            let picks = self.redraft(thread_id, |drafts| {
                drafts.input_written(said.call_id, &input)
            });
            // Who does each step, once written: as the plan will name them, each once.
            for (step, pick) in [(Step::Lead, picks.lead), (Step::Review, picks.review)] {
                let Some(pick) = pick else { continue };
                let is_known = |drafts: &Drafts| drafts.is_resolved(said.call_id, step);
                if (self.kept().by.get(thread_id)).is_some_and(is_known) {
                    continue;
                }
                let picks = &self.0.parts.picks;
                let pick = pick.into();
                let who = picks.step_of(&project_id, &pick, Asked::default());
                if let Ok(who) = who.await {
                    let who = DraftStep {
                        agent_id: who.agent_id,
                        model: who.model,
                        effort: who.effort,
                    };
                    self.redraft(thread_id, |drafts| drafts.resolved(said.call_id, step, who));
                }
            }
        }
        let ok = match said.status {
            Some(ToolCallStatus::Completed) => true,
            Some(ToolCallStatus::Failed) => false,
            _ => return Ok(()),
        };
        let planned = self.redraft(thread_id, |drafts| {
            let planned = drafts.planned_by(said.call_id).map(str::to_owned);
            drafts.call_ended(said.call_id, ok);
            planned
        });
        // A plan's call can fail after its plan was proposed (a preset that didn't apply): the plan is in, and its card. Only a
        // plan made says so: a task discarded before its call failed is no longer a draft, yet has none.
        let Some(task_id) = planned.filter(|_| !ok) else {
            return Ok(());
        };
        let id = task_id.clone();
        let made = self
            .0
            .parts
            .reads
            .run(Lane::Interactive, move |connection| {
                plan_made(connection, &id)
            });
        if made.await? {
            self.redraft(thread_id, |drafts| drafts.planned_anyway(&task_id));
        }
        Ok(())
    }

    /// A task discarded while it is drafted, by the person or by an agent, from anywhere: its draft says so at once, rather
    /// than going on as if it would be planned.
    async fn discarded(&self) -> Result<(), ReadError> {
        let drafting: Vec<(String, Vec<String>)> = (self.kept().by.iter())
            .map(|(thread_id, drafts)| {
                let there = drafts.drafts.iter().filter(|draft| !draft.discarded);
                let ids = there.filter_map(|draft| draft.task_id.clone()).collect();
                (thread_id.clone(), ids)
            })
            .collect();
        for (thread_id, ids) in drafting.into_iter().filter(|(_, ids)| !ids.is_empty()) {
            let read = self
                .0
                .parts
                .reads
                .run(Lane::Interactive, move |connection| {
                    let marks = vec!["?"; ids.len()].join(", ");
                    let gone = format!(
                        "SELECT id FROM tasks WHERE state = 'abandoned' AND id IN ({marks})"
                    );
                    rows(connection, &gone, params_from_iter(&ids), |row| row.get(0))
                });
            let gone: HashSet<String> = read.await?.into_iter().collect();
            if !gone.is_empty() {
                self.redraft(&thread_id, |drafts| drafts.discarded(&gone));
            }
        }
        Ok(())
    }

    /// Tells every open board when a draft's moment is over if its plan still hasn't come: it is the person's then, and only
    /// a change to the task makes them read it again (`surfaceDraftAt`, packages/runtime/src/workflow/plans/draftDeadlines.ts).
    pub(crate) fn surfaces(&self, task_id: &str) {
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        let (on, id) = (self.clone(), task_id.to_owned());
        background.run(
            "Coordinator.surfaceDraft",
            scope,
            move |looping| async move {
                let id = id.as_str();
                let surfaced = async {
                    let Some(left) = looping.round(on.left(id)).await? else {
                        return Ok(());
                    };
                    looping.sleep(left).await;
                    looping.round(on.surface(id)).await
                };
                if let Err(error) = surfaced.await {
                    tracing::warn!(%error, "Could not surface a draft whose plan never came");
                }
            },
        );
    }

    /// How long a draft's moment still lasts; none for a task that is no draft.
    async fn left(&self, task_id: &str) -> Result<Option<Duration>, ActError> {
        let id = task_id.to_owned();
        let read = self.0.parts.reads.run(Lane::Background, move |connection| {
            let made = "SELECT created_at FROM tasks WHERE id = ?1 AND state = 'draft'";
            first(connection, made, [&id], |row| row.get::<_, String>(0))
        });
        let Some(made) = read.await?.and_then(|made| date_parse(&made)) else {
            return Ok(None);
        };
        // A moment past the cutoff, so a clock that reads the same millisecond still finds it over.
        let left = made + DRAFTING_MS + 50 - self.0.parts.background.clock().now_millis();
        Ok(Some(Duration::from_millis(left.max(0).unsigned_abs())))
    }

    async fn surface(&self, task_id: &str) -> Result<(), ActError> {
        let id = task_id.to_owned();
        let surfaced = self.0.parts.ledger.write(None, move |writing| {
            if writing.read(|connection| still_draft(connection, &id).map_err(ActError::from))? {
                touch_task(writing, &id)?;
            }
            Ok::<_, ActError>(())
        });
        surfaced.await
    }

    /// Those an earlier launch would have surfaced: what waited for them ended with it. One whose moment went by while the
    /// launch was down needs none: a board reads it as the person's on its face, without a change to wake it.
    async fn surfaces_left(&self) -> Result<(), ActError> {
        let now = self.0.parts.background.clock().now_millis();
        let read = self.0.parts.reads.run(Lane::Background, move |connection| {
            let drafts = "SELECT k.id, k.created_at FROM tasks k
              WHERE k.state = 'draft'
                AND NOT EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state IN ('proposed', 'accepted'))";
            rows(connection, drafts, [], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
        let cutoff = now - DRAFTING_MS - 50;
        for (task_id, made) in read.await? {
            if date_parse(&made).is_some_and(|made| made > cutoff) {
                self.surfaces(&task_id);
            }
        }
        Ok(())
    }
}

/// What an event of a call says of it.
#[derive(Clone, Copy)]
struct Said<'a> {
    call_id: &'a str,
    input: Option<&'a serde_json::Value>,
    status: Option<ToolCallStatus>,
}
