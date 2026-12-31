//! What the workspace says on a worker's stream, in order. What it says of its own goes at once, as many frames ahead of the
//! worker's reading as [`MOST_WAITING`]: one that leaves more unread isn't reading them. What there is much of, a checkout or a
//! file, takes a turn for each frame, so it never crowds the rest out.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll};

use bytes::Bytes;
use futures_util::Stream;
use prost::Message;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tonic::Status;

use crate::protocol::wire::{self, agent_home_frame};

const MOST_WAITING: usize = 1_024;
/// How many frames of what there is much of wait at once.
const TURNS: usize = 16;

struct Item {
    /// None as the stream ends.
    said: Option<Result<Bytes, Status>>,
    _turn: Option<Turn>,
}

/// A turn to say one frame of much.
pub(crate) struct Turn(
    #[allow(dead_code, reason = "held until the frame is read")] OwnedSemaphorePermit,
);

/// Where a stream's frames are said.
#[derive(Clone)]
pub(crate) struct Outbox {
    items: mpsc::UnboundedSender<Item>,
    waiting: Arc<AtomicUsize>,
    turns: Arc<Semaphore>,
}

impl Outbox {
    pub(crate) fn new() -> (Self, Frames) {
        let (items, heard) = mpsc::unbounded_channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let outbox = Self {
            items,
            waiting: waiting.clone(),
            turns: Arc::new(Semaphore::new(TURNS)),
        };
        (outbox, Frames { heard, waiting })
    }

    /// Says a frame: false where the worker isn't reading them.
    #[must_use]
    pub(crate) fn say(&self, payload: agent_home_frame::Payload) -> bool {
        self.waiting.load(Ordering::Relaxed) < MOST_WAITING && {
            self.put(payload, None);
            true
        }
    }

    /// Waits for a turn; none once the stream has ended.
    pub(crate) async fn turn(&self) -> Option<Turn> {
        self.turns.clone().acquire_owned().await.ok().map(Turn)
    }

    pub(crate) fn say_in(&self, turn: Turn, payload: agent_home_frame::Payload) {
        self.put(payload, Some(turn));
    }

    fn put(&self, payload: agent_home_frame::Payload, turn: Option<Turn>) {
        let payload = Some(payload);
        let frame = wire::AgentHomeFrame { payload }.encode_to_vec();
        self.item(Some(Ok(frame.into())), turn);
    }

    fn item(&self, said: Option<Result<Bytes, Status>>, turn: Option<Turn>) {
        self.waiting.fetch_add(1, Ordering::Relaxed);
        // Its worker went: what it would have heard is let go.
        let _ = self.items.send(Item { said, _turn: turn });
    }

    /// Ends the stream after what was said, for this reason, or for none.
    pub(crate) fn end(&self, why: Option<Status>) {
        self.turns.close();
        self.item(why.map(Err), None);
    }

    /// Over once the worker's end is gone.
    pub(crate) async fn gone(&self) {
        self.items.closed().await;
    }
}

/// The frames said, as gRPC takes them.
pub struct Frames {
    heard: mpsc::UnboundedReceiver<Item>,
    waiting: Arc<AtomicUsize>,
}

impl Stream for Frames {
    type Item = Result<Bytes, Status>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.heard.poll_recv(context).map(|item| {
            self.waiting.fetch_sub(1, Ordering::Relaxed);
            item.and_then(|item| item.said)
        })
    }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;

    use super::*;

    fn stop() -> agent_home_frame::Payload {
        agent_home_frame::Payload::Stop(wire::AgentRunStop::default())
    }

    #[tokio::test]
    async fn a_worker_that_doesnt_read_is_known_and_much_never_crowds_out_the_rest() {
        let (outbox, mut frames) = Outbox::new();
        for _ in 0..TURNS {
            let turn = outbox.turn().await.unwrap();
            outbox.say_in(turn, stop());
        }
        let late = tokio::time::timeout(std::time::Duration::from_millis(20), outbox.turn()).await;
        assert!(late.is_err());
        assert!(outbox.say(stop()));
        frames.next().await.unwrap().unwrap();
        assert!(outbox.turn().await.is_some());
        while outbox.say(stop()) {}
        assert_eq!(outbox.waiting.load(Ordering::Relaxed), MOST_WAITING);
        outbox.end(Some(Status::cancelled("over")));
        assert!(outbox.turn().await.is_none());
        let heard: Vec<_> = frames.by_ref().take(MOST_WAITING + 1).collect().await;
        assert!(heard.last().unwrap().is_err());
    }
}
