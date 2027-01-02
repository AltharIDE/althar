//! A repository's recorded setup (ADR-023; packages/runtime/src/workspace/launches/{setups,recordedSetup}.ts), as its
//! binding's column keeps it: read where it is shown and replayed, and tidied as the person gives it.

use std::sync::LazyLock;

use althar_agents::paths::normalize;
use althar_agents::system::System;
use althar_kit::js::{self, Pattern};
use althar_record::fields;
use althar_record::json::Json;
use althar_rules::commands::tears_down;
use serde::{Deserialize, Deserializer};

/// At most how many commands a recorded setup runs, and how long each may be.
const MOST_COMMANDS: usize = 20;
const LONGEST_COMMAND: usize = 2_000;

/// A repository's setup as a lead recorded it, or the person changed it: what Althar replays in each new task's worktree.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recorded {
    /// Ignored files and folders to copy from the person's checkout, from the repository's root.
    pub copy: Vec<String>,
    /// The commands that get it ready, run one after another from the repository's folder, until one fails.
    pub commands: Vec<String>,
    /// The commands that undo what those started outside the folder (a container, a database), run in a task's folder just
    /// before it goes; none for none, as a setup recorded before there were any.
    #[serde(default, deserialize_with = "there")]
    pub teardown: Option<Vec<String>>,
    /// When it was recorded.
    pub at: String,
    /// The task whose lead recorded it; none for the person's.
    #[serde(deserialize_with = "or_none")]
    pub task_id: Option<String>,
}

/// A field that may be left out, and is never null.
fn there<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Vec<String>>, D::Error> {
    Vec::deserialize(from).map(Some)
}

/// A field that may be null, and is never left out.
fn or_none<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    Option::deserialize(from)
}

/// A binding's recorded setup, as its column keeps it; none for none, or one that can't be read.
pub fn recorded_of(kept: Option<&str>) -> Option<Recorded> {
    serde_json::from_str(kept?).ok()
}

/// A setup as Althar keeps it: the files it copies, the commands that get a folder ready, and those that undo them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidy {
    pub copy: Vec<String>,
    pub commands: Vec<String>,
    pub teardown: Vec<String>,
}

impl Tidy {
    /// Its column, recorded at `at` by the person: no task's lead recorded it, so a lead asks before replacing it.
    pub fn recorded_by_person(&self, at: &str) -> String {
        fields! {
            "copy" => self.copy.clone(),
            "commands" => self.commands.clone(),
            "teardown" => self.teardown.clone(),
            "at" => at,
            "taskId" => Json::Null,
        }
        .text()
    }
}

/// A path a setup copies: from the repository's root, inside it, and never in its `.git`.
pub fn copyable_path(path: &str) -> Option<String> {
    static DRIVE: LazyLock<Pattern> = LazyLock::new(|| Pattern::any_case(r"^[a-z]:"));
    let tidy = normalize(System::here(), js::trim(path)).replace('\\', "/");
    let tidy = tidy.trim_end_matches('/');
    if tidy.is_empty() || tidy == "." || tidy.starts_with('/') || DRIVE.test(tidy) {
        return None;
    }
    let outside = tidy.split('/').any(|part| part == "..");
    let in_git = tidy.split('/').next() == Some(".git");
    (!outside && !in_git).then(|| tidy.to_owned())
}

/// Lines as given, each trimmed, blank ones dropped.
fn lines_in(given: &[String]) -> Vec<String> {
    let lines = given.iter().map(|one| js::trim(one));
    lines
        .filter(|one| !one.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A setup as a lead or the person gave it, tidied: its commands and its teardown without blank lines, its files from the
/// repository's root, once each; or, where it can't be kept, why, in words for whoever gave it. A teardown runs with
/// nobody asked as a folder goes, so it undoes only what is on this computer: one that tears down, deletes or publishes
/// what reaches past it, which always asks, is refused.
pub fn setup_of(copy: &[String], commands: &[String], teardown: &[String]) -> Result<Tidy, String> {
    let commands = lines_in(commands);
    let teardown = lines_in(teardown);
    let named = lines_in(copy);
    let mut copy: Vec<String> = Vec::new();
    let mut outside: Vec<&str> = Vec::new();
    for one in &named {
        match copyable_path(one) {
            None => outside.push(one),
            Some(path) if copy.contains(&path) => {}
            Some(path) => copy.push(path),
        }
    }
    if !outside.is_empty() {
        return Err(format!(
            "Name each file to copy from the repository's root, inside it and not in .git: {}.",
            outside.join(", ")
        ));
    }
    for lines in [&commands, &teardown] {
        let long = |one: &String| js::length(one) > LONGEST_COMMAND;
        if lines.len() > MOST_COMMANDS || lines.iter().any(long) {
            return Err(format!(
                "Give at most {MOST_COMMANDS} commands, each under {LONGEST_COMMAND} characters: put a longer one in a script of the repository's."
            ));
        }
    }
    let reaching: Vec<&str> = teardown
        .iter()
        .map(String::as_str)
        .filter(|line| tears_down(line))
        .collect();
    if !reaching.is_empty() {
        return Err(format!(
            "A teardown undoes only what the setup made on this computer, as it runs with nobody asked; tearing down, deleting or publishing what reaches past it always asks: {}.",
            reaching.join("; ")
        ));
    }
    Ok(Tidy {
        copy,
        commands,
        teardown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_copies_only_from_inside_the_repository() {
        for (given, kept) in [
            (" .env ", Some(".env")),
            ("./config//local.json", Some("config/local.json")),
            ("a/../b/", Some("b")),
            ("", None),
            (".", None),
            ("/etc/passwd", None),
            ("C:\\secrets", None),
            ("../beside", None),
            ("a/../../beside", None),
            (".git/config", None),
            ("x/../.git", None),
            ("deep/.git/config", Some("deep/.git/config")),
        ] {
            assert_eq!(copyable_path(given).as_deref(), kept, "{given}");
        }
    }

    #[test]
    fn a_recorded_setup_reads_only_as_it_is_kept() {
        let whole = r#"{"copy":[".env"],"commands":["bun install"],"at":"2026-01-01T00:00:00.000Z","taskId":null}"#;
        assert_eq!(recorded_of(Some(whole)).unwrap().teardown, None);
        for broken in [
            r#"{"copy":[],"commands":[],"at":"x"}"#,
            r#"{"copy":[],"commands":[],"teardown":null,"at":"x","taskId":null}"#,
            r#"{"copy":[1],"commands":[],"at":"x","taskId":null}"#,
            "not json",
        ] {
            assert_eq!(recorded_of(Some(broken)), None, "{broken}");
        }
        assert_eq!(recorded_of(None), None);
    }
}
