//! What an agent's process is started with where it starts (`Agents.fromRegistry`, packages/runtime/src/store/instance/
//! config.ts): git works in it, held as Althar holds it, and none of the person's sign-ins reach one that reads what a
//! stranger wrote.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;

use althar_agents::processes::child_environment;
use althar_agents::registry::{Adapters, Agent, LaunchSpec, Registry, Sandbox, SessionOptions};
use althar_agents::system::{Computer, Variables};
use althar_rt_place::agents::reaching::{Start, launch_in, without_sign_ins};

fn agent() -> Agent {
    let adapters = Adapters::new("node", Path::new("/nowhere"));
    let registry = Registry::with_sandbox(Computer::here(), adapters, Sandbox::found(false));
    let registry = registry.unwrap();
    // Codex as the registry has it, but for its program, which isn't here.
    let mut entry = serde_json::to_value(registry.get("codex").unwrap().entry()).unwrap();
    entry["launch"] = serde_json::json!({ "command": "codex", "args": [] });
    entry.as_object_mut().unwrap().remove("cli");
    registry.agent(serde_json::from_value(entry).unwrap())
}

/// A home whose person is signed in to a host, as git's helper and its tool's folder have it.
fn signed_in(home: &Path) -> Variables {
    let helper = "[credential]\n\thelper = \"!f() { echo username=someone; echo password=made-up-for-a-test; }; f\"\n";
    std::fs::write(home.join(".gitconfig"), helper).unwrap();
    std::fs::create_dir_all(home.join("gh")).unwrap();
    let home = home.to_string_lossy();
    Variables::from_iter([
        ("HOME", home.as_ref()),
        ("PATH", std::env::var("PATH").unwrap().as_str()),
        ("GH_CONFIG_DIR", &format!("{home}/gh")),
    ])
}

fn started(untrusted: bool, env: Variables, parent: &Variables, signed_out: &str) -> Variables {
    let options = SessionOptions {
        untrusted,
        ..SessionOptions::default()
    };
    let start = Start {
        options,
        ..Start::of("/work", env)
    };
    let signed_out = untrusted.then(|| without_sign_ins(signed_out));
    let spec: LaunchSpec = launch_in(&agent(), &start, signed_out.as_ref()).unwrap();
    child_environment(&spec, parent)
}

fn git(env: &Variables, folder: &Path, args: &[&str], input: &str) -> (bool, String) {
    use std::io::Write as _;
    let mut git = Command::new("git");
    git.args(args).current_dir(folder);
    git.env_clear().envs(env.iter());
    git.stdin(std::process::Stdio::piped());
    git.stdout(std::process::Stdio::piped());
    git.stderr(std::process::Stdio::piped());
    let mut git = git.spawn().unwrap();
    git.stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let done = git.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stdout).trim().to_owned();
    (done.status.success(), said)
}

const ASKED: &str = "protocol=https\nhost=example.com\n\n";

#[test]
fn the_persons_git_sign_in_does_not_reach_an_agent_that_reviews_a_strangers_change() {
    let folder = tempfile::tempdir().unwrap();
    let (home, none) = (folder.path().join("home"), folder.path().join("none"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&none).unwrap();
    let parent = signed_in(&home);
    let none = none.to_string_lossy();
    let reviews = started(true, Variables::none(), &parent, &none);
    for tool in ["GH_CONFIG_DIR", "GLAB_CONFIG_DIR"] {
        assert_eq!(reviews.get(tool), Some(none.as_ref()));
    }
    let (filled, said) = git(&reviews, &home, &["credential", "fill"], ASKED);
    assert!(!filled && !said.contains("made-up-for-a-test"), "{said}");
    let read = |setting| git(&reviews, &home, &["config", setting], "").1;
    assert_eq!(read("safe.bareRepository"), "explicit");
    assert_eq!(read("branch.autoSetupMerge"), "false");
    assert_eq!(reviews.get("GIT_CONFIG_NOSYSTEM"), Some("1"));

    // A task's own lead keeps the person's helpers, and no more.
    let leads = started(false, Variables::none(), &parent, &none);
    let (filled, said) = git(&leads, &home, &["credential", "fill"], ASKED);
    assert!(filled && said.contains("made-up-for-a-test"), "{said}");
}
