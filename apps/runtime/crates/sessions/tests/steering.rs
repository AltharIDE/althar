//! What the person sends now while an agent works, said in the turn it is at, held to the TypeScript's
//! (packages/runtime/tests/sessions/turns/steeringVectors.test.ts).
#![cfg(unix)]

mod common;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::{PromptImage, PromptPart};
use althar_record::Writing;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_sessions::input::files::SentFiles;
use althar_rt_sessions::turns::steering::{Images, SteeredSession, Steering, Waiting};
use althar_rt_store::{ActError, ReadError, Reads};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use common::place::{read_as, same};
use common::support::home::{Home, PROJECT, THREAD};
use common::support::{Vector, vectors};
use common::{home, instance};

const TURN: &str = "turn_00000000000000000000000000000001";
const FIRST: &str = "input_00000000000000000000000000000001";

/// A session whose turn began with one input, and an agent that does as its case says.
struct Session {
    case: Json,
    beside: Mutex<Connection>,
    closed: AtomicBool,
    persons: AtomicBool,
    inputs: Mutex<Vec<Value>>,
    heard: Mutex<Vec<Value>>,
}

impl Session {
    fn of(home: &Home, case: Json) -> Self {
        let first =
            json!({ "id": FIRST, "state": "queued", "author": "person", "senderKind": "window" });
        Self {
            beside: Mutex::new(Connection::open(home.root().join("profile.sqlite")).unwrap()),
            closed: AtomicBool::new(case.get("over").is_some()),
            persons: AtomicBool::new(case.get("persons").is_some()),
            inputs: Mutex::new(vec![first]),
            heard: Mutex::default(),
            case,
        }
    }

    fn hears(&self, what: Value) {
        self.heard.lock().unwrap().push(what);
    }

    /// Writes what the case says is written then.
    fn writes(&self, when: &str) {
        if let Some(statement) = self.case.text_of(when) {
            let beside = self.beside.lock().unwrap();
            beside.execute_batch(statement).unwrap();
        }
    }

    fn turn(&self) -> Value {
        let inputs = self.inputs.lock().unwrap().clone();
        json!({ "turnId": TURN, "inputs": inputs, "persons": self.persons.load(Ordering::SeqCst) })
    }
}

impl SteeredSession for Session {
    fn project_id(&self) -> &str {
        PROJECT
    }

    fn thread_id(&self) -> &str {
        THREAD
    }

    fn turn(&self) -> Option<String> {
        Some(TURN.to_owned())
    }

    fn prompt_sent(&self) -> BoxFuture<'_, ()> {
        match self.case.get("unsent") {
            Some(_) => std::future::pending().boxed(),
            None => std::future::ready(()).boxed(),
        }
    }

    fn open(&self, turn_id: &str) -> bool {
        turn_id == TURN && !self.closed.load(Ordering::SeqCst)
    }

    fn images<'a>(&'a self, _: &'a [String]) -> BoxFuture<'a, Result<Option<Images>, ReadError>> {
        self.writes("meanwhile");
        if self.case.get("closes").is_some() {
            self.closed.store(true, Ordering::SeqCst);
        }
        let sent: Option<HashMap<String, Vec<String>>> = match self.case.get("images") {
            None => Some(HashMap::new()),
            Some(Json::Text(_)) => None,
            Some(images) => Some(read_as(images)),
        };
        let image = |data| PromptImage {
            data,
            mime_type: "image/png".to_owned(),
        };
        let sent = sent.map(|sent| {
            let of = |(id, all): (String, Vec<String>)| (id, all.into_iter().map(image).collect());
            sent.into_iter().map(of).collect()
        });
        std::future::ready(Ok(sent)).boxed()
    }

    fn show(&self, _: &Writing<'_>, turn_id: &str, inputs: &[Waiting]) -> Result<(), ActError> {
        let ids: Vec<&str> = inputs.iter().map(|input| input.id.as_str()).collect();
        self.hears(json!({ "shown": ids, "turnId": turn_id }));
        match self.case.get("unshown") {
            Some(_) => Err(ReadError::unreadable("the thread", "gone").into()),
            None => Ok(()),
        }
    }

    fn given(&self, turn_id: &str, inputs: &[Waiting]) {
        assert_eq!(turn_id, TURN);
        let said = |input: &Waiting| json!({ "id": input.id, "state": input.state, "author": input.author, "senderKind": input.sender_kind });
        let mut mine = self.inputs.lock().unwrap();
        mine.extend(inputs.iter().map(said));
    }

    fn given_back(&self, turn_id: &str, input_ids: &[String]) {
        assert_eq!(turn_id, TURN);
        let mut mine = self.inputs.lock().unwrap();
        mine.retain(|input| !input_ids.iter().any(|id| input["id"] == json!(id)));
    }

    fn untaken(&self, _: &str, _: &[String]) {}

    fn steer<'a>(
        &'a self,
        words: String,
        parts: Vec<PromptPart>,
    ) -> BoxFuture<'a, Result<bool, String>> {
        self.hears(json!({ "steered": words, "parts": parts }));
        self.writes("asked");
        match self.case.text_of("agent") {
            Some("never") => std::future::pending().boxed(),
            Some("fails") => std::future::ready(Err("Gone".to_owned())).boxed(),
            agent => std::future::ready(Ok(agent.is_none())).boxed(),
        }
    }

    fn persons_turn<'a>(&'a self, turn_id: &'a str) -> BoxFuture<'a, ()> {
        if !self.persons.swap(true, Ordering::SeqCst) {
            self.hears(json!({ "persons": turn_id }));
        }
        std::future::ready(()).boxed()
    }
}

/// Steers, the clock moved each time all wait on it: to the prompt's time, and then the agent's.
async fn steered(home: &Home, session: &Arc<Session>) -> bool {
    let reads = Reads::new(home.ledger.store().clone());
    let steering = Steering {
        ledger: home.ledger.clone(),
        files: SentFiles {
            reads: reads.clone(),
            device_id: instance().device_id,
            coordinator_folder: Arc::new(|slug| slug.into()),
            granted: Arc::new(|_| None),
        },
        reads,
        clock: home.clock.shared(),
        system_id: instance().system_id,
    };
    let steering = steering.steer(Arc::clone(session));
    let waits = async {
        loop {
            while home.clock.sleeping() == 0 {
                tokio::task::yield_now().await;
            }
            home.clock.advance(Duration::from_secs(5)).await;
        }
    };
    tokio::select! {
        biased;
        took = steering => took,
        () = waits => unreachable!("the clock is moved until it is done"),
    }
}

#[tokio::test]
async fn what_is_sent_now_is_said_in_the_turn_running_as_the_typescript_says_it() {
    let base = &vectors("briefs.json")[0].input;
    for Vector {
        name,
        input,
        output,
    } in vectors("steering.json")
    {
        let home = home(base, &input);
        std::fs::write(home.folder.join("a.txt"), "hello").unwrap();
        let session = Arc::new(Session::of(&home, home.placed(&input)));
        let took = steered(&home, &session).await;
        let mut turn = session.turn();
        // What the agent says next goes after what it was given, whether or not it took it.
        let given = !home.rows(input.get("reads").unwrap())[3].1.text().eq("[]");
        turn["split"] = json!(given);
        let heard = session.heard.lock().unwrap().clone();
        let mine = json!({ "took": took, "heard": heard, "turn": turn });
        let mut mine = Json::parse(&mine.to_string()).unwrap();
        let rows = Json::Fields(home.rows(input.get("reads").unwrap()));
        if let Json::Fields(fields) = &mut mine {
            fields.push(("rows".to_owned(), rows));
        }
        same(&name, &home.said(&mine), &output);
    }
}
