//! What a helper agent of a kept run says (its lead's conversation among them), kept for its home through a stream that
//! ends, as when the connection drops: said again from where the home's copy stops once the home takes the run up on a
//! stream again, so the conversation carries on whole. What the home sent it is counted, for the home to send again
//! what came after.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use tokio::sync::{mpsc, watch};

use crate::wire::AgentWorkerFrame;

/// What of a helper's output is kept after it went, for a home whose stream lost the last of it on the way.
pub(crate) const RESENDABLE: usize = 4 * 1024 * 1024;
/// What of it is held unsent while no stream takes it: the helper waits to say more once there is this much. Less than
/// its home keeps unread of a lead's output (LEAD_BUFFER_BYTES in the runtime), so all it held goes at once when it is
/// taken up again.
pub(crate) const HELD: usize = 4 * 1024 * 1024;

/// A helper's output, from `start`, counted from its first byte: what went to the home as far as `sent`, then what
/// hasn't yet.
#[derive(Default)]
pub(crate) struct Said {
    start: u64,
    bytes: VecDeque<u8>,
    sent: u64,
}

impl Said {
    fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }

    /// How much it holds that hasn't gone.
    pub(crate) fn unsent(&self) -> usize {
        usize::try_from(self.end() - self.sent).unwrap_or(usize::MAX)
    }

    pub(crate) fn take(&mut self, data: &[u8]) {
        self.bytes.extend(data);
    }

    /// The next piece to go, at most `most` bytes: none where all has.
    pub(crate) fn next(&self, most: usize) -> Option<Vec<u8>> {
        let from = usize::try_from(self.sent - self.start).ok()?;
        if from >= self.bytes.len() {
            return None;
        }
        let to = (from + most).min(self.bytes.len());
        Some(self.bytes.range(from..to).copied().collect())
    }

    /// `count` more bytes went: what is RESENDABLE behind them stays, anything older goes.
    pub(crate) fn went(&mut self, count: usize) {
        self.sent = (self.sent + count as u64).min(self.end());
        let keep_from = self.sent.saturating_sub(RESENDABLE as u64);
        if keep_from > self.start {
            let gone = usize::try_from(keep_from - self.start).unwrap_or(self.bytes.len());
            self.bytes.drain(..gone.min(self.bytes.len()));
            self.start = keep_from;
        }
    }

    /// Goes again from `received`, as far as the home's copy goes: false where that isn't kept, being more than went or
    /// older than what it keeps.
    pub(crate) fn again_from(&mut self, received: u64) -> bool {
        if received < self.start || received > self.sent {
            return false;
        }
        self.sent = received;
        true
    }
}

/// Where a kept helper's words go: the stream its home takes it up on now, none while there is none; and what of them,
/// and of what its home sent it, it has.
pub(crate) struct HelperLink {
    said: Mutex<Said>,
    input: AtomicU64,
    to: watch::Sender<Option<mpsc::Sender<AgentWorkerFrame>>>,
    /// Its serving ended: nothing more of it goes, and it isn't taken up again.
    ended: AtomicBool,
    /// Its home has its end, and all it said before it: nothing of it need go again.
    heard: watch::Sender<bool>,
}

impl HelperLink {
    pub(crate) fn new(to: mpsc::Sender<AgentWorkerFrame>) -> Arc<Self> {
        Arc::new(Self {
            said: Mutex::default(),
            input: AtomicU64::new(0),
            to: watch::channel(Some(to)).0,
            ended: AtomicBool::new(false),
            heard: watch::channel(false).0,
        })
    }

    pub(crate) fn said(&self) -> MutexGuard<'_, Said> {
        self.said
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Its home sent it `count` more bytes, taken to write to it.
    pub(crate) fn took(&self, count: usize) {
        self.input.fetch_add(count as u64, Ordering::Relaxed);
    }

    /// All its home sent it that it took.
    pub(crate) fn input_received(&self) -> u64 {
        self.input.load(Ordering::Relaxed)
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Option<mpsc::Sender<AgentWorkerFrame>>> {
        self.to.subscribe()
    }

    /// Its stream ended: what it says is held until another takes it.
    pub(crate) fn detach(&self) {
        self.to.send_replace(None);
    }

    /// Taken up on a stream: what it holds goes there, from where its home's copy stops (`Said::again_from`).
    pub(crate) fn attach(&self, to: mpsc::Sender<AgentWorkerFrame>) {
        self.to.send_replace(Some(to));
    }

    /// Its home says it has its end (`managed_ended`).
    pub(crate) fn heard_end(&self) {
        self.heard.send_replace(true);
    }

    /// Settles once its home says it has its end.
    pub(crate) async fn end_heard(&self) {
        let _ = self.heard.subscribe().wait_for(|heard| *heard).await;
    }

    pub(crate) fn end(&self) {
        self.ended.store(true, Ordering::Relaxed);
        self.to.send_replace(None);
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent_all(said: &mut Said) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(piece) = said.next(3) {
            said.went(piece.len());
            out.extend(piece);
        }
        out
    }

    #[test]
    fn goes_again_from_where_the_home_copy_stops() {
        let mut said = Said::default();
        said.take(b"hello, ");
        assert_eq!(sent_all(&mut said), b"hello, ");
        // Lost on the way: the home has only "hel". What it said meanwhile is held, then all of it goes again from there.
        said.take(b"world");
        assert_eq!(said.unsent(), 5);
        assert!(said.again_from(3));
        assert_eq!(sent_all(&mut said), b"lo, world");
        // More than went, or before what it keeps, can't be.
        assert!(!said.again_from(13));
        assert!(said.again_from(12));
        assert_eq!(said.next(8), None);
    }

    #[test]
    fn goes_to_the_stream_it_was_last_taken_up_on_until_it_ends() {
        let (first, _first_frames) = mpsc::channel(1);
        let link = HelperLink::new(first.clone());
        let stream = link.subscribe();
        assert!(
            stream
                .borrow()
                .as_ref()
                .is_some_and(|to| to.same_channel(&first))
        );
        link.said().take(b"hello");
        assert_eq!(link.said().unsent(), 5);
        // What the home sent it is counted, all of it.
        link.took(3);
        link.took(4);
        assert_eq!(link.input_received(), 7);
        // Its stream ended: it holds what it says until another takes it up.
        link.detach();
        assert!(stream.borrow().is_none());
        let (second, _second_frames) = mpsc::channel(1);
        link.attach(second.clone());
        assert!(
            stream
                .borrow()
                .as_ref()
                .is_some_and(|to| to.same_channel(&second))
        );
        assert!(!link.ended());
        link.end();
        assert!(link.ended());
        assert!(stream.borrow().is_none());
    }

    #[test]
    fn keeps_only_so_much_of_what_went() {
        let mut said = Said::default();
        said.take(&vec![1; RESENDABLE + 10]);
        while let Some(piece) = said.next(64 * 1024) {
            said.went(piece.len());
        }
        assert_eq!(said.start, 10);
        assert!(!said.again_from(9));
        assert!(said.again_from(10));
        assert_eq!(said.unsent(), RESENDABLE);
    }
}
