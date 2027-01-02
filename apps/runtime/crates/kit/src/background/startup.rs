//! What a launch waits for, and what it says of its stages (packages/runtime/src/kit/background/startup.ts). The desktop
//! releases background work that reaches the network after its first screen; a headless runtime starts it at once.

use std::future::Future;
use std::sync::Arc;

use super::latch::Latch;
use super::queue::Waiting;
use super::registry::Outcome;
use crate::clock::SharedClock;

/// What background work waits for before it starts: the first screen shown, or nothing.
#[derive(Clone, Default)]
pub struct AfterOpen {
    opened: Option<Arc<Latch>>,
}

/// Opens an `AfterOpen` gate: the first screen is shown.
pub struct Opener {
    opened: Arc<Latch>,
}

impl Opener {
    /// The first screen is shown: what waited goes on, and what comes later doesn't wait.
    pub fn open(&self) {
        self.opened.open();
    }
}

impl AfterOpen {
    /// Nothing to wait for, as a headless runtime starts.
    pub fn immediate() -> Self {
        Self::default()
    }

    /// A gate shut until its opener opens it, as the desktop's first screen does.
    pub fn gate() -> (Self, Opener) {
        let opened = Arc::new(Latch::default());
        (
            Self {
                opened: Some(opened.clone()),
            },
            Opener { opened },
        )
    }

    /// Over once the first screen is shown.
    pub async fn opened(&self) {
        if let Some(opened) = &self.opened {
            opened.wait().await;
        }
    }
}

/// The gate as the registry sees it, for work that starts as it opens: something waits there from that moment on.
impl Waiting for AfterOpen {
    fn waiting(&self) -> usize {
        usize::from(self.opened.as_ref().is_none_or(|opened| opened.is_open()))
    }

    fn key(&self) -> usize {
        self.opened
            .as_ref()
            .map_or(0, |opened| Arc::as_ptr(opened) as usize)
    }
}

/// `work`, once the first screen is shown. Interrupted while it waits, it never starts.
pub async fn after_open<F: Future>(gate: &AfterOpen, work: F) -> F::Output {
    gate.opened().await;
    work.await
}

/// `work`, as a stage of the launch: kept in runtime.log, its start and how it ended, with how long it took, even where
/// a launch stops partway. No profile paths or account data.
pub async fn startup<F>(clock: &SharedClock, stage: &str, work: F) -> F::Output
where
    F: Future,
    F::Output: Outcome,
{
    let began = clock.now_millis();
    tracing::info!(stage, phase = "start", at_ms = began, "Startup");
    let mut ended = Ended {
        clock,
        stage,
        began,
        phase: "failed",
    };
    let done = work.await;
    if done.failure().is_none() {
        ended.phase = "done";
    }
    drop(ended);
    done
}

/// A stage's end said however it ends: failed where it is dropped before it is over.
struct Ended<'a> {
    clock: &'a SharedClock,
    stage: &'a str,
    began: i64,
    phase: &'static str,
}

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        let ended = self.clock.now_millis();
        tracing::info!(
            stage = self.stage,
            phase = self.phase,
            duration_ms = ended - self.began,
            at_ms = ended,
            "Startup"
        );
    }
}
