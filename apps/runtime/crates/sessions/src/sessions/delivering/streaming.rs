//! What an agent is writing as it writes it, for the clients that watch: the message so far whole, at most every
//! `STREAM_EVERY`, and once more after its last piece, so a long one doesn't cost the square of its length on the way. So
//! goes each command's output that grew, as its last lines.

use std::time::Duration;

use althar_domain::ThreadItemKind;
use althar_rt_store::Live;
use althar_rt_store::items::recorder::Recorder;
use althar_rt_store::live::{LiveEvent, StreamKind, Streaming};

use super::super::running::Running;
use crate::state::limits::STREAM_EVERY;

/// A turn's words on their way to watching clients.
pub(super) struct Stream {
    live: Live,
    thread_id: String,
    agent_id: String,
    items: Recorder,
    /// When they last went, in milliseconds; and when what came since goes, where something did.
    sent_at: Option<i64>,
    due: Option<i64>,
}

impl Stream {
    pub fn new(live: Live, running: &Running, items: Recorder) -> Self {
        Self {
            live,
            thread_id: running.thread_id().to_owned(),
            agent_id: running.agent.id.clone(),
            items,
            sent_at: None,
            due: None,
        }
    }

    /// How long until what came since the last goes; none where nothing did.
    pub fn trailing(&self, now: i64) -> Option<Duration> {
        let left = self.due? - now;
        Some(Duration::from_millis(left.max(0).unsigned_abs()))
    }

    /// More came: it goes now, or once it is time.
    pub fn heard(&mut self, now: i64) {
        let every = i64::try_from(STREAM_EVERY.as_millis()).unwrap_or(i64::MAX);
        match self
            .sent_at
            .map(|sent| sent + every)
            .filter(|next| *next > now)
        {
            Some(next) => self.due = Some(next),
            None => self.send(now),
        }
    }

    /// Sends all as far as it has come.
    pub fn send(&mut self, now: i64) {
        self.sent_at = Some(now);
        self.due = None;
        if let Some(open) = self.items.current() {
            let kind = match open.kind {
                ThreadItemKind::AgentThought => StreamKind::Thought,
                _ => StreamKind::Message,
            };
            self.live.tell(LiveEvent::Streaming(Streaming {
                thread_id: self.thread_id.clone(),
                item_id: open.id,
                sequence: open.sequence,
                kind,
                agent_id: self.agent_id.clone(),
                text: open.text.into(),
            }));
        }
        for output in self.items.outputs_so_far() {
            self.live.tell(LiveEvent::Output {
                thread_id: self.thread_id.clone(),
                item_id: output.item_id,
                text: output.text.into(),
                dropped: output.dropped,
            });
        }
    }
}
