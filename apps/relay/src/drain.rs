//! How a node goes away (PROTOCOL.md §3.9). On `SIGTERM` its readiness check fails at once and it carries on
//! serving for `drain_grace`, while DNS and any balancer stop sending to it. Then it stops accepting connections,
//! and tells every link `draining`: their homes link again elsewhere, and no new stream opens on them. What is in
//! flight carries on until nothing is left, or until `drain_timeout`, when the node closes everything and stops.

use std::{sync::Arc, time::Duration};

use tokio::{sync::watch, time::Instant};
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::node::Node;

/// Where a node is in its life, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// Ready, and taking connections.
    Serving,
    /// Told to go: not ready, still taking connections for the grace period.
    Leaving,
    /// No longer taking connections; links told `draining`.
    Draining,
    /// Everything closed.
    Stopped,
}

/// The node's phase, and the signal to start leaving.
#[derive(Debug)]
pub struct Lifecycle {
    phase: watch::Sender<Phase>,
    requested: CancellationToken,
}

impl Default for Lifecycle {
    fn default() -> Self {
        Self {
            phase: watch::Sender::new(Phase::Serving),
            requested: CancellationToken::new(),
        }
    }
}

impl Lifecycle {
    /// The phase now.
    pub fn phase(&self) -> Phase {
        *self.phase.borrow()
    }

    /// Whether the readiness check passes.
    pub fn ready(&self) -> bool {
        self.phase() == Phase::Serving
    }

    /// Starts the node leaving, as `SIGTERM` does. Asking twice changes nothing.
    pub fn request_drain(&self) {
        self.requested.cancel();
    }

    /// Resolves once the node has reached `phase`.
    pub async fn reached(&self, phase: Phase) {
        let mut watching = self.phase.subscribe();
        // The sender lives as long as the lifecycle, so this only ends by reaching the phase.
        let _ = watching.wait_for(|now| *now >= phase).await;
    }

    fn set(&self, phase: Phase) {
        self.phase.send_replace(phase);
    }
}

/// Waits for the signal to leave, then takes the node through its phases to a stop.
pub async fn run(node: Arc<Node>) {
    tokio::select! {
        () = node.lifecycle.requested.cancelled() => {}
        () = node.stop.cancelled() => {
            node.lifecycle.set(Phase::Stopped);
            return;
        }
    }
    let settings = node.config.drain;
    info!(
        grace_seconds = settings.grace.as_secs(),
        "leaving: readiness fails; still serving for the grace period"
    );
    node.lifecycle.set(Phase::Leaving);
    node.metrics.ready.set(0);
    tokio::select! {
        () = tokio::time::sleep(settings.grace) => {}
        () = node.stop.cancelled() => {}
    }
    info!(
        links = node.router.count(),
        timeout_seconds = settings.timeout.as_secs(),
        "draining: no new connections; links told to go",
    );
    node.lifecycle.set(Phase::Draining);
    node.metrics.draining.set(1);
    for link in node.router.links() {
        link.drain();
    }
    let deadline = Instant::now() + settings.timeout;
    while !node.stop.is_cancelled() && Instant::now() < deadline {
        // A link welcomed before the node began leaving may still be starting: it holds its place until it is up,
        // and is told `draining` then.
        let places = node.router.held_and_reserved();
        if node.metrics.links.get() == 0 && places == 0 && node.metrics.streams.get() == 0 {
            break;
        }
        let rest = deadline.saturating_duration_since(Instant::now());
        tokio::time::sleep(rest.min(Duration::from_millis(100))).await;
    }
    info!(
        links = node.metrics.links.get(),
        streams = node.metrics.streams.get(),
        "stopping: closing what's left",
    );
    node.lifecycle.set(Phase::Stopped);
    node.stop.cancel();
}
