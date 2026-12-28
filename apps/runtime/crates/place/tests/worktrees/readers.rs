//! What is read of a text by itself, on what it is made for and on pieces of it in any order.

use std::path::Path;

use althar_git::GitFailure;
use althar_rt_place::worktrees::checkouts::{
    Checkout, Holdup, Midway, holdup_of, listed, overwritten_by, untracked_of,
};
use althar_rt_place::worktrees::code::names::{
    looks_like_path, looks_like_symbol, near_names, parse_name, within_folder,
};
use althar_rt_place::worktrees::diff_lines::{LINES_SHOWN, changed_stretch, parse_diff};
use althar_rt_place::worktrees::hunks::{carried_line, follow_line, hunks_of};
use althar_rt_place::worktrees::review_copy::{evidence_folder_of, merge_copy_of, review_copy_of};
use serde_json::{Map, Value, json};

/// The fields that are there, as an object leaves the others out.
fn said(fields: impl IntoIterator<Item = (&'static str, Option<Value>)>) -> Value {
    let there = fields.into_iter();
    let there = there.filter_map(|(name, value)| Some((name.to_owned(), value?)));
    Value::Object(there.collect::<Map<_, _>>())
}

fn list(value: &Value) -> Vec<String> {
    let all = value.as_array().into_iter().flatten();
    all.map(|one| one.as_str().expect("text").to_owned())
        .collect()
}

fn checkout(value: &Value) -> Checkout {
    Checkout {
        branch: value["branch"].as_str().map(str::to_owned),
        head: value["head"].as_str().expect("a head").to_owned(),
        uncommitted: list(&value["uncommitted"]),
        untracked: list(&value["untracked"]),
        midway: (value["midway"] == "merge").then_some(Midway::Merge),
    }
}

fn read(name: &str, input: &Value) -> Value {
    let maybe = |at: usize| input[at].as_str();
    let text = |at: usize| maybe(at).expect("text");
    let number = |at: usize| input[at].as_i64().expect("a number");
    match name {
        "parseDiff" => {
            let limit = input[1]
                .as_u64()
                .map(|limit| usize::try_from(limit).expect("a limit"));
            let read = parse_diff(text(0), limit.unwrap_or(LINES_SHOWN));
            json!({ "lines": read.lines, "truncated": read.truncated })
        }
        "changedStretch" => {
            let (was, now) = changed_stretch(text(0), text(1));
            json!([Vec::from_iter(was), Vec::from_iter(now)])
        }
        "hunksOf" => hunks_of(text(0))
            .iter()
            .map(|hunk| {
                json!({
                    "oldStart": hunk.old_start,
                    "oldCount": hunk.old_count,
                    "newStart": hunk.new_start,
                    "newCount": hunk.new_count,
                })
            })
            .collect(),
        "followLine" => follow_line(&hunks_of(text(0)), number(1)).into(),
        "carriedLine" => {
            let carried = carried_line(&hunks_of(text(0)), number(1));
            json!({ "line": carried.line, "changed": carried.changed })
        }
        "parseName" => parse_name(text(0)).map_or(Value::Null, |name| {
            said([
                ("name", Some(name.name.into())),
                ("line", name.line.map(Value::from)),
                ("end", name.end.map(Value::from)),
            ])
        }),
        "looksLikePath" => looks_like_path(text(0)).into(),
        "looksLikeSymbol" => looks_like_symbol(text(0)).into(),
        "withinFolder" => within_folder(text(0), text(1), text(2) == "win32").into(),
        "nearNames" => {
            let files = list(&input[0]);
            near_names(files.iter().map(String::as_str), text(1)).into()
        }
        "untrackedOf" => {
            let of = untracked_of(&list(&input[0]));
            json!({ "count": of.count, "folders": of.folders })
        }
        "listed" => listed(&list(&input[0])).into(),
        "overwrittenBy" => overwritten_by(&GitFailure {
            stderr: text(0).to_owned(),
            ..GitFailure::default()
        })
        .into(),
        "holdupOf" => {
            let of = checkout(&input[0]);
            let also = list(&input[3]);
            let also: Vec<&str> = also.iter().map(String::as_str).collect();
            let held = match holdup_of(&of, text(1), text(2), &also) {
                None => Value::Null,
                Some(Holdup::Changes(files)) => json!({ "kind": "changes", "files": files }),
                Some(Holdup::Branch(branch)) => json!({ "kind": "branch", "branch": branch }),
            };
            json!([of.is_clean(), held])
        }
        "the copies of" => {
            let worktree = Path::new(text(0));
            let copy = review_copy_of(worktree);
            json!([
                copy,
                merge_copy_of(worktree, input[1].as_i64()),
                evidence_folder_of(&copy)
            ])
        }
        other => panic!("no reader is named {other}"),
    }
}

#[test]
fn every_reader_reads_what_the_typescript_reads() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../vectors/readers.json"))
        .expect("the vectors are JSON");
    assert!(cases.len() > 1_000, "only {} cases", cases.len());
    let mut differ = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().expect("a name");
        let (reader, _) = name.rsplit_once(' ').expect("its number");
        let made = read(reader, &case["input"]);
        if made != case["output"] {
            differ.push(format!(
                "{name}: {}\n  TypeScript: {}\n  Rust:       {made}",
                case["input"], case["output"]
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} cases differ from the TypeScript:\n{}",
        differ.len(),
        cases.len(),
        differ[..differ.len().min(12)].join("\n")
    );
}

/// JavaScript cuts a character of two halves where one half is shared, and no text here can hold a half.
#[test]
fn a_character_is_never_cut_in_two() {
    let marked = |mark: &str| Some(mark.to_owned());
    assert_eq!(
        changed_stretch("so it goes 😀 on", "so it goes 😃 on"),
        (marked("😀"), marked("😃"))
    );
}
