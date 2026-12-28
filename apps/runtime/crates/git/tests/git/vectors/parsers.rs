//! What is read of a text by itself, and of the files that link a worktree (parserVectors.test.ts).

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use althar_git::address::{host_name_of, parse_remote, redact_url};
use althar_git::environment::{Environment, ssh_environment};
use althar_git::failure::{Ending, System, no_git};
use althar_git::forks::{
    By, Fork, Forks, Named, Parent, Place, Remote, address_like, base_branch, fork_said,
    from_parent, on_remote, work_remotes,
};
use althar_git::identity::{
    Identity, Person, Resolved, Source, configured_in, test_identity_in, test_identity_warning,
};
use althar_git::push_guard::Guards;
use althar_git::said::{git_line, git_summary, home_shortened, redacted, subcommand_of};
use althar_git::sign_in::signed_in;
use althar_git::ssh_hosts::canonical_host;
use althar_git::worktree_links::{
    Link, OnBranch, Taken, link_broke, link_of, taken_from, worktree_at,
};
use althar_git::{GitFailure, Target, git_in};
use serde_json::{Value, json};

use super::{cases, held};
use crate::support::{folder, text, write};

const HOME: &str = "/home/someone";

fn word(value: &Value) -> &str {
    value.as_str().expect("text")
}

fn maybe(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn words(value: &Value) -> Vec<String> {
    let all = value.as_array().into_iter().flatten();
    all.map(|one| word(one).to_owned()).collect()
}

fn borrowed(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).collect()
}

fn failure(value: &Value) -> GitFailure {
    let timeout = value["timeout"].as_u64().map(Duration::from_millis);
    GitFailure {
        args: words(&value["args"]),
        cwd: word(&value["cwd"]).into(),
        stderr: word(&value["stderr"]).to_owned(),
        reason: maybe(&value["reason"]),
        code: value["code"].as_i64(),
        signal: maybe(&value["signal"]),
        timed_out: timeout,
        ..GitFailure::default()
    }
}

fn source_from(value: &Value) -> Option<Source> {
    value.is_object().then(|| Source {
        value: word(&value["value"]).to_owned(),
        key: word(&value["key"]).to_owned(),
        origin: word(&value["origin"]).to_owned(),
    })
}

fn source(of: &Source) -> Value {
    json!({ "value": of.value, "key": of.key, "origin": of.origin })
}

fn person(value: &Value) -> Person {
    let resolved = &value["resolved"];
    Person {
        resolved: resolved.is_object().then(|| Resolved {
            name: word(&resolved["name"]).to_owned(),
            email: word(&resolved["email"]).to_owned(),
        }),
        name: source_from(&value["name"]),
        email: source_from(&value["email"]),
    }
}

fn remotes(value: &Value) -> Vec<Remote> {
    let all = value.as_array().expect("remotes").iter();
    all.map(|remote| Remote {
        name: word(&remote["name"]).to_owned(),
        url: word(&remote["url"]).to_owned(),
    })
    .collect()
}

fn named(value: &Value) -> Named {
    Named {
        path: words(&value["path"]),
        addresses: words(&value["addresses"]),
    }
}

fn parent(value: &Value) -> Option<Parent> {
    value.is_object().then(|| Parent {
        named: named(value),
        source: value.get("source").map(named),
    })
}

fn fork(of: &Fork) -> Value {
    json!({
        "fork": { "url": of.fork.url, "path": of.fork.path, "remote": of.fork.remote },
        "upstream": { "url": of.upstream.url, "path": of.upstream.path, "remote": of.upstream.remote },
        "by": match of.by {
            By::Host => "host",
            By::Names => "names",
        },
    })
}

/// A repository a host named, as it was given: with its addresses only where there were any said.
fn named_as(of: &Named, given: &Value) -> Value {
    let mut told = json!({ "path": of.path });
    if given.get("addresses").is_some() {
        told["addresses"] = json!(of.addresses);
    }
    told
}

/// What a fork's remotes make it, by a host's answer kept or given, or by their names.
fn forked(input: &Value) -> Value {
    let forks = Forks::default();
    let list = remotes(&input["remotes"]);
    let origin = list.first().map_or("", |remote| remote.url.as_str());
    let mut changed = Value::Null;
    let made = if let Some(read) = input.get("read") {
        let path = words(&read["path"]);
        let scm = input["scm"] == true;
        changed = json!(forks.tell_of(origin, &path, Some(parent(&read["parent"])), 1, scm));
        forks.fork_of(&list)
    } else if let Some(place) = input.get("place") {
        let place = Place {
            context: words(&place["context"]),
            scm: place["scm"] == true,
        };
        fork_said(&list, parent(&input["parent"]).as_ref(), &place)
    } else {
        forks.fork_of(&list)
    };
    let told = forks.told_of(origin).map(|told| {
        let given = &input["read"]["parent"];
        let parent = told.parent.map(|parent| {
            let mut said = named_as(&parent.named, given);
            if let Some(source) = &parent.source {
                said["source"] = named_as(source, &given["source"]);
            }
            said
        });
        json!({ "at": told.at, "parent": parent, "context": told.place.context, "scm": told.place.scm })
    });
    let base = made
        .as_ref()
        .and_then(|made| from_parent(input["base"].as_str(), made));
    json!({ "changed": changed, "told": told, "fork": made.as_ref().map(fork), "fromParent": base })
}

/// What a worktree's link comes to by its files.
fn linked(input: &Value) -> Value {
    let root = folder();
    let place = text(&root);
    for (path, said) in input["files"].as_object().expect("files") {
        write(&root.join(path), word(said).replace("<root>", place));
    }
    let task = root.join("task");
    let link = link_of(&task);
    let branch = match &input["branch"] {
        Value::Null => OnBranch::Unknown,
        Value::Bool(_) => OnBranch::Never,
        branch => OnBranch::Named(word(branch).to_owned()),
    };
    let taken = taken_from(&task, &link, &root.join("main"), &branch);
    let made = json!({
        "link": match &link {
            Link::Fine => json!({ "state": "fine" }),
            Link::Missing => json!({ "state": "missing" }),
            Link::NotLinked => json!({ "state": "not_linked" }),
            Link::Broken { why, gitdir } => {
                json!({ "state": "broken", "why": why.as_str(), "gitdir": gitdir })
            }
        },
        "taken": taken.map(|taken| match taken {
            Taken::Folder(folder) => json!({ "folder": folder }),
            Taken::Branch(branch) => json!({ "branch": branch }),
        }),
        "worktree": worktree_at(&task.join("deep"), &root),
        "beside": worktree_at(&task.join("deep"), &root.join("tas")),
    });
    serde_json::from_str(&made.to_string().replace(place, "<root>")).expect("JSON still")
}

/// The hooks folder, each file's text and mode.
fn guard() -> Value {
    let root = folder();
    let made = Guards::default().guard(&root).expect("made");
    let top = made.hooks.parent().expect("its folder");
    let mut listed = Vec::new();
    let mut folders = vec![top.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path.clone());
            }
            listed.push(path);
        }
    }
    listed.sort();
    let one = |path: &std::path::PathBuf| {
        let said = path.is_file().then(|| {
            let text = fs::read_to_string(path).expect("a script");
            text.replace(self::text(&root), "<root>")
        });
        let within = path.strip_prefix(top).expect("within");
        json!({ "path": within, "mode": path.is_file().then(|| mode(path)), "text": said })
    };
    listed.iter().map(one).collect()
}

#[cfg(unix)]
fn mode(path: &Path) -> String {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = fs::metadata(path).expect("a file").permissions().mode();
    format!("{:o}", mode & 0o777)
}

#[cfg(not(unix))]
fn mode(_: &Path) -> String {
    "755".to_owned()
}

fn system(platform: &str) -> System {
    match platform {
        "darwin" => System::Macos,
        "win32" => System::Windows,
        _ => System::Linux,
    }
}

fn read(function: &str, input: &Value) -> Value {
    match function {
        "redactUrl" => json!(redact_url(word(input))),
        "hostNameOf" => json!(host_name_of(word(input))),
        "parseRemote" => {
            json!(parse_remote(word(input)).map(|at| json!({ "host": at.host, "path": at.path })))
        }
        "canonicalHost" => json!(canonical_host(word(input))),
        "gitLine" => json!(git_line(word(input), Some(HOME))),
        "redacted" => json!(redacted(word(input))),
        "homeShortened" => json!(home_shortened(word(&input["text"]), word(&input["home"]))),
        "gitSummary" => json!(git_summary(&failure(input), Some(HOME))),
        "subcommandOf" => json!(subcommand_of(&words(input))),
        "linkBroke" => json!(link_broke(word(input))),
        "noGit" => {
            let ending = Ending {
                start_code: input["code"].as_str(),
                stderr: word(&input["stderr"]),
            };
            let there = input["there"] == true;
            let missing = no_git(ending, there, system(word(&input["platform"])));
            json!(missing.map(System::as_str))
        }
        "gitIn" => {
            let at = git_in(Path::new(word(input)), &["status"], Path::new("/home"));
            let args: Vec<&str> = at.args.iter().filter_map(|arg| arg.to_str()).collect();
            json!({ "args": args, "home": at.cwd == Path::new("/home") })
        }
        "sshEnvironment" => {
            let given = input.as_object().expect("variables").iter();
            let given = given.map(|(name, value)| (name.clone(), word(value).to_owned()));
            let set: HashMap<_, _> = ssh_environment(&Environment::of(given))
                .into_iter()
                .collect();
            json!(set)
        }
        "signedIn" => json!(signed_in(&Target {
            url: String::new(),
            header: maybe(input),
        })),
        "configuredIn" => {
            let keys = configured_in(Path::new("/w/repo"), word(input));
            let mut keys: Vec<&Source> = keys.values().collect();
            keys.sort_by_key(|one| one.key.encode_utf16().collect::<Vec<_>>());
            keys.into_iter().map(source).collect()
        }
        "testIdentity" => {
            let who = Identity {
                author: person(&input["author"]),
                committer: person(&input["committer"]),
            };
            let found: Value = test_identity_in(&who).iter().map(source).collect();
            json!({ "in": found, "warning": test_identity_warning(&who) })
        }
        "forkOf" => forked(input),
        "addressLike" => {
            let list = |name: &str| words(&input[name]);
            let like = word(&input["like"]);
            json!(address_like(
                like,
                &list("path"),
                &list("own"),
                &list("context")
            ))
        }
        "onRemote" => {
            let (name, remotes) = (word(&input["ref"]), words(&input["names"]));
            let remotes = borrowed(&remotes);
            let on = on_remote(name, &remotes)
                .map(|on| json!({ "remote": on.remote, "branch": on.branch }));
            json!({
                "on": on,
                "base": base_branch(name, false, &remotes),
                "local": base_branch(name, true, &remotes),
            })
        }
        "workRemotes" => {
            let recorded = words(&input["recorded"]);
            json!(work_remotes(&remotes(&input["remotes"]), &recorded))
        }
        "links" => linked(input),
        "guard" => guard(),
        _ => panic!("no function is named {function}"),
    }
}

#[test]
fn everything_read_is_read_as_the_typescript_reads_it() {
    let mut cases = cases(include_str!("../../vectors/parsers.json"));
    assert!(cases.len() > 3_000, "only {} cases", cases.len());
    let function = |case: &Value| {
        let name = word(&case["name"]);
        name.split('/').next().expect("a function").to_owned()
    };
    // Their paths are written as the computer that kept them has them.
    let by_path = ["configuredIn", "links", "guard"];
    cases.retain(|case| cfg!(unix) || !by_path.contains(&function(case).as_str()));
    let made = cases
        .iter()
        .map(|case| read(&function(case), &case["input"]));
    held(&cases, made);
}
