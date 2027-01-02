//! An account's sign-in, asked and run as `signInLive.test.ts` asks.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::registry::{Adapters, Registry, SignInWay};
use althar_agents::sign_in::{SignInEvent, SignInOptions, SignIns, sign_in_check, sign_out};
use althar_agents::system::{Computer, Variables};
use althar_kit::machine::spawner::{Lanes, Spawner};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "what", rename_all = "camelCase")]
enum Asked {
    Check {
        agent: String,
        #[serde(default)]
        home: Variables,
    },
    Out {
        agent: String,
        #[serde(default)]
        home: Variables,
    },
    Flow {
        agent: String,
        way: SignInWay,
        #[serde(default)]
        home: Variables,
        within: u64,
        #[serde(default)]
        does: Vec<Does>,
        #[serde(default)]
        listens: u64,
    },
}

#[derive(Deserialize)]
struct Does {
    after: usize,
    #[serde(default)]
    paste: Option<String>,
    #[serde(default)]
    cancel: bool,
}

pub async fn answered(asked: Value, processes: &Processes) -> Value {
    let registry = Registry::new(
        Computer::here(),
        Adapters::new("node", std::env::temp_dir()),
    );
    let registry = registry.expect("the registry");
    let agent = |id: &str| registry.get(id).expect("an agent").clone();
    let spawner: Arc<dyn Spawner> = Arc::new(Lanes::new());
    let (id, way, home, within, does, listens) = match Asked::deserialize(asked).expect("asked") {
        Asked::Check { agent: id, home } => {
            let mut check = json!(sign_in_check(&agent(&id), &home, &*spawner).await);
            // The TypeScript's word for it.
            if check["paidBy"].is_null() {
                check["paidBy"] = "unknown".into();
            }
            return check;
        }
        Asked::Out { agent: id, home } => {
            return json!(sign_out(&agent(&id), &home, &*spawner).await);
        }
        Asked::Flow {
            agent,
            way,
            home,
            within,
            does,
            listens,
        } => (agent, way, home, within, does, listens),
    };
    let opened: Arc<Mutex<Vec<String>>> = Arc::default();
    let opens = Arc::clone(&opened);
    let options = SignInOptions {
        home,
        open: Some(Arc::new(move |page| {
            opens.lock().expect("no panic").push(page.to_owned());
        })),
        within: Duration::from_millis(within),
        ..SignInOptions::new(way)
    };
    let sign_ins = SignIns::new(processes, spawner);
    let started = sign_ins.start(&agent(&id), options, None).expect("a login");
    let mut said: Vec<SignInEvent> = Vec::new();
    let mut over = "none";
    if let Some((flow, mut events)) = started {
        let mut does = does.into_iter().peekable();
        over = "over";
        loop {
            if let Some(act) = does.next_if(|act| act.after == said.len()) {
                if let Some(code) = act.paste {
                    flow.paste(&code);
                }
                if act.cancel {
                    flow.cancel();
                    over = "stopped";
                    tokio::time::sleep(Duration::from_millis(listens)).await;
                }
            }
            match events.recv().await {
                Some(event) => said.push(event),
                None => break,
            }
        }
    }
    sign_ins.close().await;
    let opened = opened.lock().expect("no panic").clone();
    json!({ "over": over, "said": said, "opened": opened })
}
