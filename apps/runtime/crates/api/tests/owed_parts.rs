//! `apps/runtime/owedParts.json` names what a call this runtime serves still refuses as not served yet, by the words the
//! code owes it in, and what each waits for. It only shrinks: a part served leaves it (`ALTHAR_OWED=update cargo test -p
//! althar-rt-api --test owed_parts` takes it out), and nothing puts one in but a person. What is answered as done with
//! something left out is in it too, by hand: no code says so.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use althar_rt_api::router::SERVED;
use serde_json::Value;

fn crates() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn ledger() -> PathBuf {
    crates().join("../owedParts.json")
}

/// The Rust files beneath a folder, but for what only tests use (a crate's `testing`).
fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.file_stem().is_some_and(|stem| stem == "testing") {
            continue;
        }
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            found.push(path);
        }
    }
}

/// The words of each part a file owes. `ActError::owed` takes them as they are written, so none is missed here;
/// `ReadError::Owed` is matched on too, by a name.
fn owed_in(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap();
    let said = |made: &str, always: bool| {
        let mut parts = Vec::new();
        for (_, after) in text
            .match_indices(made)
            .map(|(at, _)| text.split_at(at + made.len()))
        {
            let words = after.trim_start().strip_prefix('"');
            assert!(
                words.is_some() || !always,
                "{}: write what is owed in words where it is owed, for apps/runtime/owedParts.json to name it",
                path.display()
            );
            parts.extend(
                words
                    .and_then(|words| words.split('"').next())
                    .map(str::to_owned),
            );
        }
        parts
    };
    let mut parts = said("ActError::owed(", true);
    parts.extend(said("ReadError::Owed(", false));
    parts
}

/// Every part the crates owe.
fn owed() -> BTreeSet<String> {
    let mut files = Vec::new();
    for one in fs::read_dir(crates()).unwrap() {
        let source = one.unwrap().path().join("src");
        if source.is_dir() {
            sources(&source, &mut files);
        }
    }
    files.iter().flat_map(|path| owed_in(path)).collect()
}

fn part(entry: &Value) -> &str {
    entry["part"].as_str().unwrap()
}

#[test]
fn the_ledger_names_each_part_the_code_owes() {
    let owed = owed();
    let mut kept: Value = serde_json::from_str(&fs::read_to_string(ledger()).unwrap()).unwrap();
    let refused = kept["refused"].as_array_mut().unwrap();
    let named: BTreeSet<String> = refused.iter().map(|one| part(one).to_owned()).collect();
    assert_eq!(named.len(), refused.len(), "a part is named once");
    let new: Vec<_> = owed.difference(&named).collect();
    assert!(
        new.is_empty(),
        "Served calls refuse parts apps/runtime/owedParts.json doesn't name. Serve them, or write them there with what they wait for: {new:?}"
    );
    let gone: Vec<_> = named.difference(&owed).collect();
    if gone.is_empty() {
        return;
    }
    assert!(
        std::env::var("ALTHAR_OWED").is_ok_and(|asked| asked == "update"),
        "apps/runtime/owedParts.json names parts no code owes now: ALTHAR_OWED=update takes them out: {gone:?}"
    );
    refused.retain(|one| owed.contains(part(one)));
    let written = serde_json::to_string_pretty(&kept).unwrap();
    fs::write(ledger(), format!("{written}\n")).unwrap();
}

/// Each says which calls it is of, all of them served: one that isn't is in `owed.json` whole.
#[test]
fn the_ledger_names_served_calls() {
    let kept: Value = serde_json::from_str(&fs::read_to_string(ledger()).unwrap()).unwrap();
    for entry in ["refused", "leftOut"]
        .iter()
        .flat_map(|table| kept[table].as_array().unwrap())
    {
        for call in entry["of"].as_array().unwrap() {
            assert!(
                SERVED.contains(&call.as_str().unwrap()),
                "{call} isn't served"
            );
        }
        for told in ["what", "waits"] {
            assert!(
                entry[told].as_str().is_some_and(|words| !words.is_empty()),
                "{entry}"
            );
        }
    }
}
