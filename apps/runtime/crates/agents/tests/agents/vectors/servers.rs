//! The person's servers and skills as each of their agents keeps them (`serverVectors.test.ts`).

use std::path::Path;

use althar_agents::json::{self, stringify};
use althar_agents::servers::keepers::{
    HeardServers, Keeps, keeper_of, parse_claude_list, parse_codex_json, parse_codex_table,
    parse_opencode_list,
};
use althar_agents::servers::{
    ServerSpec, SyncedAgent, agent_servers, as_written, claude_servers_in, codex_servers_in,
    opencode_servers_in, parse_jsonc, reference_of, repository_servers, same_server,
    skills_found_in, skills_in, toml_problem,
};
use althar_agents::system::{Computer, Place, Variables};
use serde::Deserialize as _;
use serde_json::{Value, json};

use super::{cases, held, text};
use crate::support::computer;
use crate::tree::{placed, staged, unplaced};

fn spec(value: &Value) -> ServerSpec {
    ServerSpec::deserialize(value).unwrap_or_else(|error| panic!("{value}: {error}"))
}

fn agent(input: &Value) -> SyncedAgent {
    SyncedAgent::deserialize(&input["agent"]).expect("an agent")
}

/// A computer whose home and environment are in a staged folder.
fn at(root: &Path, env: Option<&Value>) -> Computer {
    let env: Variables = env
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, value)| (name, placed(value.as_str().expect("a text"), root)))
        .collect();
    computer(Place::Linux, env, &root.join("home").to_string_lossy())
}

fn heard(list: Option<HeardServers>) -> Value {
    json!(list)
}

fn keeps(input: &Value) -> Value {
    let (keeper, spec) = (keeper_of(agent(input)), spec(&input["spec"]));
    let rest = json!({
        "cant": keeper.cant(&spec),
        "writes": keeper.writes(&spec),
        "lines": keeper.lines(&spec),
    });
    let (how, said) = match keeper.keeps {
        Keeps::Command { add, .. } => ("add", json!(add(&spec))),
        Keeps::File { entry, .. } => ("entry", stringify(&entry(&spec).into()).into()),
    };
    json::over(
        [(how.to_owned(), said)].into_iter().collect(),
        rest.as_object().expect("fields").clone(),
    )
    .into()
}

fn keeper(input: &Value) -> Value {
    let keeper = keeper_of(agent(input));
    let refused = input["refused"].as_array().expect("what was said");
    let home = |env: &[(&str, &str)]| {
        let env = Variables::from_iter(env.iter().copied());
        keeper.skills.at(&computer(Place::Linux, env, "/home"))
    };
    json!({
        "name": keeper.name,
        "program": keeper.program,
        "agent": keeper.agent,
        "file": keeper.file,
        "keeps": match keeper.keeps {
            Keeps::Command { remove, login, .. } => json!([remove("a b"), login("a b")]),
            Keeps::File { under, fresh, .. } => json!([under, fresh]),
        },
        "asks": keeper.asks.iter().map(|ask| ask.args).collect::<Vec<_>>(),
        "older": refused
            .iter()
            .map(|said| keeper.is_older(said.as_str().expect("a text")))
            .collect::<Vec<_>>(),
        "skills": {
            "named": keeper.skills.named,
            "alsoReads": keeper.skills.also_reads,
            "plugins": keeper.skills.plugins,
            "repository": keeper.skills.repository,
            "at": [home(&[]), home(&[("XDG_CONFIG_HOME", "/x")]), home(&[("XDG_CONFIG_HOME", "")])],
        },
    })
}

/// What is asked of a staged folder.
fn of_a_folder(input: &Value) -> Value {
    let (_folder, root) = staged(&input["tree"]);
    let answer = match text(input, "what") {
        "homes" => {
            let computer = at(&root, input.get("env"));
            json!(SyncedAgent::ALL.map(|agent| agent_servers(agent, &computer)))
        }
        "repository" => json!(repository_servers(&root)),
        "skills" => {
            let folders: Vec<String> = input["folders"]
                .as_array()
                .expect("folders")
                .iter()
                .map(|folder| root.join(folder.as_str().expect("a folder")))
                .map(|folder| folder.to_string_lossy().into_owned())
                .collect();
            json!({
                "seen": skills_in(&folders),
                "said": skills_found_in(&folders, '/'),
                "dollar": skills_found_in(&folders, '$'),
            })
        }
        other => panic!("{other}"),
    };
    unplaced(&answer, &root)
}

fn answered(input: &Value) -> Value {
    let what = text(input, "what");
    match what {
        "keeps" => return keeps(input),
        "keeper" => return keeper(input),
        "homes" | "repository" | "skills" => return of_a_folder(input),
        _ => {}
    }
    let given = &input["args"][0];
    let said = || given.as_str().expect("a text");
    match what {
        "parseJsonc" => json!(parse_jsonc(said()).map(|read| stringify(&read))),
        "claudeServersIn" => json!(claude_servers_in(given)),
        "codexServersIn" => json!(codex_servers_in(given)),
        "openCodeServersIn" => json!(opencode_servers_in(given)),
        "referenceOf" => json!(reference_of(said())),
        "runsOf" => json!(spec(given).runs()),
        "sameServer" => json!(same_server(&spec(given), &spec(&input["args"][1]))),
        "asWritten" => json!(as_written(&spec(given), &spec(&input["args"][1]))),
        "parseClaudeList" => heard(parse_claude_list(said())),
        "parseCodexJson" => heard(parse_codex_json(said())),
        "parseCodexTable" => heard(parse_codex_table(said())),
        "parseOpenCodeList" => heard(parse_opencode_list(said())),
        "readsToml" => json!(toml_problem(said()).is_none()),
        other => panic!("{other}"),
    }
}

#[test]
fn the_persons_servers_and_skills_are_kept_as_the_typescript_keeps_them() {
    let all = cases(include_str!("../../vectors/servers.json"));
    held(&all, all.iter().map(|case| answered(&case["input"])));
}

/// What a checkout puts where a `SKILL.md` goes doesn't hold a read up.
#[test]
fn a_device_or_a_pipe_is_no_skill() {
    let tree = json!({
        "to-a-device/SKILL.md": { "link": "/dev/zero" },
        "to-a-pipe/SKILL.md": { "link": "<root>/a-pipe/SKILL.md" },
        "a-pipe": { "folder": true },
        "plain/SKILL.md": "---\nname: plain\n---\n",
        "huge/SKILL.md": "---\nname: huge\n---\n",
    });
    let (_folder, root) = staged(&tree);
    let pipe = std::process::Command::new("mkfifo")
        .arg(root.join("a-pipe/SKILL.md"))
        .status();
    assert!(pipe.expect("mkfifo").success());
    let huge = std::fs::OpenOptions::new()
        .write(true)
        .open(root.join("huge/SKILL.md"));
    huge.expect("the file")
        .set_len(3 << 30)
        .expect("three gigabytes of nothing");
    let found = skills_in(&[root.to_string_lossy().into_owned()]);
    let names: Vec<&str> = found.iter().map(|skill| skill.name.as_str()).collect();
    assert_eq!(names, ["huge", "plain"]);
}
