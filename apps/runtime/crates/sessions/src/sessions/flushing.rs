//! What follows once a burst of messages is over (packages/runtime/src/sessions/sessions.ts, beside its input batches): one
//! sent now is said in the turn running, where its agent takes that, or stops it, to be told in the next; and the thread's
//! deliveries look at what waits.

use std::sync::Arc;

use althar_agents::connection::PromptPart;
use althar_record::Writing;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;

use super::Core;
use super::ports::PersonsTurn;
use super::running::{Given, Running, TurnNow};
use super::sent::{Shown, show_where_read};
use crate::briefs::compact::COMPACT;
use crate::state::thread::ThreadContext;
use crate::turns::steering::{Images, SteeredSession, Waiting};

/// The session on a thread, as what is sent now is said in its turn.
struct Steered {
    core: Arc<Core>,
    running: Arc<Running>,
}

impl Steered {
    /// The turn by its id, where it is the one running.
    fn with<T>(&self, turn_id: &str, change: impl FnOnce(&mut TurnNow) -> T) -> Option<T> {
        let mut now = self.running.now();
        now.turn
            .as_mut()
            .filter(|turn| turn.id == turn_id)
            .map(change)
    }
}

impl SteeredSession for Steered {
    fn project_id(&self) -> &str {
        self.running.project_id()
    }

    fn thread_id(&self) -> &str {
        self.running.thread_id()
    }

    fn turn(&self) -> Option<String> {
        let takes = self.running.agent.strategy.steers() && self.running.info.steering;
        let now = self.running.now();
        let turn = now
            .turn
            .as_ref()
            .filter(|_| takes && now.blocked.is_none())?;
        (turn.steerable && !turn.goal_round).then(|| turn.id.clone())
    }

    fn prompt_sent(&self) -> BoxFuture<'_, ()> {
        let sent = {
            let now = self.running.now();
            now.turn.as_ref().map(|turn| turn.prompt_sent.clone())
        };
        async move {
            if let Some(sent) = sent {
                sent.wait().await;
            }
        }
        .boxed()
    }

    fn open(&self, turn_id: &str) -> bool {
        self.core.can_be_given(&self.running)
            && self.with(turn_id, |turn| turn.steerable).unwrap_or(false)
    }

    fn images<'a>(
        &'a self,
        input_ids: &'a [String],
    ) -> BoxFuture<'a, Result<Option<Images>, ReadError>> {
        async {
            let sent = self.core.images_for(input_ids, self.running.info.images);
            let sent = sent.await?;
            Ok(sent.withheld.is_empty().then_some(sent.images))
        }
        .boxed()
    }

    fn show(
        &self,
        writing: &Writing<'_>,
        turn_id: &str,
        inputs: &[Waiting],
    ) -> Result<(), ActError> {
        let shown: Vec<Shown<'_>> = (inputs.iter())
            .map(|input| Shown {
                id: &input.id,
                body: &input.body,
                given: false,
            })
            .collect();
        show_where_read(writing, &self.running, turn_id, &shown)
    }

    fn given(&self, turn_id: &str, inputs: &[Waiting]) {
        self.with(turn_id, |turn| {
            turn.inputs.extend(inputs.iter().map(|input| Given {
                id: input.id.clone(),
                noted: input.state == "noted",
                compacts: input.body == COMPACT,
                persons: super::delivering::is_persons_word(&input.author, &input.sender_kind),
                untaken: false,
            }));
            turn.split = true;
        });
    }

    fn given_back(&self, turn_id: &str, input_ids: &[String]) {
        self.with(turn_id, |turn| {
            turn.inputs.retain(|input| !input_ids.contains(&input.id));
        });
    }

    fn untaken(&self, turn_id: &str, input_ids: &[String]) {
        self.with(turn_id, |turn| {
            for input in &mut turn.inputs {
                input.untaken |= input_ids.contains(&input.id);
            }
        });
    }

    fn steer<'a>(
        &'a self,
        words: String,
        parts: Vec<PromptPart>,
    ) -> BoxFuture<'a, Result<bool, String>> {
        async move {
            let steered = self.running.session.steer(&words, &parts).await;
            steered.map_err(|error| error.to_string())
        }
        .boxed()
    }

    fn persons_turn<'a>(&'a self, turn_id: &'a str) -> BoxFuture<'a, ()> {
        async move {
            let ThreadContext::Task(task) = &self.running.thread else {
                return;
            };
            let newly = self.with(turn_id, |turn| {
                !std::mem::replace(&mut turn.by_person, true)
            });
            if newly == Some(true) {
                let turn = PersonsTurn {
                    task_id: task.task_id.clone(),
                    thread_id: task.thread_id.clone(),
                    session_id: self.running.session_id.clone(),
                    turn_id: turn_id.to_owned(),
                };
                self.core.around.persons_turn(turn).await;
            }
        }
        .boxed()
    }
}

impl Core {
    /// A burst on a thread is over: what it brought is said, or waits for its turn.
    pub(super) async fn burst_over(self: &Arc<Self>, thread_id: &str) {
        let running = self.on(thread_id);
        let Some(running) = running.filter(|running| !running.now().stopping) else {
            // Let go of as it rested, it starts again on what was said.
            if self.is_retired(thread_id) {
                self.wakes_again(thread_id);
            }
            return;
        };
        let thread = thread_id.to_owned();
        let interrupts = self.reads.run(Lane::Interactive, move |connection| {
            let now = "SELECT 1 FROM user_inputs WHERE thread_id = ?1 AND state = 'queued'
                AND disposition = 'interrupt_and_continue' LIMIT 1";
            first(connection, now, [thread], |row| row.get::<_, i64>(0))
        });
        let interrupts = interrupts.await.ok().flatten().is_some();
        if interrupts && running.in_turn() {
            let steered = Steered {
                core: self.clone(),
                running: running.clone(),
            };
            // Said in the turn it is at, where its agent takes that, the turn goes on: held here, so no turn after it takes
            // the words meanwhile. Otherwise, or where the agent didn't take them, it is stopped, to be told them: that turn
            // alone, never a later one.
            let turn = running.turn_to_stop(None, None);
            if !self.steering.steer(Arc::new(steered)).await
                && let Some(turn) = turn
            {
                self.cancel_beside(&running, turn);
            }
        }
        running.wake.offer(());
    }
}
