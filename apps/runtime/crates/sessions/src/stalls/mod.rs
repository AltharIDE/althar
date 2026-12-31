//! Turns that stall, agents that go round in circles, and work that goes on too long ([`watch`] reckons them;
//! packages/runtime/src/sessions/stalls/stalls.ts): Althar looks at every running turn as often as `every`, and acts. A
//! stalled turn is stopped and its agent told to carry on; stalled again, the agent is started afresh on the thread; and
//! again, the person is asked. An agent repeating itself is stopped and told to try another way, then the person is asked.
//! Each thing Althar does says so in the thread.
//!
//! Asking the person is [`Steps::needs_person`]'s: a step needs them, as a call. Elsewhere, such as the coordinator's
//! thread, the agent is stopped and the thread says why; there is no budget there, since nothing there runs on its own for
//! long.

mod calls;
mod limits;
pub mod watch;

pub use calls::{Finished, Repeated, repeated};
pub use limits::{CpuOf, StallOptions, tree_cpus};

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, First, Scope};
use althar_kit::time::span_of;
use althar_record::Ledger;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::live::{Live, LiveEvent, TurnStopper};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, Reads, content};
use futures_util::future::BoxFuture;

use crate::lead_choice::LeadChoice;
use watch::{GaveUp, GiveUp, RunningTool, StallAction, StallWatch, Tried};

/// What the stalls need of the sessions: which run, and how one is told, stopped and started afresh. What fails says why,
/// in words.
pub trait StalledSessions: Send + Sync + 'static {
    /// The process of the agent whose session has a thread; none where none has it, or it runs as none.
    fn pid(&self, thread_id: &str) -> Option<u32>;

    /// An agent by its name; its id where Althar no longer lists it.
    fn name_of(&self, agent_id: &str) -> String;

    /// Sends a thread's agent words of Althar's own, shown to nobody (`thread.send` by the system actor, `quiet`, its
    /// payload `{threadId, stalled: true}`): they wait for its next turn.
    fn tell<'a>(&'a self, thread_id: &'a str, words: String) -> BoxFuture<'a, Result<(), String>>;

    /// Stops the turn running on a thread, over once it has stopped. Let go of, it still asks the turn to stop.
    fn interrupt<'a>(
        &'a self,
        thread_id: &'a str,
        by: TurnStopper,
    ) -> BoxFuture<'a, Result<(), String>>;

    /// Stops a thread's session, saying who does.
    fn stop<'a>(&'a self, thread_id: &'a str, by: TurnStopper)
    -> BoxFuture<'a, Result<(), String>>;

    /// Starts a thread's agent afresh in its last one's place, on the model and effort it had, the thread told so in the
    /// words `said`, about a stall.
    fn start_afresh<'a>(
        &'a self,
        thread_id: &'a str,
        lead: LeadChoice,
        said: String,
    ) -> BoxFuture<'a, Result<(), String>>;
}

/// What the runs bring: a thread of a step is theirs.
pub trait Steps: Send + Sync + 'static {
    /// Asks the person about a step's work: whether the thread is a step's, and they were asked.
    fn needs_person<'a>(&'a self, give_up: &'a GiveUp) -> BoxFuture<'a, bool>;

    /// What just happened, heard in the same round as the stall watch hears it: the runs' one loop on what is live.
    fn heard<'a>(&'a self, event: &'a LiveEvent) -> BoxFuture<'a, ()>;
}

/// What the watch stands on.
#[derive(Clone)]
pub struct StallParts {
    pub live: Live,
    pub reads: Reads,
    pub ledger: Ledger,
    pub background: Background,
    /// What it does runs as long as this does.
    pub scope: Arc<Scope>,
    pub sessions: Arc<dyn StalledSessions>,
    pub steps: Arc<dyn Steps>,
}

/// What a thread says, as each role's agent is started again, when Althar stops it.
fn starting_again(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "task" => "Start the lead again to carry on.",
        "coordinator" => "Say something to start it again.",
        "step" => "The review waits until the task resumes.",
        _ => return None,
    })
}

/// What the agent is told when its turn stalled.
pub fn carrying_on(quiet_for: i64, tool: Option<&RunningTool>) -> String {
    let span = span_of(quiet_for);
    let mut words =
        format!("Your last turn showed no sign of work for {span}, so Althar stopped it.");
    if let Some(tool) = tool {
        let named = match &tool.command {
            Some(command) => format!("`{command}`"),
            None => tool.title.clone(),
        };
        words += &format!(
            " {named} was still running. A command that waits for input or doesn't end on its own, such as a watcher, a server or an interactive prompt, holds the turn up: run it so it ends, or in the background."
        );
    }
    words + " Carry on with the task from where it stands."
}

/// What the agent is told when it repeats itself.
pub fn redirecting(repeated: &str, times: usize) -> String {
    format!(
        "You ran `{repeated}` {times} times in a row, and it came out the same each time, so Althar stopped your turn. Running it again won't change that. Try another way; if you can't get further, say what is in the way."
    )
}

/// The thread, and the agent on it now.
struct Place {
    at: At,
    kind: String,
    lead: LeadChoice,
    name: String,
}

struct Shared {
    parts: StallParts,
    cancel_grace: Duration,
    watch: Mutex<StallWatch>,
}

/// The watch, as it runs.
#[derive(Clone)]
pub struct Stalls(Arc<Shared>);

impl Stalls {
    /// Watches every running turn for as long as its scope lasts, from what is said on Live from now on.
    pub fn watch(parts: StallParts, options: StallOptions) -> Self {
        let events = parts.live.listen();
        let (background, scope) = (parts.background.clone(), Arc::clone(&parts.scope));
        let stalls = Self(Arc::new(Shared {
            parts,
            cancel_grace: options.cancel_grace,
            watch: Mutex::new(StallWatch::new(options.limits())),
        }));
        let hearing = stalls.clone();
        background.run("Stalls.observe", &scope, |looping| async move {
            let each = |event| hearing.observe(event);
            looping.stream(&events, each).await.unwrap_or(())
        });
        let looking = stalls.clone();
        let cpu_of = options.cpu_of;
        background.every(
            "Stalls.look",
            &scope,
            options.every,
            First::Interval,
            move || looking.clone().look(Arc::clone(&cpu_of)),
        );
        stalls
    }

    /// Work on the thread starts afresh, as a step does: its budget is whole again.
    pub fn fresh(&self, thread_id: &str) {
        self.watching().fresh(thread_id, self.now());
    }

    fn watching(&self) -> MutexGuard<'_, StallWatch> {
        self.0.watch.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> i64 {
        self.0.parts.background.clock().now_millis()
    }

    async fn observe(&self, event: LiveEvent) {
        let action = self.watching().observe(&event, self.now());
        if let Some(action) = action {
            self.start(action);
        }
        self.0.parts.steps.heard(&event).await;
    }

    /// Looks at each turn's agent process, and what they've all used, from one listing.
    async fn look(self, cpu_of: CpuOf) {
        let turning = self.watching().turning();
        let sessions = &self.0.parts.sessions;
        let pids: HashMap<String, u32> = (turning.into_iter())
            .filter_map(|thread_id| Some((thread_id.clone(), sessions.pid(&thread_id)?)))
            .collect();
        let used = cpu_of(pids.values().copied().collect()).await;
        let actions = self.watching().look(self.now(), |thread_id| {
            used.get(pids.get(thread_id)?).copied()
        });
        for action in actions {
            self.start(action);
        }
    }

    fn start(&self, action: StallAction) {
        let (this, parts) = (self.clone(), &self.0.parts);
        (parts.background).fork("Stalls.act", &parts.scope, async move {
            if let Err(error) = this.act(&action).await {
                let thread = action.thread_id();
                tracing::warn!(%error, thread, "Could not act on a stalled turn");
            }
        });
    }

    async fn place(&self, thread_id: &str) -> Result<Option<Place>, ReadError> {
        let id = thread_id.to_owned();
        let read = self
            .0
            .parts
            .reads
            .run(Lane::Interactive, move |connection| {
                first(
                    connection,
                    "SELECT t.project_id, t.kind, s.agent_id, s.model, s.effort
                FROM threads t JOIN provider_sessions s ON s.thread_id = t.id
                WHERE t.id = ?1 ORDER BY s.started_at DESC LIMIT 1",
                    [&id],
                    |row| {
                        let lead = LeadChoice {
                            agent_id: row.get(2)?,
                            model: row.get(3)?,
                            effort: row.get(4)?,
                        };
                        let (project_id, kind) = (row.get(0)?, row.get(1)?);
                        Ok((project_id, kind, lead))
                    },
                )
            });
        Ok(read.await?.map(|(project_id, kind, lead)| Place {
            at: At {
                project_id,
                thread_id: thread_id.to_owned(),
                ..At::default()
            },
            kind,
            name: self.0.parts.sessions.name_of(&lead.agent_id),
            lead,
        }))
    }

    /// Says in the thread what Althar did; `aside` where it is its own housekeeping, kept with the agent's work, and asks
    /// nothing of the person.
    async fn say(
        &self,
        place: &Place,
        title: String,
        description: Option<&'static str>,
        aside: bool,
    ) -> Result<(), ActError> {
        let at = place.at.clone();
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "warning",
            "title" => title,
            "about" => "stall",
            "description" if description,
            "role" if aside.then_some("aside"),
        };
        let ledger = &self.0.parts.ledger;
        ledger
            .write(None, move |writing| {
                add_item(writing, &at, &content).map(|_| ())
            })
            .await
    }

    /// Waits for what a thread's session is asked no longer than `within`: whether it was done by then.
    async fn done_within(
        &self,
        within: Duration,
        asked: BoxFuture<'_, Result<(), String>>,
    ) -> bool {
        tokio::select! {
            biased;
            done = asked => done.is_ok(),
            () = self.0.parts.background.clock().sleep(within) => false,
        }
    }

    /// Tells the agent something of Althar's, then stops its turn so it hears it now.
    async fn stop_and_tell(&self, thread_id: &str, words: String) -> Result<(), Act> {
        let sessions = &self.0.parts.sessions;
        (sessions.tell(thread_id, words).await).map_err(Act::Session)?;
        // An agent that doesn't stop is started afresh once the grace is over, so this waits no longer than that.
        let within = self.0.cancel_grace.saturating_mul(2);
        self.done_within(within, sessions.interrupt(thread_id, TurnStopper::Stall))
            .await;
        Ok(())
    }

    async fn give_up(&self, give_up: &GiveUp, place: &Place) -> Result<(), Act> {
        let asked = self.0.parts.steps.needs_person(give_up).await;
        let (sessions, name) = (&self.0.parts.sessions, &place.name);
        let thread_id = &give_up.thread_id;
        match give_up.why {
            // Outside a step, work isn't held to a budget.
            GaveUp::OverBudget if !asked => return Ok(()),
            // Stalled even after a fresh start, it may be stuck for good: it is stopped.
            GaveUp::Stalled => {
                if !asked {
                    let title = format!("{name} went quiet again after a fresh start. Stopped.");
                    self.say(place, title, starting_again(&place.kind), false)
                        .await?;
                }
                let _ = sessions.stop(thread_id, TurnStopper::Stall).await;
                return Ok(());
            }
            GaveUp::OverBudget | GaveUp::Looping => {}
        }
        // One that loops or ran long is working: only its turn stops, so it keeps what it knows for whatever comes next.
        if !asked {
            let title = format!("{name} kept repeating a command. Stopped its turn.");
            self.say(place, title, Some("Say what to do instead."), false)
                .await?;
        }
        let interrupted = sessions.interrupt(thread_id, TurnStopper::Loop);
        if !self.done_within(self.0.cancel_grace, interrupted).await {
            let _ = sessions.stop(thread_id, TurnStopper::Loop).await;
        }
        Ok(())
    }

    async fn act(&self, action: &StallAction) -> Result<(), Act> {
        let Some(place) = self.place(action.thread_id()).await? else {
            return Ok(());
        };
        let name = &place.name;
        match action {
            StallAction::CarryOn {
                thread_id,
                quiet_for,
                tool,
            } => {
                let span = span_of(*quiet_for);
                let title = format!("{name} went quiet for {span}. Told it to carry on.");
                self.say(&place, title, None, true).await?;
                self.stop_and_tell(thread_id, carrying_on(*quiet_for, tool.as_ref()))
                    .await
            }
            StallAction::Redirect {
                thread_id,
                repeated,
                times,
            } => {
                let title = format!(
                    "{name} ran the same command {times} times. Told it to try another way."
                );
                self.say(&place, title, None, true).await?;
                self.stop_and_tell(thread_id, redirecting(repeated, *times))
                    .await
            }
            StallAction::Restart {
                thread_id,
                ignored_stop,
            } => {
                let said = if *ignored_stop {
                    format!("{name} didn't stop when asked. Started it afresh.")
                } else {
                    format!("{name} went quiet again. Started it afresh.")
                };
                let sessions = &self.0.parts.sessions;
                let started = sessions.start_afresh(thread_id, place.lead.clone(), said);
                if started.await.is_ok() {
                    return Ok(());
                }
                // One that can't start again leaves the person to decide.
                let give_up = GiveUp {
                    thread_id: thread_id.clone(),
                    why: GaveUp::Stalled,
                    detail: None,
                    tried: vec![Tried::CarriedOn],
                };
                self.give_up(&give_up, &place).await
            }
            StallAction::GiveUp(give_up) => self.give_up(give_up, &place).await,
        }
    }
}

/// Why what a stall comes to wasn't done.
#[derive(Debug, thiserror::Error)]
enum Act {
    #[error(transparent)]
    Store(#[from] ActError),
    #[error("{0}")]
    Session(String),
}

impl From<ReadError> for Act {
    fn from(error: ReadError) -> Self {
        Self::Store(error.into())
    }
}
