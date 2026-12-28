//! A server with a few tools made up for the tests of it, the same as the TypeScript's
//! (packages/runtime/tests/support/toolTestServer.ts): what it answers over HTTP is held to what that one answered, and
//! real clients are held to hear one thing of both (examples/tool_server.rs).
#![allow(dead_code, reason = "each test file uses its own part")]

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use althar_kit::background::{Background, Scope};
use althar_rules::json::{Json, Object};
use althar_tools::access::{Access, Origin, Turn};
use althar_tools::catalog::{Catalog, Role};
use althar_tools::failure::{Failure, Fault};
use althar_tools::guards::Situation;
use althar_tools::registry::{Answer, Call, Handlers, Registry};
use althar_tools::server::{Called, Host, ToolServer};
use futures_util::future::{BoxFuture, FutureExt};
use tokio_util::sync::CancellationToken;

const PICTURE: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

/// The errands' own tools, which come first in the TypeScript's server and here are only listed.
const ERRANDS: [&str; 6] = [
    "read_turn",
    "keep_errand",
    "read_errands",
    "pause_errand",
    "resume_errand",
    "cancel_errand",
];

/// What the calls that wait have come to, and what lets each go on, by the call's name.
#[derive(Clone, Default)]
pub struct Waits {
    pub log: Arc<Mutex<Vec<String>>>,
    go: Arc<Mutex<HashMap<String, CancellationToken>>>,
}

impl Waits {
    fn say(&self, name: &str, what: &str) {
        self.log.lock().unwrap().push(format!("{name} {what}"));
    }

    /// Let go once, a call of the name goes on to its end.
    pub fn go(&self, name: &str) -> CancellationToken {
        (self.go.lock().unwrap().entry(name.to_owned()).or_default()).clone()
    }

    /// Whether a call has come to something.
    pub fn has(&self, said: &str) -> bool {
        self.log.lock().unwrap().iter().any(|line| line == said)
    }
}

/// Says a call was stopped, where it is dropped before its end.
struct Stopped(Waits, String, bool);

impl Drop for Stopped {
    fn drop(&mut self) {
        if !self.2 {
            self.0.say(&self.1, "stopped");
        }
    }
}

fn input(call: &Call, name: &str) -> Json {
    let input = call.input.as_ref().and_then(|input| input.field(name));
    input.cloned().unwrap_or(Json::Null)
}

fn text(call: &Call, name: &str) -> String {
    input(call, name).text().unwrap_or_default().to_owned()
}

async fn wait(waits: Waits, call: Call) -> Result<Answer, Failure> {
    let name = text(&call, "name");
    waits.say(&name, "began");
    let mut stopped = Stopped(waits.clone(), name.clone(), false);
    waits.go(&name).cancelled().await;
    stopped.2 = true;
    waits.say(&name, "ended");
    Ok(Answer::Text(format!("Waited for {name}.")))
}

fn go_wrong(call: &Call) -> Failure {
    match text(call, "how").as_str() {
        "refused" => {
            Failure::Refused("Not now: Bearer made-up-for-a-test is what it said.".to_owned())
        }
        "host" => Failure::Failed(Fault {
            kind: "ConnectorFailed".to_owned(),
            words: Some("GitHub can't find it any more.".to_owned()),
            answered: true,
            ..Fault::default()
        }),
        "nothing" => Failure::Failed(Fault::default()),
        "died" => panic!("The store is gone; password=made-up-for-a-test"),
        how => Failure::Failed(Fault::of("Error", how)),
    }
}

fn who(call: &Call) -> String {
    let access = &call.access;
    let role = match access.role {
        Role::Coordinator => "coordinator",
        Role::Lead => "lead",
        Role::Reviewer => "reviewer",
    };
    let task = access.task_id.as_deref().unwrap_or("no task");
    let turn = access.turn.as_ref().and_then(|turn| turn.id.as_deref());
    format!(
        "{role}, {}, {task}, {}",
        access.thread_id,
        turn.unwrap_or("no turn")
    )
}

/// What each made-up tool does; an asked-for one answers its target.
pub fn handlers(waits: &Waits) -> Handlers<String> {
    let (on, with) = (waits.clone(), waits.clone());
    let said = |text: String| async { Ok(Answer::Text(text)) };
    Handlers::default()
        .with("say_back", move |call| {
            let times = match input(&call, "times") {
                Json::Number(times) => times as usize,
                _ => 1,
            };
            said(vec![text(&call, "words"); times].join(" "))
        })
        .with("who_calls", move |call| said(who(&call)))
        .with("count_letters", move |call| {
            said(format!("{} letters.", text(&call, "text").len()))
        })
        .with("draw", |_| async {
            Ok(Answer::Picture {
                text: "A point.".to_owned(),
                data: PICTURE.to_owned(),
                mime_type: "image/png".to_owned(),
            })
        })
        .with("go_wrong", |call| async move { Err(go_wrong(&call)) })
        .with("wait_on", move |call| wait(on.clone(), call))
        .with("wait_with", move |call| wait(with.clone(), call))
        .with("finish_step", move |_| said("Finished.".to_owned()))
        .with_asked_for("ask_for", |call| async move { Ok(text(&call, "target")) })
}

/// What the runtime knows of the sessions, made up: a lead has a helper at work, so finish_step isn't offered it.
#[derive(Clone, Default)]
pub struct Knows {
    pub told: Arc<Mutex<Vec<Json>>>,
}

fn object(fields: Vec<(&str, Json)>) -> Json {
    let fields = fields.into_iter();
    Json::Object((fields.map(|(name, value)| (name.to_owned(), value))).collect::<Object>())
}

/// A call as the TypeScript's observers are told it.
fn told(called: &Called) -> Json {
    let text = |text: &str| Json::String(text.to_owned());
    let access = &called.access;
    let role = match access.role {
        Role::Coordinator => "coordinator",
        Role::Lead => "lead",
        Role::Reviewer => "reviewer",
    };
    let mut fields = vec![
        (
            "access",
            object(vec![
                ("role", text(role)),
                ("projectId", text(&access.project_id)),
                ("threadId", text(&access.thread_id)),
                ("sessionId", text(&access.session_id)),
                ("taskId", access.task_id.as_deref().map_or(Json::Null, text)),
            ]),
        ),
        ("tool", text(&called.tool)),
        ("input", called.input.clone()),
    ];
    if let Some(error) = &called.error {
        fields.push(("error", text(error)));
    }
    object(fields)
}

impl Host for Knows {
    type Action = String;

    fn turn<'a>(&'a self, access: &'a Access) -> BoxFuture<'a, Result<Turn, Failure>> {
        let turn = if access.thread_id == "lost" {
            Err(Failure::Died(
                "The store is gone; password=made-up-for-a-test".to_owned(),
            ))
        } else {
            Ok(Turn {
                id: Some("turn".to_owned()),
                origin: Origin::Person,
                by_person: true,
                messages: vec!["said".to_owned()],
                socket_messages: Vec::new(),
            })
        };
        async { turn }.boxed()
    }

    fn situation<'a>(&'a self, _: &'a Access) -> BoxFuture<'a, Result<Situation, Failure>> {
        let at = Situation {
            helpers_at_work: vec!["Sketcher".to_owned()],
            ..Situation::default()
        };
        async { Ok(at) }.boxed()
    }

    fn execute<'a>(
        &'a self,
        tool: &'a str,
        access: &'a Access,
        target: String,
    ) -> BoxFuture<'a, Result<String, Failure>> {
        let turn = access.turn.as_ref().and_then(|turn| turn.id.clone());
        let done = if target == "nothing" {
            Err(Failure::Refused("Nobody asked for that.".to_owned()))
        } else {
            Ok(format!(
                "Did {tool} to {target} in {}.",
                turn.unwrap_or_default()
            ))
        };
        async { done }.boxed()
    }

    fn called<'a>(&'a self, called: &'a Called) -> BoxFuture<'a, ()> {
        self.told.lock().unwrap().push(told(called));
        async {}.boxed()
    }
}

/// The made-up tools, as the TypeScript wrote them down.
pub fn catalog() -> &'static Catalog {
    let written = include_str!("../vectors/made.json");
    Box::leak(Box::new(Catalog::read(written).unwrap()))
}

pub fn errands() -> BTreeSet<String> {
    ERRANDS.map(str::to_owned).into()
}

/// The server, with what its calls wait on and what it is told of them.
pub struct Made {
    pub server: ToolServer,
    pub waits: Waits,
    pub knows: Knows,
}

pub async fn server(background: &Background, scope: &Scope) -> Made {
    without(background, scope, None).await
}

/// The same, on a host that has nothing for one of the tools.
pub async fn without(background: &Background, scope: &Scope, absent: Option<&str>) -> Made {
    let (waits, knows) = (Waits::default(), Knows::default());
    let mut registry = Registry::new(catalog(), handlers(&waits), &errands()).unwrap();
    if let Some(absent) = absent {
        registry = registry.without(absent);
    }
    let server = ToolServer::start(background, scope, registry, knows.clone());
    Made {
        server: server.await.unwrap(),
        waits,
        knows,
    }
}

/// A session of a role.
pub fn session(role: Role, thread: &str) -> Access {
    Access {
        role,
        project_id: "project".to_owned(),
        thread_id: thread.to_owned(),
        session_id: "session".to_owned(),
        task_id: (role != Role::Coordinator).then(|| "task".to_owned()),
        turn: None,
    }
}
