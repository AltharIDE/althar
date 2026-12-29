//! What following every open pull request asks of a host and when, and the words that name one, held to the TypeScript's
//! (packages/runtime/tests/workflow/pullRequests/followVectors.test.ts).

use althar_connectors::http::Allowance;
use althar_connectors::model::Product;
use althar_rt_workflow::changes::pace::{Listened, listen_due};
use althar_rt_workflow::pull_requests::follow::{Rank, Stands, due_rank, names_pull};
use althar_rt_workflow::pull_requests::follow_budget::{
    HOUR, Pace, Spending, allowed_an_hour, cap_of, easing, list_every,
};
use serde_json::{Value, json};

/// A pace without end, which JSON has no number for.
fn paced(every: f64) -> Value {
    if every.is_finite() {
        json!(every)
    } else {
        json!("never")
    }
}

fn budget(input: &Value) -> Value {
    let product: Product = serde_json::from_value(input["product"].clone()).unwrap();
    let allowance: Option<Allowance> = serde_json::from_value(input["allowance"].clone()).unwrap();
    let allowance = allowance.as_ref();
    let every = |(cost, shared, now): (f64, usize, f64)| {
        paced(list_every(Pace {
            product,
            allowance,
            cost,
            shared,
            now,
        }))
    };
    let rounds = [
        (1.0, 1, 0.0),
        (31.0, 1, 0.0),
        (31.0, 4, 0.0),
        (400.0, 2, HOUR),
        (0.0, 0, HOUR),
    ];
    let eased = [0.0, HOUR - 1.0, HOUR].map(|now| paced(easing(allowance, now)));
    json!({
        "hourly": allowed_an_hour(product, allowance),
        "cap": cap_of(product, allowance),
        "easing": eased,
        "every": rounds.map(every),
    })
}

fn spending(input: &Value) -> Value {
    let allowance: Allowance = serde_json::from_value(input["allowance"].clone()).unwrap();
    let on = |one: &Value| {
        let at = one["at"].as_f64().unwrap();
        (one["on"].as_str().unwrap().to_owned(), at)
    };
    let mut spending = Spending::default();
    for one in input["spent"].as_array().unwrap() {
        let (on, at) = on(one);
        spending.spend(&on, one["cost"].as_f64().unwrap(), at);
    }
    let asked = input["asked"].as_array().unwrap().iter().map(|one| {
        let (on, at) = on(one);
        let spent = spending.spent_in(&on, at);
        json!({ "spent": spent, "room": spending.room(&on, Product::GitHub, Some(&allowance), at) })
    });
    asked.collect()
}

fn due(input: &Value) -> Value {
    let row = &input["row"];
    let rank = due_rank(&Stands {
        head_sha: row["headSha"].as_str(),
        checks_sha: row["checksSha"].as_str(),
        checks_outcome: row["checksOutcome"].as_str(),
        failed_at: row["failedAt"].as_str(),
        awaited_due: input["awaitedDue"].as_bool(),
        now: input["now"].as_f64().unwrap(),
        polled_at: input["polledAt"].as_f64(),
        every: input["every"].as_f64().unwrap(),
        ease: input["ease"].as_f64().unwrap(),
        empty_since: input["emptySince"].as_f64(),
    });
    json!(rank.map(|rank| match rank {
        Rank::Awaited => 0,
        Rank::Moved => 1,
        Rank::Again => 2,
    }))
}

fn listened(input: &Value) -> Value {
    json!(listen_due(&Listened {
        now: input["now"].as_f64().unwrap(),
        polled_at: input["polledAt"].as_f64(),
        news_at: input["newsAt"].as_f64().unwrap(),
        every: input["every"].as_f64().unwrap(),
    }))
}

fn names(input: &Value) -> Value {
    let pull = &input["pull"];
    let text = |of: &Value| of.as_str().unwrap().to_owned();
    let (url, repository) = (text(&pull["url"]), text(&pull["repository"]));
    let number = pull["number"].as_i64().unwrap();
    json!(names_pull(&text(&input["text"]), &url, &repository, number))
}

/// The same, whichever way a number is written.
fn same(mine: &Value, theirs: &Value) -> bool {
    match (mine, theirs) {
        (Value::Number(mine), Value::Number(theirs)) => mine.as_f64() == theirs.as_f64(),
        (Value::Array(mine), Value::Array(theirs)) => {
            mine.len() == theirs.len()
                && mine.iter().zip(theirs).all(|(one, other)| same(one, other))
        }
        (Value::Object(mine), Value::Object(theirs)) => {
            let has = |(key, one): (&String, &Value)| {
                theirs.get(key).is_some_and(|other| same(one, other))
            };
            mine.len() == theirs.len() && mine.iter().all(has)
        }
        _ => mine == theirs,
    }
}

#[test]
fn following_asks_as_the_typescript_does() {
    let all: Vec<Value> = serde_json::from_str(include_str!("vectors/follow.json")).unwrap();
    assert!(all.len() > 200);
    for one in &all {
        let (name, input, output) = (one["name"].as_str().unwrap(), &one["input"], &one["output"]);
        let mine = match name.split(':').next().unwrap() {
            "budget" => budget(input),
            "spending" => spending(input),
            "due" => due(input),
            "listen" => listened(input),
            "names" => names(input),
            kind => panic!("nothing says {kind}"),
        };
        assert!(same(&mine, output), "{name}: {mine} is not {output}");
    }
}
