//! What is happening now, for one watch (the live lane; `streaming`, packages/runtime/src/api/workspace.ts, and
//! `watchedOf`, `newestOf` and `deltasFor`, packages/runtime/src/store/instance/live.ts): an agent's message or thought as
//! far as it has streamed, before the store has all of it; how full its context is, as it says; a command's output; what a
//! session has left running; the tasks a coordinator is drafting; what a project runs; what the plans have left; and who else is looking at what. Each is whole,
//! so a watch that falls behind is sent the newest of each, and nothing piles up for a window that stopped reading. With
//! `deltas`, a message comes as what was added since this watch last sent it, not whole every time to every window.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::SessionEvent;
use althar_kit::background::{Listening, Scope};
use althar_protocol::Caller;
use althar_rt_place::launches::{terminals, wire_of};
use althar_rt_read::looked_at;
use althar_rt_read::standing::line::left_running;
use althar_rt_store::drafts::{Draft, DraftStep};
use althar_rt_store::live::{LiveEvent, StreamKind, Streaming};
use althar_rt_store::presence::{Place, Present};
use althar_rt_store::{Lane, ReadError};
use althar_wire::generated::{
    Draft as WireDraft, DraftStep as WireStep, HeardEvent, HeardEventBackground,
    HeardEventCommands, HeardEventContext, HeardEventDrafting, HeardEventLaunches,
    HeardEventOutput, HeardEventPlanUsage, HeardEventPresence, HeardEventStreaming,
    HeardEventStreamingKind, HeardEventTerminals, HeardLiveLaneEvent, HeardLiveLaneEventCommands,
    HeardLiveLaneEventPlanUsage, Launch, PlanUsage, PresencePlace, SayPresencePayload,
    ShownTerminal,
};
use althar_wire::server::Answered;
use futures_util::{Stream, stream};
use tokio::sync::Notify;

use crate::errors::read_failed;
use crate::{Asked, Services};

/// How many messages a watch remembers how much of it sent, the latest: one streamed again after them is sent whole, as
/// the first time.
const SENT_KEPT: usize = 64;

/// Something a watch is sent, as it is held for it: made into what the wire has only as it goes.
#[derive(Clone)]
enum Watched {
    Live(LiveEvent),
    PlanUsage(Arc<PlanUsage>),
    /// A project's runs, all of them.
    Launches(String, Vec<Launch>),
    /// A project's terminals, all of them.
    Terminals(String, Vec<ShownTerminal>),
}

/// What a watched event is of: a newer one of the same thing says all it said, whole. None for what no client is sent.
fn key(event: &LiveEvent) -> Option<String> {
    Some(match event {
        LiveEvent::Streaming(streaming) => format!("Streaming:{}", streaming.item_id),
        LiveEvent::Output { item_id, .. } => format!("Output:{item_id}"),
        LiveEvent::Agent { thread_id, event } => match event.as_ref() {
            SessionEvent::CommandsSeen { .. } => format!("Commands:{thread_id}"),
            SessionEvent::ContextUsage { .. } => format!("Context:{thread_id}"),
            _ => return None,
        },
        LiveEvent::Background { thread_id, .. } => format!("Background:{thread_id}"),
        LiveEvent::Drafting { thread_id, .. } => format!("Drafting:{thread_id}"),
        LiveEvent::Presence(present) => format!("Presence:{}", present.id),
        LiveEvent::CloudAccount => "CloudAccount".to_owned(),
        _ => return None,
    })
}

/// The thread an event is on, which its watch may not see.
fn thread_of(event: &LiveEvent) -> Option<&str> {
    match event {
        LiveEvent::Streaming(Streaming { thread_id, .. })
        | LiveEvent::Output { thread_id, .. }
        | LiveEvent::Agent { thread_id, .. }
        | LiveEvent::Background { thread_id, .. }
        | LiveEvent::Drafting { thread_id, .. } => Some(thread_id),
        _ => None,
    }
}

/// What waits for a client: at most one of each thing, in the order each last changed.
#[derive(Default)]
struct Waiting {
    places: HashMap<String, u64>,
    events: BTreeMap<u64, (String, Watched)>,
    came: u64,
}

impl Waiting {
    fn put(&mut self, key: String, event: Watched) {
        self.came += 1;
        if let Some(before) = self.places.insert(key.clone(), self.came) {
            self.events.remove(&before);
        }
        self.events.insert(self.came, (key, event));
    }

    fn take(&mut self) -> Vec<Watched> {
        self.places.clear();
        let taken = std::mem::take(&mut self.events);
        taken.into_values().map(|(_, event)| event).collect()
    }
}

#[derive(Default)]
struct Held {
    waiting: Mutex<Waiting>,
    arrived: Notify,
}

impl Held {
    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn put(&self, key: String, event: Watched) {
        self.waiting().put(key, event);
        self.arrived.notify_one();
    }

    /// Everything that waits, at once: what changed longest ago first.
    async fn next(&self) -> Vec<Watched> {
        loop {
            let taken = self.waiting().take();
            if !taken.is_empty() {
                return taken;
            }
            self.arrived.notified().await;
        }
    }
}

/// What a connection sees of the workspace, as the feed shows it: a project not archived, and a thread in one, unless it is
/// another person's coordinator thread. Each place is looked up once; one that can't be read isn't seen.
struct Sight {
    services: Arc<Services>,
    caller: Arc<Caller>,
    seen: HashMap<String, bool>,
    /// The presences this watch was told of, in a place it sees: told again where one goes or moves out of sight.
    told: HashSet<Arc<str>>,
}

impl Sight {
    async fn sees(&mut self, thread_id: Option<&str>, project_id: Option<&str>) -> bool {
        let (key, thread) = match (thread_id, project_id) {
            (Some(thread), _) => (thread.to_owned(), true),
            (None, Some(project)) => (format!("project:{project}"), false),
            (None, None) => return true,
        };
        if let Some(seen) = self.seen.get(&key) {
            return *seen;
        }
        let (actor, of) = (self.caller.identity.actor_id.clone(), key.clone());
        let read = self
            .services
            .queries
            .read(Lane::Interactive, move |connection, _| {
                let found = match of.strip_prefix("project:") {
                    Some(project) if !thread => looked_at::project(connection, project),
                    _ => looked_at::thread(connection, &of),
                };
                Ok(found?.is_some_and(|found| found.seen_by(&actor)))
            });
        let Ok(seen) = read.await else {
            return false;
        };
        self.seen.insert(key, seen);
        seen
    }

    /// The event as this watch is sent it; none where it isn't.
    async fn shown(&mut self, event: LiveEvent) -> Option<LiveEvent> {
        if let LiveEvent::Presence(present) = event {
            return self.shown_presence(present).await.map(LiveEvent::Presence);
        }
        if event == LiveEvent::CloudAccount {
            return Some(event);
        }
        let thread = thread_of(&event)?.to_owned();
        self.sees(Some(&thread), None).await.then_some(event)
    }

    async fn shown_presence(&mut self, present: Present) -> Option<Present> {
        // Who this connection's own person is looking at, it knows.
        if present.id == self.caller.connection {
            return None;
        }
        let seen = match &present.at {
            Some(at) => {
                let (thread, project) = (at.thread_id.as_deref(), at.project_id.as_deref());
                self.sees(thread, project).await
            }
            None => false,
        };
        if seen {
            self.told.insert(present.id.clone());
            return Some(present);
        }
        // Gone, or moved where this connection doesn't see: told it went, where it was told of it.
        self.told.remove(&present.id).then_some(Present {
            at: None,
            ..present
        })
    }
}

/// How much of a message a watch sent: in bytes, and as JavaScript counts it, which `offset` is in.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Sent {
    bytes: usize,
    units: usize,
}

/// A message as it streams, for one watch that asked for deltas: what came after what this watch sent of it, from its
/// `offset`; whole the first time. A message's text only grows, so what was sent of it is how long it was.
#[derive(Default)]
struct Deltas(VecDeque<(String, Sent)>);

impl Deltas {
    /// What to send of it, and from where; none where nothing came since.
    fn of<'a>(&mut self, streaming: &'a Streaming) -> Option<(&'a str, usize)> {
        let text = streaming.text.as_ref();
        let place = (self.0.iter()).position(|(item, _)| *item == streaming.item_id);
        let before = place.and_then(|place| self.0.remove(place));
        let before = before.map(|(_, sent)| sent);
        // Cut only where a character ends: text that isn't what was sent goes whole.
        let goes_on =
            |before: &Sent| before.bytes < text.len() && text.is_char_boundary(before.bytes);
        let from = before
            .filter(goes_on)
            .unwrap_or(Sent { bytes: 0, units: 0 });
        let more = &text[from.bytes..];
        let sent = Sent {
            bytes: text.len(),
            units: from.units + more.encode_utf16().count(),
        };
        self.0.push_back((streaming.item_id.clone(), sent));
        if self.0.len() > SENT_KEPT {
            self.0.pop_front();
        }
        (before != Some(sent)).then_some((more, from.units))
    }
}

fn place(at: Place) -> PresencePlace {
    PresencePlace {
        project_id: at.project_id,
        task_id: at.task_id,
        thread_id: at.thread_id,
        extra: Default::default(),
    }
}

fn step_of(step: &DraftStep) -> WireStep {
    WireStep {
        agent_id: step.agent_id.clone(),
        effort: step.effort.clone(),
        model: step.model.clone(),
        extra: Default::default(),
    }
}

fn draft_of(draft: &Draft) -> WireDraft {
    WireDraft {
        brief: draft.brief,
        discarded: Some(draft.discarded),
        held: draft.held,
        key: draft.key.clone(),
        lead: draft.lead.as_ref().map(step_of),
        no_review: draft.no_review,
        planned: draft.planned,
        planning: draft.planning,
        preset: draft.preset.clone(),
        review: draft.review.as_ref().map(step_of),
        slug: draft.slug.clone(),
        task_id: draft.task_id.clone(),
        title: draft.title.clone(),
        unplanned: Some(draft.unplanned),
        extra: Default::default(),
    }
}

/// An event as the wire has it, to a watch that `deltas` where it asked for them; none where there is nothing of it to send.
fn on_the_wire(event: LiveEvent, deltas: Option<&mut Deltas>) -> Option<HeardLiveLaneEvent> {
    Some(match event {
        LiveEvent::Streaming(streaming) => {
            let (text, offset) = match deltas {
                Some(deltas) => {
                    let (text, offset) = deltas.of(&streaming)?;
                    (text.to_owned(), Some(offset as i64))
                }
                None => (streaming.text.as_ref().to_owned(), None),
            };
            HeardLiveLaneEvent::Streaming(HeardEventStreaming {
                tag: Default::default(),
                agent_id: streaming.agent_id,
                item_id: streaming.item_id,
                kind: match streaming.kind {
                    StreamKind::Message => HeardEventStreamingKind::AgentMessage,
                    StreamKind::Thought => HeardEventStreamingKind::AgentThought,
                },
                offset,
                sequence: streaming.sequence,
                text,
                thread_id: streaming.thread_id,
                extra: Default::default(),
            })
        }
        LiveEvent::Output {
            thread_id,
            item_id,
            text,
            dropped,
        } => HeardLiveLaneEvent::Output(HeardEventOutput {
            tag: Default::default(),
            dropped: (dropped as f64).into(),
            item_id,
            text: text.as_ref().to_owned(),
            thread_id,
            extra: Default::default(),
        }),
        LiveEvent::Agent { thread_id, event } => match event.as_ref() {
            SessionEvent::CommandsSeen { .. } => {
                HeardLiveLaneEvent::Commands(HeardLiveLaneEventCommands {
                    tag: Default::default(),
                    thread_id,
                    extra: Default::default(),
                })
            }
            SessionEvent::ContextUsage { used, size, .. } => {
                HeardLiveLaneEvent::Context(HeardEventContext {
                    tag: Default::default(),
                    size: (*size as f64).into(),
                    thread_id,
                    used: (*used as f64).into(),
                    extra: Default::default(),
                })
            }
            _ => return None,
        },
        LiveEvent::Background {
            thread_id,
            background,
        } => HeardLiveLaneEvent::Background(HeardEventBackground {
            tag: Default::default(),
            background: background.iter().map(left_running).collect(),
            thread_id,
            extra: Default::default(),
        }),
        LiveEvent::Drafting { thread_id, drafts } => {
            HeardLiveLaneEvent::Drafting(HeardEventDrafting {
                tag: Default::default(),
                drafts: drafts.iter().map(draft_of).collect(),
                thread_id,
                extra: Default::default(),
            })
        }
        LiveEvent::Presence(present) => HeardLiveLaneEvent::Presence(HeardEventPresence {
            tag: Default::default(),
            actor_id: present.actor_id,
            at: present.at.map(place),
            device_id: present.device_id,
            id: present.id.to_string(),
            extra: Default::default(),
        }),
        LiveEvent::CloudAccount => HeardLiveLaneEvent::CloudAccount(Default::default()),
        _ => return None,
    })
}

/// An event of the live lane as `Watch` and `WatchFrom` send it among their changes.
pub(crate) fn among_changes(event: HeardLiveLaneEvent) -> Option<HeardEvent> {
    Some(match event {
        HeardLiveLaneEvent::Streaming(event) => HeardEvent::Streaming(event),
        HeardLiveLaneEvent::Context(event) => HeardEvent::Context(event),
        HeardLiveLaneEvent::Commands(event) => HeardEvent::Commands(HeardEventCommands {
            tag: Default::default(),
            thread_id: event.thread_id,
            extra: event.extra,
        }),
        HeardLiveLaneEvent::Background(event) => HeardEvent::Background(event),
        HeardLiveLaneEvent::PlanUsage(event) => HeardEvent::PlanUsage(HeardEventPlanUsage {
            tag: Default::default(),
            usage: event.usage,
            extra: event.extra,
        }),
        HeardLiveLaneEvent::Launches(event) => HeardEvent::Launches(event),
        HeardLiveLaneEvent::Terminals(event) => HeardEvent::Terminals(event),
        HeardLiveLaneEvent::Output(event) => HeardEvent::Output(event),
        HeardLiveLaneEvent::Presence(event) => HeardEvent::Presence(event),
        HeardLiveLaneEvent::Drafting(event) => HeardEvent::Drafting(event),
        HeardLiveLaneEvent::CloudAccount(_) => HeardEvent::CloudAccount(Default::default()),
        _ => return None,
    })
}

/// One watch of the live lane, for as long as its stream is held.
struct Watching {
    held: Arc<Held>,
    deltas: Option<Deltas>,
    /// What hears for it runs here: let go of with it.
    _scope: Scope,
}

impl Watching {
    /// Begins to hear: listening first, then who is looking now, so nothing between is missed, and a newer one of each
    /// takes its place.
    fn begin(services: Arc<Services>, caller: Arc<Caller>, deltas: bool) -> Self {
        let scope = services.watches.child();
        let held = Arc::<Held>::default();
        let (said, usage): (Listening<LiveEvent>, _) =
            (services.live.listen(), services.agents.plan_usage.told());
        let mut runs = services.launches.watch();
        let mut terminals = services.terminals.watch();
        let present = services.presence.now().into_iter();
        let now: Vec<LiveEvent> = (services.live.drafting().into_iter())
            .chain(present.map(LiveEvent::Presence))
            .collect();
        let background = services.background.clone();
        let mut sight = Sight {
            services,
            caller,
            seen: HashMap::new(),
            told: HashSet::new(),
        };
        let hears = held.clone();
        background.run("Watch.live", &scope, move |looping| async move {
            for event in now {
                if let (Some(key), Some(event)) = (key(&event), sight.shown(event).await) {
                    hears.put(key, Watched::Live(event));
                }
            }
            while let Ok(event) = looping.take(&said).await {
                let round = async {
                    let Some(key) = key(&event) else { return };
                    if let Some(event) = sight.shown(event).await {
                        hears.put(key, Watched::Live(event));
                    }
                };
                looping.round(round).await;
            }
        });
        let hears = held.clone();
        background.run("Watch.planUsage", &scope, move |looping| async move {
            while let Ok(usage) = looping.take(&usage).await {
                let round = async { hears.put("PlanUsage".to_owned(), Watched::PlanUsage(usage)) };
                looping.round(round).await;
            }
        });
        let hears = held.clone();
        background.run("Watch.launches", &scope, move |looping| async move {
            loop {
                let changed = runs.next().await;
                let round = async {
                    for (project, runs) in changed {
                        let runs = runs.iter().map(wire_of).collect();
                        hears.put(
                            format!("Launches:{project}"),
                            Watched::Launches(project, runs),
                        );
                    }
                };
                looping.round(round).await;
            }
        });
        let hears = held.clone();
        background.run("Watch.terminals", &scope, move |looping| async move {
            loop {
                let changed = terminals.next().await;
                let round = async {
                    for (project, all) in changed {
                        let all = all.iter().map(terminals::wire_of).collect();
                        let key = format!("Terminals:{project}");
                        hears.put(key, Watched::Terminals(project, all));
                    }
                };
                looping.round(round).await;
            }
        });
        Self {
            held,
            deltas: deltas.then(Deltas::default),
            _scope: scope,
        }
    }

    async fn next(&mut self) -> Vec<HeardLiveLaneEvent> {
        loop {
            let taken = self.held.next().await.into_iter();
            let made: Vec<_> = taken
                .filter_map(|event| match event {
                    Watched::Live(event) => on_the_wire(event, self.deltas.as_mut()),
                    Watched::PlanUsage(usage) => {
                        Some(HeardLiveLaneEvent::PlanUsage(HeardLiveLaneEventPlanUsage {
                            tag: Default::default(),
                            usage: usage.as_ref().clone(),
                            extra: Default::default(),
                        }))
                    }
                    Watched::Launches(project_id, launches) => {
                        Some(HeardLiveLaneEvent::Launches(HeardEventLaunches {
                            tag: Default::default(),
                            launches,
                            project_id,
                            extra: Default::default(),
                        }))
                    }
                    Watched::Terminals(project_id, terminals) => {
                        Some(HeardLiveLaneEvent::Terminals(HeardEventTerminals {
                            tag: Default::default(),
                            project_id,
                            terminals,
                            extra: Default::default(),
                        }))
                    }
                })
                .collect();
            if !made.is_empty() {
                return made;
            }
        }
    }
}

/// What is happening now, as one watch is sent it, from now on.
pub(crate) fn live_lane(
    services: &Arc<Services>,
    caller: &Arc<Caller>,
    deltas: bool,
) -> impl Stream<Item = Vec<HeardLiveLaneEvent>> + Send + 'static + use<> {
    let watching = Watching::begin(services.clone(), caller.clone(), deltas);
    stream::unfold(watching, |mut watching| async move {
        let events = watching.next().await;
        Some((events, watching))
    })
}

/// Where a client says its person looks: a thread's project and task, found by the thread; a project; or the workspace.
async fn place_of(
    services: &Services,
    caller: &Caller,
    payload: SayPresencePayload,
) -> Result<Place, ReadError> {
    let actor_id = caller.identity.actor_id.clone();
    let read = services
        .queries
        .read(Lane::Interactive, move |connection, _| {
            let (kind, id, found) = match (payload.thread_id, payload.project_id) {
                (Some(id), _) => {
                    let found = looked_at::thread(connection, &id)?;
                    ("thread", id, found)
                }
                (None, Some(id)) => {
                    let found = looked_at::project(connection, &id)?;
                    ("project", id, found)
                }
                (None, None) => return Ok(Place::default()),
            };
            let seen = found.filter(|found| found.seen_by(&actor_id));
            seen.map(|found| found.place)
                .ok_or_else(|| ReadError::not_found(kind, id))
        });
    read.await
}

/// `SayPresence`: where the connection's person looks now, one said at a time, so the last said is the place that stands.
pub async fn say_presence((services, caller, payload): Asked<SayPresencePayload>) -> Answered<()> {
    let saying = async {
        let at = place_of(&services, &caller, payload).await?;
        let who = &caller.identity;
        (services.presence).say(&caller.connection, &who.actor_id, &who.device_id, at);
        Ok(())
    };
    let said = (services.saying_presence).with_lock(&caller.connection, saying);
    said.await.map_err(read_failed("SayPresence"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn streaming(item: &str, text: &str) -> Streaming {
        Streaming {
            thread_id: "thr".to_owned(),
            item_id: item.to_owned(),
            sequence: 1,
            kind: StreamKind::Message,
            agent_id: "codex".to_owned(),
            text: text.into(),
        }
    }

    #[test]
    fn sends_what_came_since_by_javascripts_count() {
        let mut deltas = Deltas::default();
        assert_eq!(deltas.of(&streaming("a", "Hi 🙂")), Some(("Hi 🙂", 0)));
        assert_eq!(deltas.of(&streaming("a", "Hi 🙂")), None);
        assert_eq!(deltas.of(&streaming("a", "Hi 🙂 you")), Some((" you", 5)));
        // Shorter, it is another text: whole.
        assert_eq!(deltas.of(&streaming("a", "No")), Some(("No", 0)));
        // One streamed again after many others is whole, as the first time.
        for other in 0..SENT_KEPT {
            deltas.of(&streaming(&other.to_string(), "x"));
        }
        assert_eq!(deltas.of(&streaming("a", "No more")), Some(("No more", 0)));
    }

    #[test]
    fn holds_the_newest_of_each_thing_in_the_order_they_changed() {
        let mut waiting = Waiting::default();
        for (item, text) in [("a", "1"), ("b", "1"), ("a", "2")] {
            let event = LiveEvent::Streaming(streaming(item, text));
            waiting.put(key(&event).unwrap(), Watched::Live(event));
        }
        let taken: Vec<_> = (waiting.take().into_iter())
            .map(|event| match event {
                Watched::Live(LiveEvent::Streaming(one)) => (one.item_id, one.text.to_string()),
                _ => panic!("another event"),
            })
            .collect();
        let said = [("b", "1"), ("a", "2")];
        assert_eq!(
            taken,
            said.map(|(item, text)| (item.to_owned(), text.to_owned()))
        );
        assert!(waiting.take().is_empty());
    }
}
