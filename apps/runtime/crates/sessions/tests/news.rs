//! What a coordinator hears of what happened while it wasn't speaking, a task's siblings, and the pull request it only
//! reviews, held to the TypeScript's (packages/runtime/tests/sessions/briefs/newsVectors.test.ts).

mod common;

use althar_record::json::Json;
use althar_rt_place::reviewing::Trust;
use althar_rt_sessions::briefs::news::{Told, coordinator_news};
use althar_rt_sessions::briefs::reviewing_of;
use althar_rt_sessions::siblings::{also_planned, siblings_of};
use serde_json::{Value, json};

use common::place::{read_as, same};
use common::support::home::{Home, PROJECT};
use common::support::{Vector, vectors};
use common::{instance, models};

const COORDINATOR: &str = "thr_00000000000000000000000000000001";
const TASK: &str = "task_00000000000000000000000000000001";

fn news(home: &Home, input: &Json) -> Value {
    let (instance, models) = (instance(), models(input.get("agents").unwrap()));
    let tracker = |product: &str| {
        let known = match product {
            "linear" => "Linear",
            "gitlab" => "GitLab",
            "github" => "GitHub",
            other => panic!("no vector has {other}"),
        };
        known.to_owned()
    };
    let told = Told {
        instance: &instance,
        models: &models,
        tracker: &tracker,
    };
    json!(coordinator_news(&home.beside, COORDINATOR, PROJECT, told).unwrap())
}

fn siblings(home: &Home) -> Value {
    let siblings = siblings_of(&home.beside, TASK).unwrap();
    let found: Vec<Value> = (siblings.iter())
        .map(|one| {
            json!({
                "taskId": one.task_id, "slug": one.slug, "title": one.title, "state": one.state,
                "threadId": one.thread_id, "heard": one.heard,
            })
        })
        .collect();
    json!({
        "found": found,
        "said": also_planned(&siblings, false),
        "since": also_planned(&siblings, true),
    })
}

/// The pull request a task only reviews, as the TypeScript says it; what of its link the Rust reads besides is left out.
fn review(home: &Home, theirs: &Json) -> (Value, Json) {
    let found = reviewing_of(&home.beside, &instance().device_id, TASK).unwrap();
    let Some((reviewed, trust)) = found else {
        return (Value::Null, theirs.get("review").unwrap().clone());
    };
    let trust = trust.map(|trust| match trust {
        Trust::Safe => "safe",
        Trust::Full => "full",
    });
    assert_eq!(theirs.text_of("trust"), trust);
    let theirs = theirs.get("review").unwrap();
    assert_eq!(
        read_as::<althar_rt_place::reviewing::Reviewed>(theirs),
        reviewed
    );
    (Value::Null, Json::Null)
}

#[tokio::test]
async fn the_news_the_siblings_and_the_review_are_the_typescripts() {
    let base = &vectors("briefs.json")[0].input;
    for Vector {
        name,
        input,
        output,
    } in vectors("news.json")
    {
        let home = common::home(base, &input);
        let (mine, theirs) = match input.text_of("does").unwrap() {
            "news" => (news(&home, &input), output),
            "siblings" => (siblings(&home), output),
            _ => review(&home, &output),
        };
        same(&name, &Json::parse(&mine.to_string()).unwrap(), &theirs);
    }
}
