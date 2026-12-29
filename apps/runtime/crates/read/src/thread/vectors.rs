//! What a thread says of its task, held to what the TypeScript says of the same
//! (`apps/runtime/compare/threadVectors.test.ts`).

use serde_json::{Value, json};

use super::checks_went::{checks_went_of, heard_of, review_asked};
use super::graph::{Run, Step, Try};
use super::screenshots::{Of, Posted, Report, standing_of, update, view_of};
use super::ship::{Route, approval_short, route_of, under_way};
use super::small_words::{
    Pass, Size, before_ship_step, changed_words, small_change_of, small_change_skips,
};
use crate::json::{is_true, text, text_or_none};

fn vectors(kept: &str) -> Vec<Value> {
    let kept: Vec<Value> = serde_json::from_str(kept).unwrap();
    assert!(kept.len() > 20);
    kept
}

fn own(said: &Value, key: &str) -> Option<String> {
    text_or_none(said, key).map(str::to_owned)
}

fn texts(said: &Value) -> Vec<String> {
    let texts = said.as_array().into_iter().flatten();
    texts
        .map(|text| text.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_small_change_is_said_as_the_typescript_says_it() {
    for vector in vectors(include_str!("../../tests/vectors/smallChanges.json")) {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        let ours = if given.get("parameters").is_some() {
            let found = small_change_of(text_or_none(given, "parameters"));
            let skips = ["none", "major", "all"].map(|holds| {
                let own = found.as_ref();
                own.map(|own| small_change_skips(own.review.as_ref(), holds, own.after_merge))
            });
            let found = found.map(|own| {
                json!({ "implement": own.implement, "review": own.review, "afterMerge": own.after_merge })
            });
            match said.get("skips") {
                None => json!({ "found": found }),
                Some(_) => json!({ "found": found, "skips": skips }),
            }
        } else if let Some(size) = given.get("size") {
            let files = size["files"].as_array().unwrap().iter();
            changed_words(&Size {
                files: files.map(|file| text(file, "path").to_owned()).collect(),
                additions: size["additions"].as_f64(),
                deletions: size["deletions"].as_f64(),
                changed_files: size["changedFiles"].as_f64(),
            })
            .into()
        } else {
            let pass = &given["pass"];
            let read = (!pass.is_null()).then(|| Pass {
                state: text(pass, "state").to_owned(),
                ended_at: own(pass, "endedAt"),
                verdict: own(pass, "verdict"),
                skipped: pass["skipped"] == 1,
                findings: 0,
            });
            before_ship_step(read.as_ref())
        };
        assert_eq!(*said, ours, "{name}: {given}");
    }
}

#[test]
fn a_pull_request_went_as_the_typescript_says_it() {
    for vector in vectors(include_str!("../../tests/vectors/checksWent.json")) {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        if let Some(content) = text_or_none(given, "content") {
            assert_eq!(*said, review_asked(content), "{name}: {content}");
            continue;
        }
        let notes = given["notes"].as_array().unwrap().iter();
        let heard = notes.filter_map(|note| {
            heard_of(text(note, "kind"), text(note, "payload"), text(note, "at"))
        });
        let heard: Vec<_> = heard.collect();
        let went = checks_went_of(&heard, &texts(&given["asked"]), given["head"].as_str());
        assert_eq!(
            *said,
            json!({ "heard": heard.len(), "went": went }),
            "{name}: {given}"
        );
    }
}

fn run(said: &Value) -> Run {
    let tried = |one: &Value| Try {
        state: text(one, "state").to_owned(),
        hold: own(one, "hold"),
        agent_id: own(one, "agentId"),
        model: own(one, "model"),
        started_at: own(one, "startedAt"),
        ended_at: own(one, "endedAt"),
    };
    let step = |one: &Value| Step {
        id: text(one, "id").to_owned(),
        key: text(one, "key").to_owned(),
        iteration: one["iteration"].as_i64().unwrap(),
        state: text(one, "state").to_owned(),
        tries: one["tries"].as_array().unwrap().iter().map(tried).collect(),
    };
    Run {
        id: text(said, "id").to_owned(),
        plan_id: own(said, "planId"),
        created_at: text(said, "createdAt").to_owned(),
        ended_at: own(said, "endedAt"),
        planned: said["planned"].as_array().unwrap().clone(),
        publishes: is_true(said, "publishes"),
        ships: is_true(said, "ships"),
        began: texts(&said["began"]),
        changed_at: own(said, "changedAt"),
        said: said["said"].clone(),
        steps: said["steps"].as_array().unwrap().iter().map(step).collect(),
    }
}

#[test]
fn a_round_is_drawn_as_the_typescript_draws_it() {
    for vector in vectors(include_str!("../../tests/vectors/graphs.json")) {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        assert_eq!(*said, run(given).round(), "{name}: {given}");
    }
}

fn report(said: &Value) -> Report {
    Report {
        id: text(said, "id").to_owned(),
        sequence: said["sequence"].as_i64().unwrap(),
        created_at: text(said, "createdAt").to_owned(),
        evidence: said["evidence"].as_array().unwrap().clone(),
        kept_views: said.get("keptViews").map(texts).unwrap_or_default(),
        gallery: said.get("gallery").cloned().unwrap_or_default(),
    }
}

#[test]
fn screenshots_stand_as_the_typescript_says_them() {
    for vector in vectors(include_str!("../../tests/vectors/screenshots.json")) {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        if let Some(caption) = text_or_none(given, "caption") {
            assert_eq!(*said, json!(view_of(caption)), "{name}");
            continue;
        }
        let of = Of {
            change: is_true(&given["options"], "change"),
            since: own(&given["options"], "since"),
        };
        let mut shown = Vec::new();
        let mut after = Vec::new();
        for one in given["reports"].as_array().unwrap() {
            shown = update(shown, &report(one), &of);
            after.push(shown.clone());
        }
        let kept = &given["kept"];
        let kept = (!kept.is_null()).then(|| Posted {
            comment_id: own(kept, "commentId"),
            comment_url: own(kept, "commentUrl"),
            shown: kept["shown"].clone(),
            left_out: texts(&kept["leftOut"]),
            failed: own(kept, "failed"),
        });
        let standing = standing_of(&shown, kept.as_ref(), is_true(given, "synced"));
        assert_eq!(
            *said,
            json!({ "after": after, "standing": standing }),
            "{name}: {given}"
        );
    }
}

#[test]
fn a_ship_takes_the_route_the_typescript_gives_it() {
    for vector in vectors(include_str!("../../tests/vectors/shipRoutes.json")) {
        let (name, given, said) = (&vector["name"], &vector["input"], &vector["output"]);
        let ours = if let Some(asked) = given.get("route") {
            let chosen = asked
                .get("chosen")
                .map(|chosen| Route::read(chosen).unwrap());
            let short = is_true(asked, "approvalShort");
            let end = text_or_none(asked, "end");
            route_of(chosen, is_true(asked, "reviewable"), end, short)
        } else if let Some(needs) = given.get("needs") {
            let snapshot = |state: &str| json!({ "state": state, "rules": { "needs": needs } });
            assert!(!approval_short(&snapshot("merged").to_string()));
            approval_short(&snapshot("open").to_string()).into()
        } else {
            json!(under_way(
                text(given, "parameters"),
                text_or_none(given, "step")
            ))
        };
        assert_eq!(*said, ours, "{name}: {given}");
    }
}
