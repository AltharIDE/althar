//! What agents ask of the app that hosts this runtime, over the control channel (apps/desktop/src/runtime/{screenshots,
//! pages,computer}.ts): a picture of a page, something of the page beside a conversation, or of this computer's apps. Each is
//! asked by an id of its own, and answered whole; one nobody waits for any more is called off, so the app drives nothing for
//! nobody.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_domain::uuid::{OsRandom, Random};
use althar_kit::clock::SharedClock;
use althar_protocol::pipe::Control;
use althar_record::json::Json;
use althar_rt_coordinator::canvases::look::{Draws, Taken};
use althar_rt_coordinator::tools::app::{
    Answered, App, ComputerAnswer, Owner, PageAnswer, Screenshot,
};
use futures_util::future::BoxFuture;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// What an agent asks of, and how it is said.
#[derive(Clone, Copy, Debug)]
struct Kind {
    /// The message's type.
    asks: &'static str,
    /// What names it in its message.
    id: &'static str,
    /// The message that calls it off, where one does.
    off: Option<&'static str>,
    /// How long the app is given: more than it takes to give up on one itself.
    within: Duration,
    /// What the agent hears where the app says neither what came of it nor why nothing did.
    unsaid: &'static str,
    /// And where it doesn't answer.
    unanswered: &'static str,
}

const SCREENSHOT: Kind = Kind {
    asks: "screenshot",
    id: "requestId",
    off: None,
    within: Duration::from_secs(60),
    unsaid: "Althar couldn’t draw the page.",
    unanswered: "Althar’s window for screenshots didn’t answer.",
};
const PAGE: Kind = Kind {
    asks: "page",
    id: "requestId",
    off: Some("page-cancel"),
    within: Duration::from_secs(120),
    unsaid: "Althar couldn’t reach the page.",
    unanswered: "Althar’s window didn’t answer.",
};
const COMPUTER: Kind = Kind {
    asks: "computer",
    id: "id",
    off: Some("computer-cancel"),
    within: Duration::from_secs(180),
    unsaid: "Computer use couldn’t be reached. Check the app before trying again.",
    unanswered: "Computer use timed out. Check the app before trying again.",
};

/// The app's answers to them, each by its message's type.
pub const ANSWERS: [&str; 3] = ["screenshot-taken", "page-done", "computer-done"];

type Pending = HashMap<String, oneshot::Sender<Value>>;

/// The app, as agents' tools ask it. Cloning it shares it.
#[derive(Clone)]
pub struct Asking(Arc<Inner>);

struct Inner {
    control: Control,
    clock: SharedClock,
    pending: Mutex<Pending>,
}

/// An ask under way: let go of before its answer came, it is called off.
struct Asked {
    of: Asking,
    kind: Kind,
    id: String,
}

impl Drop for Asked {
    fn drop(&mut self) {
        let waited = self.of.pending().remove(&self.id).is_some();
        if let Some(off) = self.kind.off.filter(|_| waited) {
            let mut message = json!({ "type": off });
            message[self.kind.id] = self.id.as_str().into();
            self.of.0.control.post(&message);
        }
    }
}

/// An id no other ask has, of this runtime or of one before it: a UUID, which is all the app takes for one.
fn new_id() -> Option<String> {
    let mut bytes = [0_u8; 16];
    OsRandom.fill(&mut bytes).ok()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    Some(parts.join("-"))
}

impl Asking {
    pub fn new(control: Control, clock: SharedClock) -> Self {
        Self(Arc::new(Inner {
            control,
            clock,
            pending: Mutex::default(),
        }))
    }

    fn pending(&self) -> MutexGuard<'_, Pending> {
        // Each change of the map is one call, so a panic while it was held left it whole.
        self.0
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn ask<T: DeserializeOwned>(&self, kind: Kind, mut message: Value) -> Answered<T> {
        let this = self.clone();
        Box::pin(async move {
            let id = new_id().ok_or(kind.unsaid)?;
            let (answer, answered) = oneshot::channel();
            this.pending().insert(id.clone(), answer);
            message["type"] = kind.asks.into();
            message[kind.id] = id.as_str().into();
            let asked = Asked {
                of: this.clone(),
                kind,
                id,
            };
            this.0.control.post(&message);
            let answer = tokio::select! {
                biased;
                answer = answered => answer.map_err(|_| kind.unsaid)?,
                () = this.0.clock.sleep(kind.within) => return Err(kind.unanswered.to_owned()),
            };
            drop(asked);
            match answer {
                Value::Object(mut said)
                    if said.get("value").is_some_and(|value| !value.is_null()) =>
                {
                    let value = said.remove("value").unwrap_or_default();
                    serde_json::from_value(value).map_err(|_| kind.unsaid.to_owned())
                }
                said => Err(said["error"].as_str().unwrap_or(kind.unsaid).to_owned()),
            }
        })
    }

    /// Takes what the app answers, one of [`ANSWERS`]; an answer nobody waits for is passed over.
    pub fn answer(&self, message: &Value) {
        let request = message["requestId"].as_str();
        let asked = request.and_then(|request| self.pending().remove(request));
        if let Some(asked) = asked {
            let _ = asked.send(message.clone());
        }
    }
}

impl Draws for Asking {
    fn draw(&self, shot: Json) -> BoxFuture<'_, Result<Taken, String>> {
        // A shot is JSON, so it reads as it was written.
        let shot = serde_json::from_str(&shot.text()).unwrap_or_default();
        let taken = self.screenshot(shot);
        Box::pin(async move {
            let Screenshot {
                png, width, height, ..
            } = taken.await?;
            Ok(Taken { png, width, height })
        })
    }
}

impl App for Asking {
    fn screenshot(&self, shot: Value) -> Answered<Screenshot> {
        self.ask(SCREENSHOT, json!({ "shot": shot }))
    }

    fn page(&self, owner: &str, call: Value) -> Answered<PageAnswer> {
        self.ask(PAGE, json!({ "owner": owner, "call": call }))
    }

    fn computer(&self, owner: &Owner, call: Value) -> Answered<ComputerAnswer> {
        self.ask(COMPUTER, json!({ "owner": owner.told(), "call": call }))
    }

    fn computer_ended(&self, owner: &Owner) {
        let ended = json!({ "type": "computer-turn-ended", "owner": owner.told() });
        self.0.control.post(&ended);
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "a test's own waits")]
mod tests {
    use althar_kit::clock::SteppedClock;
    use althar_protocol::pipe::pipe;
    use althar_wire::wire;
    use tokio::io::{AsyncReadExt, DuplexStream};

    use super::*;

    /// An app that hears what is asked of it, and what asks.
    fn app(clock: &SteppedClock) -> (DuplexStream, Asking, tokio::task::JoinHandle<()>) {
        let (app, end) = tokio::io::duplex(4096);
        let (reader, writer) = tokio::io::split(end);
        let (pipe, moving) = pipe(reader, writer);
        let moving = tokio::spawn(async move {
            moving.await;
        });
        (app, Asking::new(pipe.control, clock.shared()), moving)
    }

    async fn hears(app: &mut DuplexStream) -> Value {
        assert_eq!(app.read_u32().await.unwrap(), 0);
        let mut body = vec![0; app.read_u32().await.unwrap() as usize];
        app.read_exact(&mut body).await.unwrap();
        wire::decode_json(&body).unwrap()
    }

    fn owner() -> Owner {
        let one = |of: &str| format!("{of}_1");
        Owner {
            task_id: one("task"),
            session_id: one("sess"),
            thread_id: one("thr"),
            turn_id: one("turn"),
            title: "Round it".to_owned(),
        }
    }

    #[tokio::test]
    async fn an_answer_goes_to_who_asked_and_one_to_nobody_nowhere() {
        let (mut app, asking, _moving) = app(&SteppedClock::new());
        let first = tokio::spawn(asking.page("task_1", json!({ "op": "state" })));
        let one = hears(&mut app).await;
        assert_eq!(
            (&one["type"], &one["owner"], &one["call"]["op"]),
            (&json!("page"), &json!("task_1"), &json!("state"))
        );
        let second = tokio::spawn(asking.page("task_2", json!({ "op": "state" })));
        let two = hears(&mut app).await;
        assert_ne!(one["requestId"], two["requestId"]);
        asking.answer(&json!({ "type": "page-done", "requestId": "another", "value": 1 }));
        let said = json!({ "text": "Second." });
        asking
            .answer(&json!({ "type": "page-done", "requestId": two["requestId"], "value": said }));
        asking.answer(
            &json!({ "type": "page-done", "requestId": one["requestId"], "error": "No page." }),
        );
        assert_eq!(second.await.unwrap().unwrap().text, "Second.");
        assert_eq!(first.await.unwrap().unwrap_err(), "No page.");
        assert!(asking.pending().is_empty());
    }

    #[tokio::test]
    async fn a_canvas_is_drawn_by_the_same_ask_as_a_page() {
        let (mut app, asking, _moving) = app(&SteppedClock::new());
        let shot = Json::parse(r#"{"url":"http://localhost:1/","width":240}"#).unwrap();
        let answers = async {
            let asked = hears(&mut app).await;
            assert_eq!(asked["type"], "screenshot");
            assert_eq!(
                asked["shot"],
                json!({ "url": "http://localhost:1/", "width": 240 })
            );
            let taken = json!({ "png": "AAAA", "width": 240, "height": 9, "title": "" });
            asking.answer(
                &json!({ "type": "screenshot-taken", "requestId": asked["requestId"], "value": taken }),
            );
        };
        let (drawn, ()) = tokio::join!(asking.draw(shot), answers);
        let taken = Taken {
            png: "AAAA".to_owned(),
            width: 240.0,
            height: 9.0,
        };
        assert_eq!(drawn, Ok(taken));
    }

    #[tokio::test]
    async fn one_given_up_is_called_off_by_its_own_id() {
        let (mut app, asking, _moving) = app(&SteppedClock::new());
        let call = tokio::spawn(asking.computer(&owner(), json!({ "op": "status" })));
        let asked = hears(&mut app).await;
        assert_eq!(asked["owner"], owner().told());
        call.abort();
        assert!(call.await.unwrap_err().is_cancelled());
        let off = hears(&mut app).await;
        assert_eq!(off, json!({ "type": "computer-cancel", "id": asked["id"] }));
        assert!(asking.pending().is_empty());
    }

    #[tokio::test]
    async fn one_the_app_never_answers_is_over_in_time_and_called_off() {
        let clock = SteppedClock::new();
        let (mut app, asking, _moving) = app(&clock);
        let page = tokio::spawn(asking.page("task_1", json!({ "op": "state" })));
        let asked = hears(&mut app).await;
        while clock.sleeping() == 0 {
            tokio::task::yield_now().await;
        }
        clock.advance(PAGE.within).await;
        assert_eq!(page.await.unwrap().unwrap_err(), PAGE.unanswered);
        let off = hears(&mut app).await;
        assert_eq!(
            off,
            json!({ "type": "page-cancel", "requestId": asked["requestId"] })
        );
    }

    #[test]
    fn an_id_is_a_uuid_the_app_takes() {
        let (one, other) = (new_id().unwrap(), new_id().unwrap());
        assert_ne!(one, other);
        assert_eq!(one.len(), 36);
        let parts: Vec<usize> = one.split('-').map(str::len).collect();
        assert_eq!(parts, [8, 4, 4, 4, 12]);
        assert_eq!(&one[14..15], "4");
    }
}
