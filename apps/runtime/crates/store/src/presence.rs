//! Who is looking at what (packages/runtime/src/store/instance/presence.ts): each connection's place, as its client last
//! said it, kept in memory and never in the store or a log. It is told on Live as it changes, so every watch of what happens
//! now hears it, and a watch that begins is told every one there is. A presence goes with its connection, or once it isn't
//! said again within [`PRESENCE_LASTS`]: a client that stops without closing, as a phone put away does, isn't said to be
//! looking for long.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, First, Scope};

use crate::live::{Live, LiveEvent};

/// How long a presence lasts unless it is said again (packages/contracts/src/api/workspace.ts).
pub const PRESENCE_LASTS: Duration = Duration::from_secs(60);

/// How often presences not said again in time are let go: what one outlives its time by, at most.
pub const PRESENCE_SWEEP: Duration = Duration::from_secs(5);

/// Where somebody looks: a thread, with its project and the task it is of; a project; or, with none, the workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub project_id: Option<String>,
    pub thread_id: Option<String>,
    pub task_id: Option<String>,
}

/// Where a connection's person is looking now, by the connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Present {
    /// The connection.
    pub id: Arc<str>,
    pub actor_id: String,
    pub device_id: String,
    /// None once it went.
    pub at: Option<Place>,
}

/// A connection open now.
struct Looking {
    /// The order it came in, which a watch is told them by.
    order: u64,
    /// Where its person looks, and until when that lasts unless said again; none before it is said.
    said: Option<(Present, i64)>,
}

#[derive(Default)]
struct Kept {
    open: BTreeMap<Arc<str>, Looking>,
    came: u64,
}

struct Shared {
    live: Live,
    background: Background,
    /// Held as each change is told, so they are heard in the order they were made.
    kept: Mutex<Kept>,
}

/// Who is looking at what. Cloning it shares it.
#[derive(Clone)]
pub struct Presence(Arc<Shared>);

/// A connection, for as long as it is open: dropped, its presence goes, told where it had one.
pub struct Connected {
    presence: Presence,
    id: Arc<str>,
}

impl Drop for Connected {
    fn drop(&mut self) {
        let mut kept = self.presence.kept();
        let gone = kept.open.remove(&self.id);
        if let Some((present, _)) = gone.and_then(|looking| looking.said) {
            self.presence.tell_gone(present);
        }
    }
}

impl Presence {
    /// Nobody looking yet; those not said again in time go, until `scope` closes.
    pub fn begin(live: Live, background: &Background, scope: &Scope) -> Self {
        let presence = Self(Arc::new(Shared {
            live,
            background: background.clone(),
            kept: Mutex::default(),
        }));
        let sweeping = presence.clone();
        background.every(
            "Presence.lapse",
            scope,
            PRESENCE_SWEEP,
            First::Now,
            move || {
                sweeping.lapse();
                std::future::ready(Ok::<_, std::convert::Infallible>(()))
            },
        );
        presence
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now_millis(&self) -> i64 {
        self.0.background.clock().now_millis()
    }

    fn tell_gone(&self, present: Present) {
        let gone = Present {
            at: None,
            ..present
        };
        self.0.live.tell(LiveEvent::Presence(gone));
    }

    /// A connection opened, by an id of its own.
    pub fn connected(&self, id: Arc<str>) -> Connected {
        let mut kept = self.kept();
        kept.came += 1;
        let looking = Looking {
            order: kept.came,
            said: None,
        };
        kept.open.insert(id.clone(), looking);
        drop(kept);
        Connected {
            presence: self.clone(),
            id,
        }
    }

    /// A connection's person looks here now, for [`PRESENCE_LASTS`] from now: told only where it moved, and not once the
    /// connection has closed.
    pub fn say(&self, id: &str, actor_id: &str, device_id: &str, at: Place) {
        let until = self.now_millis() + PRESENCE_LASTS.as_millis() as i64;
        let mut kept = self.kept();
        let Some(id) = kept.open.get_key_value(id).map(|(id, _)| id.clone()) else {
            return;
        };
        let present = Present {
            id: id.clone(),
            actor_id: actor_id.to_owned(),
            device_id: device_id.to_owned(),
            at: Some(at),
        };
        let Some(looking) = kept.open.get_mut(&id) else {
            return;
        };
        let before = looking.said.replace((present.clone(), until));
        // Said again where it was, it only lasts longer: nobody is told what they know.
        if before.is_none_or(|(before, _)| before.at != present.at) {
            self.0.live.tell(LiveEvent::Presence(present));
        }
    }

    /// Every presence there is now, as a watch that begins is told them.
    pub fn now(&self) -> Vec<Present> {
        let kept = self.kept();
        let mut open: Vec<&Looking> = kept.open.values().collect();
        open.sort_by_key(|looking| looking.order);
        let said = open.into_iter().filter_map(|looking| looking.said.as_ref());
        said.map(|(present, _)| present.clone()).collect()
    }

    /// Lets go of those not said again in time.
    fn lapse(&self) {
        let now = self.now_millis();
        let over = |looking: &mut Looking| looking.said.take_if(|(_, until)| *until <= now);
        let mut kept = self.kept();
        let gone: Vec<_> = kept.open.values_mut().filter_map(over).collect();
        for (present, _) in gone {
            self.tell_gone(present);
        }
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::background::Listening;
    use althar_kit::clock::SteppedClock;

    use super::*;

    fn at(thread_id: &str) -> Place {
        Place {
            thread_id: Some(thread_id.to_owned()),
            ..Place::default()
        }
    }

    fn heard(listening: &Listening<LiveEvent>) -> Vec<(String, Option<String>)> {
        listening
            .clear()
            .into_iter()
            .map(|event| match event {
                LiveEvent::Presence(present) => (
                    present.id.to_string(),
                    present.at.map(|at| at.thread_id.unwrap_or_default()),
                ),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[tokio::test]
    async fn tells_who_moved_and_who_went() {
        let clock = SteppedClock::new();
        let background = Background::new(clock.shared());
        let scope = Scope::new();
        let live = Live::new();
        let told = live.listen();
        let presence = Presence::begin(live, &background, &scope);
        let (one, two) = (
            presence.connected("one".into()),
            presence.connected("two".into()),
        );
        presence.say("two", "person", "mac", at("a"));
        presence.say("one", "person", "mac", at("a"));
        // Said again where it is, it only lasts longer.
        presence.say("one", "person", "mac", at("a"));
        presence.say("one", "person", "mac", at("b"));
        let some = |id: &str, at: &str| (id.to_owned(), Some(at.to_owned()));
        assert_eq!(
            heard(&told),
            [some("two", "a"), some("one", "a"), some("one", "b")]
        );
        // A watch that begins is told each, in the order they came.
        let now = presence.now();
        assert_eq!(
            now.iter().map(|one| &*one.id).collect::<Vec<_>>(),
            ["one", "two"]
        );
        drop(one);
        assert_eq!(heard(&told), [("one".to_owned(), None)]);
        // One that closed says nothing more.
        presence.say("one", "person", "mac", at("c"));
        assert_eq!(heard(&told), []);
        drop(two);
        drop(presence);
        scope.close().await;
    }

    #[tokio::test]
    async fn lets_go_of_one_not_said_again_in_time() {
        let clock = SteppedClock::new();
        let background = Background::new(clock.shared());
        let scope = Scope::new();
        let live = Live::new();
        let told = live.listen();
        let presence = Presence::begin(live, &background, &scope);
        let connection = presence.connected("phone".into());
        presence.say("phone", "person", "phone", at("a"));
        heard(&told);
        background.settled().await;
        clock.advance(PRESENCE_LASTS - PRESENCE_SWEEP).await;
        background.settled().await;
        assert_eq!(heard(&told), []);
        clock.advance(PRESENCE_SWEEP).await;
        background.settled().await;
        assert_eq!(heard(&told), [("phone".to_owned(), None)]);
        // It had none left to go, and says where it looks again.
        presence.say("phone", "person", "phone", at("a"));
        assert_eq!(heard(&told).len(), 1);
        drop(connection);
        scope.close().await;
    }
}
