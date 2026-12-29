//! What an agent says on its own between turns, recorded as a turn's is (`betweenTurns`): a message stays one item as it
//! grows, and is closed once the agent goes quiet (there is no turn end to wait for), when something else arrives, or when
//! the stream is handed on or ends.

use std::sync::Arc;
use std::time::Duration;

use althar_agents::connection::SessionEvent;
use althar_kit::background::Work;
use tokio::sync::Mutex;

use super::Recorder;
use crate::acts::ActError;

/// How long an agent has to be quiet between turns before the message it was saying is closed.
pub const QUIET: Duration = Duration::from_secs(3);

/// Records what an agent says between turns, in its recorder's scope. Cloning it shares it.
///
/// Whoever closes that scope calls [`BetweenTurns::close`] once it is closed, as the TypeScript's scope does on its own:
/// what the agent was saying then is kept, though the timer that would close it went with the scope.
#[derive(Clone)]
pub struct BetweenTurns {
    items: Recorder,
    quiet: Duration,
    /// Recording, the quiet close and `close` take turns, and the timer is only ever interrupted by one holding this, never
    /// as it writes.
    timer: Arc<Mutex<Option<Work<()>>>>,
}

impl BetweenTurns {
    pub fn new(items: Recorder, quiet: Duration) -> Self {
        Self {
            items,
            quiet,
            timer: Arc::default(),
        }
    }

    /// Takes an event as it streams.
    pub async fn record(&self, event: &SessionEvent) -> Result<(), ActError> {
        let mut timer = self.timer.lock().await;
        if let Some(waiting) = timer.take() {
            waiting.interrupt();
        }
        self.items.record(event).await?;
        let writes = &self.items.0.writes;
        let (turns, items, quiet) = (self.timer.clone(), self.items.clone(), self.quiet);
        let closing =
            writes
                .background
                .run("agent-quiet", &writes.scope, move |looping| async move {
                    looping.sleep(quiet).await;
                    let close = async {
                        let _turn = turns.lock().await;
                        flush(&items).await;
                    };
                    looping.round(close).await;
                });
        *timer = Some(closing);
        Ok(())
    }

    /// Closes the message it was saying: a prompted turn takes over the stream, or the session ends.
    pub async fn close(&self) {
        let mut timer = self.timer.lock().await;
        if let Some(waiting) = timer.take() {
            waiting.interrupt();
        }
        flush(&self.items).await;
    }
}

async fn flush(items: &Recorder) {
    if let Err(error) = items.flush().await {
        tracing::warn!(%error, "Could not record an agent message");
    }
}
