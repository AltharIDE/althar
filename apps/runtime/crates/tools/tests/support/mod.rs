//! What the crate's tests share: the vectors the TypeScript wrote, and a session of each kind it asked for.
#![allow(dead_code, reason = "each test file uses its own part")]

use std::path::Path;

use althar_rules::json::{Json, Object};
use althar_tools::catalog::Role;
use althar_tools::guards::Situation;
use serde::Deserialize;

/// What the TypeScript was asked, and what it answered (packages/testing/src/vectors/vectors.ts).
#[derive(Deserialize)]
pub struct Vector {
    pub name: String,
    pub input: Json,
    pub output: Json,
}

pub fn vectors(file: &str) -> Vec<Vector> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors")
        .join(file);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Each `{ "$long": n }` as the text it stands for: that many letters.
pub fn whole(value: &Json) -> Json {
    match value {
        Json::Object(fields) => match fields.get("$long") {
            Some(Json::Number(long)) => Json::String("x".repeat(*long as usize)),
            _ => Json::Object(
                (fields.entries().into_iter())
                    .map(|(name, value)| (name.to_owned(), whole(value)))
                    .collect::<Object>(),
            ),
        },
        Json::Array(items) => Json::Array(items.iter().map(whole).collect()),
        value => value.clone(),
    }
}

/// A session the TypeScript was asked for, by what it called it: its role, whether it has a task, and where it is.
pub fn session(who: &str) -> (Role, bool, Situation) {
    let at = Situation::default();
    let at_work = || vec!["Sketcher".to_owned()];
    match who {
        "The coordinator" => (Role::Coordinator, false, at),
        "A reviewer" => (Role::Reviewer, true, at),
        "A task’s lead" => (Role::Lead, true, at),
        // A review isn't a quick task either, which its lead never hears.
        "A lead reviewing a pull request from outside the team" => (
            Role::Lead,
            true,
            Situation {
                outside_review: Ok(true),
                ..at
            },
        ),
        "A lead’s helper" => (
            Role::Lead,
            true,
            Situation {
                helper: true,
                helpers_at_work: at_work(),
                ..at
            },
        ),
        "A chat with no project, on the person’s own computer" => (
            Role::Lead,
            true,
            Situation {
                no_project: true,
                ..at
            },
        ),
        "A helper in a review" => (
            Role::Lead,
            true,
            Situation {
                helper: true,
                outside_review: Ok(true),
                ..at
            },
        ),
        "A review with no project" => (
            Role::Lead,
            true,
            Situation {
                outside_review: Ok(true),
                no_project: true,
                ..at
            },
        ),
        "A helper with no project" => (
            Role::Lead,
            true,
            Situation {
                helper: true,
                no_project: true,
                ..at
            },
        ),
        "A lead with a helper at work, with no project" => (
            Role::Lead,
            true,
            Situation {
                helpers_at_work: at_work(),
                no_project: true,
                ..at
            },
        ),
        "A lead with a helper at work" => (
            Role::Lead,
            true,
            Situation {
                helpers_at_work: at_work(),
                ..at
            },
        ),
        "A lead of no task" => (
            Role::Lead,
            false,
            Situation {
                not_a_quick_task: Ok(no_task()),
                ..at
            },
        ),
        "A lead of no task, with no project" => (
            Role::Lead,
            false,
            Situation {
                not_a_quick_task: Ok(no_task()),
                no_project: true,
                ..at
            },
        ),
        "A helper of no task" => (Role::Lead, false, Situation { helper: true, ..at }),
        other => panic!("no session is called {other}"),
    }
}

fn no_task() -> Option<String> {
    Some("Only the lead of one of the project’s tasks makes its task a change.".to_owned())
}
