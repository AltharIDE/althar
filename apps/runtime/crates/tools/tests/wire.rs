//! What the server answers over HTTP, held to what the TypeScript's answered
//! (packages/runtime/tests/agents/tools/toolWire.test.ts): the status, each header an agent's client could heed, and the
//! body byte for byte.

#[path = "support/made.rs"]
mod made;
#[path = "support/raw.rs"]
mod raw;
#[path = "support/mod.rs"]
mod support;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_rules::json::Json;
use althar_tools::catalog::Role;
use althar_tools::json::written;
use raw::{Raw, bytes_of, exchange};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_request_is_answered_as_the_typescript_answers_it() {
    let background = Background::new(SystemClock::shared());
    let scope = Scope::new();
    let made = made::server(&background, &scope).await;
    let grant = |role, thread| {
        let access = made::session(role, thread);
        made.server.grant(access, None).unwrap()
    };
    let lead = grant(Role::Lead, "thread");
    let coordinator = grant(Role::Coordinator, "thread");
    let lost = grant(Role::Lead, "lost");
    let ended = grant(Role::Lead, "thread").authorization();

    let vectors = support::vectors("wire.json");
    assert!(vectors.len() > 90);
    let mut wrong = Vec::new();
    for vector in &vectors {
        let authorization = match vector.input.field("as") {
            None => Some(lead.authorization()),
            Some(Json::Null) => None,
            Some(who) => Some(match who.text().unwrap() {
                "lead" => lead.authorization(),
                "coordinator" => coordinator.authorization(),
                "lost" => lost.authorization(),
                "ended" => ended.clone(),
                _ => "Bearer made-up-for-a-test".to_owned(),
            }),
        };
        made.knows.told.lock().unwrap().clear();
        let sent = bytes_of(&vector.input, authorization.as_deref());
        let answered = exchange(made.server.port(), &sent).await;
        let kept = |name| vector.output.field(name);
        let head = kept("head").unwrap().array().unwrap();
        let expected = Raw {
            head: (head.iter())
                .map(|line| line.text().unwrap().to_owned())
                .collect(),
            body: kept("body").unwrap().text().unwrap().to_owned(),
            open: kept("open").is_some(),
        };
        if answered != expected {
            wrong.push(format!(
                "{}:\n  {answered:?}\nnot\n  {expected:?}",
                vector.name
            ));
        }
        let told = std::mem::take(&mut *made.knows.told.lock().unwrap());
        let told = if vector.input.field("letters").is_some() {
            vec![Json::String("a call of many letters".to_owned()); told.len()]
        } else {
            told
        };
        let told = written(&Json::Array(told));
        let expected = kept("told").map_or("[]".to_owned(), written);
        if told != expected {
            wrong.push(format!("{}: told {told}\nnot {expected}", vector.name));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    scope.close().await;
}
