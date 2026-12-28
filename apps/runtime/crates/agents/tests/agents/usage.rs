//! An agent asked about its account's plan, with a program of the test's own in its place: what it is given, and that
//! nothing of it is left once it has answered or whoever asked has gone. What is said and heard is held against the
//! TypeScript's client in `usageLive.test.ts`.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::system::{Computer, Place, Variables};
use althar_agents::usage::{
    Asking, read_agent_usage, read_opencode_credentials, read_opencode_go_usage,
};
use althar_kit::background::Background;
use althar_kit::clock::SystemClock;
use althar_kit::machine::reader::runs;
use althar_kit::machine::spawner::Lanes;
use serde_json::{Value, json};

use crate::support::{computer, packages, registry, until};

const LONG: Duration = Duration::from_secs(20);

/// A folder with a program of this name, and an environment that finds it.
fn program(name: &str, script: &str) -> (tempfile::TempDir, Variables) {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join(name);
    std::fs::write(&file, format!("#!/bin/sh\n{script}\n")).expect("a program");
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&file, mode).expect("one that runs");
    let path = format!("{}:/usr/bin:/bin", folder.path().display());
    let env = [
        ("PATH", path.as_str()),
        ("ALTHAR_TEST_PROVIDER_KEY", "not-for-an-agent"),
        ("CODEX_HOME", "/accounts/usual"),
    ];
    (folder, Variables::from_iter(env))
}

fn here(env: &Variables) -> Computer {
    computer(Place::Linux, env.clone(), "/home")
}

async fn asked(folder: &Path, env: &Variables, home: &str, within: Duration) -> Value {
    let background = Background::new(SystemClock::shared());
    let processes = Processes::new(&background, env.clone());
    let registry = registry(here(env), folder, false);
    let codex = registry.get("codex").expect("Codex");
    let home = Variables::from_iter([("CODEX_HOME", home)]);
    json!(read_agent_usage(codex, &processes, &Asking { home, within }).await)
}

/// Refuses in the words it is given, once it has written its pid down.
fn refusing(words: &str) -> String {
    format!(
        "echo $$ > \"$0.pid\"; read asked; printf '{{\"id\":1,\"error\":{{\"message\":\"%s\"}}}}\\n' \"{words}\"; read more"
    )
}

fn pid(folder: &Path) -> Option<u32> {
    let said = std::fs::read_to_string(folder.join("codex.pid")).ok()?;
    said.trim().parse().ok()
}

#[tokio::test]
async fn each_account_is_asked_in_its_own_home_with_only_what_an_agent_may_have() {
    let (folder, env) = program(
        "codex",
        &refusing("$CODEX_HOME|$ALTHAR_TEST_PROVIDER_KEY|$1"),
    );
    let own = |home| asked(folder.path(), &env, home, LONG);
    let (work, play) = (own("/accounts/work").await, own("/accounts/play").await);
    let said = |home| json!({ "kind": "failed", "message": format!("{home}||app-server") });
    assert_eq!(
        (work, play),
        (said("/accounts/work"), said("/accounts/play"))
    );
    let pid = pid(folder.path()).expect("its pid");
    assert!(until(LONG, || !runs(pid)).await);
}

#[tokio::test]
async fn one_that_never_answers_is_given_up_on_and_stopped() {
    let (folder, env) = program("codex", "echo $$ > \"$0.pid\"; exec sleep 60");
    let within = Duration::from_millis(500);
    let read = asked(folder.path(), &env, "/a", within).await;
    let late = json!({ "kind": "failed", "message": "Codex didn’t answer in time." });
    assert_eq!(read, late);
    let first = pid(folder.path()).expect("its pid");
    assert!(until(LONG, || !runs(first)).await);

    // Whoever asked goes before it answers.
    std::fs::remove_file(folder.path().join("codex.pid")).expect("asked again");
    let asking = asked(folder.path(), &env, "/a", LONG);
    let started = until(LONG, || pid(folder.path()).is_some());
    tokio::select! {
        read = asking => panic!("it answered: {read}"),
        started = started => assert!(started),
    }
    let second = pid(folder.path()).expect("its pid");
    assert!(until(LONG, || !runs(second)).await);
}

#[tokio::test]
async fn opencodes_sign_ins_and_limits_are_asked_in_the_accounts_home() {
    const SCRIPT: &str = r#"case "$1" in
auth) echo "[{\"id\":\"$XDG_DATA_HOME$ALTHAR_TEST_PROVIDER_KEY\",\"connections\":[{\"method\":\"key\"}]}]" ;;
*) echo "$XDG_DATA_HOME: $*" >&2; exit 1 ;;
esac"#;
    let (_folder, env) = program("opencode", SCRIPT);
    let packages = packages();
    let registry = registry(here(&env), packages.path(), false);
    let agent = registry.get("opencode").expect("OpenCode");
    let (home, spawner) = (
        Variables::from_iter([("XDG_DATA_HOME", "/a")]),
        Lanes::new(),
    );
    let read = read_opencode_credentials(agent, &home, &spawner).await;
    let credentials = json!([{ "provider": "/a", "pays": "key" }]);
    assert_eq!(
        json!(read),
        json!({ "kind": "credentials", "credentials": credentials })
    );
    let read = read_opencode_go_usage(agent, &home, &spawner, || 0).await;
    let refused = "/a: api --standalone experimental.usage.limits";
    assert_eq!(json!(read), json!({ "kind": "failed", "message": refused }));
}
