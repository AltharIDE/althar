//! What a session's agent says of what it costs, and of how its account's plan stands (`heardPlan`, packages/runtime/src/
//! sessions/sessions.ts): kept one after the other, in the order it was said, behind what it says besides. So the last word
//! of each is the one that stays, however long the one before took to keep.

use std::sync::Arc;

use althar_agents::usage::UsageWindow;
use althar_kit::background::{Loop, Queue};
use althar_record::sql;
use althar_rt_store::ActError;
use futures_util::FutureExt as _;
use futures_util::future::BoxFuture;

use super::Core;
use super::running::Running;

/// One of them.
pub(super) enum Reading {
    /// What the session cost so far, and in what.
    Cost(f64, String),
    /// How its account's plan stands: a window or more of it.
    Plan(Vec<UsageWindow>),
    /// The session was let go of: none come after.
    Over,
}

/// Keeps each as it comes, one at a time, until they are over.
async fn in_order(
    looping: &Loop,
    readings: &Queue<Reading>,
    keep: impl Fn(Reading) -> BoxFuture<'static, ()>,
) {
    while let Ok(reading) = looping.take(readings).await {
        if matches!(reading, Reading::Over) {
            return;
        }
        looping.round(keep(reading)).await;
    }
}

impl Core {
    /// Keeps a session's as they come: past its end, as the last may still be on its way then.
    pub(super) fn keep_readings(self: &Arc<Self>, running: &Running) {
        let (core, readings) = (self.clone(), running.readings.clone());
        let (session, account) = (running.session_id.clone(), running.account.clone());
        self.background
            .run("Sessions.readings", &self.scope, |looping| async move {
                let keep = move |reading| {
                    let (core, session) = (core.clone(), session.clone());
                    let account = account.clone();
                    let keeping = async move {
                        match reading {
                            Reading::Cost(amount, currency) => {
                                core.keep_cost(session, amount, currency).await;
                            }
                            Reading::Plan(windows) => core.agents.heard(&account, windows).await,
                            Reading::Over => {}
                        }
                    };
                    keeping.boxed()
                };
                in_order(&looping, &readings, keep).await;
            });
    }

    async fn keep_cost(&self, session: String, amount: f64, currency: String) {
        let kept = self.ledger.write(None, move |writing| {
            writing.run(
                sql!("UPDATE provider_sessions SET reported_cost = ?1, reported_currency = ?2 WHERE id = ?3"),
                (amount, currency, session),
            )?;
            Ok::<_, ActError>(())
        });
        if let Err(error) = kept.await {
            tracing::warn!(%error, "Could not keep what a session cost");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use althar_kit::background::{Background, Latch, Queue, Scope};
    use althar_kit::clock::SteppedClock;

    use futures_util::FutureExt as _;

    use super::{Reading, in_order};

    #[tokio::test]
    async fn the_last_said_is_the_last_kept_however_long_the_first_takes() {
        let (background, scope) = (Background::new(SteppedClock::new().shared()), Scope::new());
        let readings = Queue::unbounded();
        let kept: Arc<Mutex<Vec<f64>>> = Arc::default();
        let slow = Arc::new(Latch::default());
        let (from, to, held) = (readings.clone(), kept.clone(), slow.clone());
        let keeping = background.run("readings", &scope, |looping| async move {
            let keep = move |reading| {
                let (to, held) = (to.clone(), held.clone());
                let keeping = async move {
                    let Reading::Cost(amount, _) = reading else {
                        return;
                    };
                    if amount < 1.0 {
                        held.wait().await;
                    }
                    to.lock().unwrap().push(amount);
                };
                keeping.boxed()
            };
            in_order(&looping, &from, keep).await;
        });
        for amount in [0.5, 1.5, 2.5] {
            readings.offer(Reading::Cost(amount, "USD".to_owned()));
        }
        readings.offer(Reading::Over);
        tokio::task::yield_now().await;
        assert!(kept.lock().unwrap().is_empty());
        slow.open();
        // Over by itself once it has them all.
        assert!(keeping.join().await.done().is_some());
        assert_eq!(*kept.lock().unwrap(), [0.5, 1.5, 2.5]);
    }
}
