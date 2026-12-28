//! A tool call as the record keeps it (packages/runtime/src/store/tools/toolCalls.ts; docs/architecture/07): the command
//! line and the paths its input names, without what it writes, and what the boundary refused it, read from what it printed
//! (ADR-071). Thread items and permission requests keep these; the rules read the whole input, in memory.

use std::sync::LazyLock;

use althar_kit::js::{self, Pattern, patterns};
use althar_record::json::Json;
use althar_rules::SECRET_PLACES;

/// The fields of a tool call's input that name a path.
pub const PATH_KEYS: [&str; 9] = [
    "file_path",
    "filePath",
    "path",
    "notebook_path",
    "old_path",
    "new_path",
    "destination",
    "source",
    "target",
];

/// How much of a command the store keeps. The rules read all of it, in memory.
pub const COMMAND_KEPT: usize = 4_000;
/// How much of a host's name it keeps: as long as one can be.
const HOST_KEPT: usize = 253;

patterns! {
    BARE_WORD = new(r"^[\w@%+=:,./-]+$");
    GUARDED = new(r"\(stopped by Althar: (default-branch|force-push|delete-branch)\)");
    // What a sandbox says when it stops a command: macOS's, and a read-only bind on Linux (bubblewrap).
    REFUSED_THERE = any_case(r"operation not permitted|read-only file system");
}

/// The command line in a tool call's raw input, as a shell would read it, when it names one (`commandIn`).
pub fn command_in(raw_input: &Json) -> Option<String> {
    let given = |name| raw_input.get(name).filter(|one| **one != Json::Null);
    match given("command").or_else(|| given("cmd"))? {
        Json::Text(command) => Some(command.clone()),
        Json::List(words) => {
            let words = words.iter().map(|word| match word {
                Json::Text(word) => Some(quoted(word)),
                _ => None,
            });
            Some(words.collect::<Option<Vec<_>>>()?.join(" "))
        }
        _ => None,
    }
}

fn quoted(word: &str) -> String {
    if BARE_WORD.test(word) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// What of a tool call's input the store keeps, and what was left out of it, as the record says it was cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Essentials {
    pub input: Json,
    pub cut: Vec<String>,
}

/// What of a tool call's input the store keeps (docs/architecture/07: no file contents, and so no secrets, in the record):
/// the command, the paths, the host a network request is for, and which files a patch touches, without what it writes. What
/// is left out is named. The rules decide on the whole input; this is only what is written down.
pub fn essentials(raw_input: Option<&Json>) -> Essentials {
    let given = match raw_input {
        Some(Json::Fields(given)) => given,
        None | Some(Json::Null) => {
            return Essentials {
                input: Json::Fields(Vec::new()),
                cut: Vec::new(),
            };
        }
        Some(_) => {
            return Essentials {
                input: Json::Fields(Vec::new()),
                cut: vec!["input".to_owned()],
            };
        }
    };
    let mut input: Vec<(String, Json)> = Vec::new();
    let mut cut = Vec::new();
    let mut keep = |key: &str, value: Json| input.push((key.to_owned(), value));
    for (key, value) in given {
        match (key.as_str(), value) {
            ("command" | "cmd", Json::Text(whole)) if js::length(whole) > COMMAND_KEPT => {
                let kept = format!("{}…", js::slice_to(whole, COMMAND_KEPT));
                keep(key, kept.into());
                cut.push(format!("{key} after {COMMAND_KEPT} characters"));
            }
            ("command" | "cmd", Json::Text(_) | Json::List(_)) => keep(key, value.clone()),
            ("command" | "cmd", _) => cut.push(key.clone()),
            (path, Json::Text(_)) if PATH_KEYS.contains(&path) => keep(key, value.clone()),
            // The host a network request is for (Claude Code's sandbox asks by it): a name, never a secret.
            ("host", Json::Text(host)) => keep(key, js::slice_to(host, HOST_KEPT).into()),
            // Whether a command asked to run outside its sandbox (ADR-071): what was counted as crossing it.
            ("dangerouslyDisableSandbox", Json::Bool(_)) => keep(key, value.clone()),
            // A patch's files, without their contents.
            ("changes", Json::List(changes)) => {
                let path = |change: &Json| {
                    let path = change.get("path").cloned();
                    Json::Fields(
                        path.map(|path| ("path".to_owned(), path))
                            .into_iter()
                            .collect(),
                    )
                };
                keep(key, Json::List(changes.iter().map(path).collect()));
                cut.push("changes (contents)".to_owned());
            }
            ("changes", Json::Fields(changes)) => {
                let nothing = |(path, _): &(String, Json)| (path.clone(), Json::Fields(Vec::new()));
                keep(key, Json::Fields(changes.iter().map(nothing).collect()));
                cut.push("changes (contents)".to_owned());
            }
            _ => cut.push(key.clone()),
        }
    }
    let input = Json::Fields(input);
    Essentials { input, cut }
}

/// The kind of what git's guard stopped, where a failed command's output says it did, by the line it ends with.
pub fn guard_stop_in(printed: &str) -> Option<&str> {
    GUARDED.exec::<2>(printed)?[1]
}

/// Where the person keeps keys, as a path a refusal names.
static KEPT_KEYS: LazyLock<Pattern> = LazyLock::new(|| {
    let places: Vec<String> = SECRET_PLACES.iter().map(|one| regex::escape(one)).collect();
    Pattern::new(&format!(r"/(?:{})(?:/|\b)", places.join("|")))
});

/// What the boundary refused a command, from what it printed: the kind git's guard names, whether the command then failed
/// or went on; or, where a sandbox holds the session and the command failed saying it couldn't, reading where keys are kept
/// or writing outside. A command that went on printing that has no mark of the sandbox's to tell it from one that printed a
/// log or a file saying it, so only the guard's mark counts there.
pub fn stopped_in(printed: &str, sandboxed: bool, failed: bool) -> Option<&str> {
    if let Some(guarded) = guard_stop_in(printed) {
        return Some(guarded);
    }
    if !sandboxed || !failed || !REFUSED_THERE.test(printed) {
        return None;
    }
    Some(if KEPT_KEYS.test(printed) {
        "credentials"
    } else {
        "outside"
    })
}
