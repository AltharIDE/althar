//! What happens now in a workspace, apart from its logs (the renderer's `client.watchLive({ deltas: true })`): an agent's
//! words as they stream, what its commands print, what Althar and it leave running, how full its context is. Nothing of
//! it is kept, so it is heard only while listened to: a watch that ends or breaks starts again a moment later, and what
//! streamed meanwhile is the store's to show once it lands.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_contract::{HeardLiveLaneEvent, WatchLivePayload, calls};
use althar_store::sync::{Runtime, Tasks};
use indexmap::IndexMap;

use crate::connected::Connected;
use crate::reads::Feed;
use crate::reads::feed::Heard;

/// How long before a broken watch picks up again, in milliseconds.
pub const REWATCH_AFTER: u64 = 1_000;

/// How many messages are held whole as they stream: more than the runtime keeps for a watch, so any it sends what was
/// added to is here.
const STREAMED_KEPT: usize = 256;

/// A message as it streams, whole again, from a watch that sends what was added to it: each item's text as far as it
/// came, for one run of the watch.
#[derive(Default)]
pub struct Whole {
    texts: IndexMap<String, String>,
}

impl Whole {
    /// The event whole; none where what came before it never came on this watch, so there is nothing to add it to.
    pub fn of(&mut self, event: HeardLiveLaneEvent) -> Option<HeardLiveLaneEvent> {
        let HeardLiveLaneEvent::Streaming(mut streaming) = event else {
            return Some(event);
        };
        let Some(offset) = streaming.offset.take() else {
            return Some(HeardLiveLaneEvent::Streaming(streaming));
        };
        let before = self.texts.shift_remove(&streaming.item_id);
        let before = if offset == 0 {
            String::new()
        } else {
            // An offset counts as JavaScript counts a text's length.
            let before = before?;
            if before.encode_utf16().count() as i64 != offset {
                self.texts.insert(streaming.item_id.clone(), before);
                return None;
            }
            before
        };
        streaming.text.insert_str(0, &before);
        self.texts
            .insert(streaming.item_id.clone(), streaming.text.clone());
        if self.texts.len() > STREAMED_KEPT {
            self.texts.shift_remove_index(0);
        }
        Some(HeardLiveLaneEvent::Streaming(streaming))
    }
}

type Listener = Rc<dyn Fn(&HeardLiveLaneEvent)>;

/// Who listens to what happens now in a workspace. Clones are the same.
#[derive(Clone, Default)]
pub struct LiveLane {
    inner: Rc<Inner>,
}

#[derive(Default)]
struct Inner {
    next: Cell<u64>,
    listeners: RefCell<Vec<(u64, Listener)>>,
}

/// A listener, let go of as this is dropped.
#[must_use = "dropping it stops listening"]
pub struct Hearing {
    lane: LiveLane,
    id: u64,
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.lane
            .inner
            .listeners
            .borrow_mut()
            .retain(|(id, _)| *id != self.id);
    }
}

impl LiveLane {
    pub fn new() -> LiveLane {
        LiveLane::default()
    }

    /// Calls `listener` with everything heard from now on, each message whole.
    pub fn listen(&self, listener: impl Fn(&HeardLiveLaneEvent) + 'static) -> Hearing {
        let id = self.inner.next.get() + 1;
        self.inner.next.set(id);
        self.inner
            .listeners
            .borrow_mut()
            .push((id, Rc::new(listener)));
        Hearing {
            lane: self.clone(),
            id,
        }
    }

    /// Tells whoever listens. One that stops listening meanwhile isn't told after.
    pub fn heard(&self, event: &HeardLiveLaneEvent) {
        let listeners = self.inner.listeners.borrow().clone();
        for (id, listener) in listeners {
            let still = self
                .inner
                .listeners
                .borrow()
                .iter()
                .any(|(one, _)| *one == id);
            if still {
                listener(event);
            }
        }
    }
}

/// What the feed, which keeps the reads beside the store current, hears of an event; none for one of a kind this client
/// doesn't know.
fn feed_hears(event: &HeardLiveLaneEvent) -> Option<Heard> {
    let of = |thread_id: Option<&str>| {
        Some(Heard::Other {
            thread_id: thread_id.map(str::to_owned),
        })
    };
    match event {
        HeardLiveLaneEvent::Streaming(event) => of(Some(&event.thread_id)),
        HeardLiveLaneEvent::Context(event) => of(Some(&event.thread_id)),
        HeardLiveLaneEvent::Background(event) => of(Some(&event.thread_id)),
        HeardLiveLaneEvent::Output(event) => of(Some(&event.thread_id)),
        HeardLiveLaneEvent::Launches(event) => Some(Heard::Launches {
            project_id: event.project_id.clone(),
        }),
        HeardLiveLaneEvent::PlanUsage(event) => Some(Heard::PlanUsage(event.usage.clone())),
        HeardLiveLaneEvent::CloudAccount(_) => Some(Heard::CloudAccount),
        HeardLiveLaneEvent::Unknown(_) => None,
        _ => of(None),
    }
}

/// Watches what happens now through `connected`'s client for as long as `tasks` runs, telling `feed` and `lane`: again a
/// moment after it ends, on whichever connection is open then.
pub fn follow(connected: Connected, feed: Feed, lane: LiveLane, runtime: &Runtime, tasks: &Tasks) {
    let clock = runtime.clock.clone();
    let _ = tasks.spawn(async move {
        loop {
            if let Some(client) = connected.client() {
                let mut watch = client.subscribe::<calls::WatchLive>(WatchLivePayload {
                    deltas: Some(true),
                    ..WatchLivePayload::default()
                });
                // The client is let go: a watch never keeps a connection open that whoever connects it has dropped.
                drop(client);
                feed.watch_started();
                let mut whole = Whole::default();
                while let Some(Ok(events)) = watch.next_chunk().await {
                    for event in events {
                        let Some(event) = whole.of(event) else {
                            continue;
                        };
                        let Some(heard) = feed_hears(&event) else {
                            continue;
                        };
                        feed.heard(&heard);
                        lane.heard(&event);
                    }
                }
            }
            clock.sleep(REWATCH_AFTER).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use althar_contract::HeardEventStreaming;
    use serde_json::json;

    fn said(item: &str, text: &str, offset: Option<i64>) -> HeardLiveLaneEvent {
        let mut event = json!({
            "_tag": "Streaming", "threadId": "thr_1", "itemId": item, "agentId": "codex",
            "kind": "agent_message", "sequence": 3, "text": text,
        });
        if let Some(offset) = offset {
            event["offset"] = json!(offset);
        }
        serde_json::from_value(event).expect("an event")
    }

    fn text(event: Option<HeardLiveLaneEvent>) -> Option<String> {
        match event? {
            HeardLiveLaneEvent::Streaming(HeardEventStreaming { text, offset, .. }) => {
                assert_eq!(offset, None, "whole, it says no offset");
                Some(text)
            }
            _ => None,
        }
    }

    #[test]
    fn makes_each_message_whole_again_from_what_was_added_to_it() {
        let mut whole = Whole::default();
        assert_eq!(
            text(whole.of(said("i1", "Héllo", Some(0)))).as_deref(),
            Some("Héllo")
        );
        assert_eq!(
            text(whole.of(said("i2", "Other", Some(0)))).as_deref(),
            Some("Other")
        );
        assert_eq!(
            text(whole.of(said("i1", " there", Some(5)))).as_deref(),
            Some("Héllo there")
        );
        // What came before it never came on this watch.
        assert_eq!(text(whole.of(said("i3", "tail", Some(4)))), None);
        assert_eq!(text(whole.of(said("i1", "gap", Some(40)))), None);
        // It goes on from what did come, and a message sent whole starts again.
        assert_eq!(
            text(whole.of(said("i1", "!", Some(11)))).as_deref(),
            Some("Héllo there!")
        );
        assert_eq!(
            text(whole.of(said("i1", "Anew", None))).as_deref(),
            Some("Anew")
        );
    }

    #[test]
    fn tells_who_listens_until_they_stop() {
        let lane = LiveLane::new();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hears = heard.clone();
        let hearing = lane.listen(move |event| hears.borrow_mut().push(text(Some(event.clone()))));
        lane.heard(&said("i1", "one", None));
        drop(hearing);
        lane.heard(&said("i1", "two", None));
        assert_eq!(*heard.borrow(), vec![Some("one".to_owned())]);
    }
}
