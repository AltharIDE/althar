//! What a lead's sandbox lets through from the start, and the guard its git runs, held to the TypeScript's
//! (packages/runtime/tests/policy/rules/reachVectors.test.ts, with `ALTHAR_WRITE_VECTORS=1`).

#[path = "support/disk.rs"]
mod disk;

use std::collections::BTreeMap;
use std::sync::Arc;

use althar_rules::push_guard::{GUARD, HOOK, HOOKS};
use althar_rules::reach::{
    always, commands_in, hosts_in, hosts_of_remote, install_in, run_command_in, writes_in,
};
use althar_rules::system::{Machine, Platform};
use althar_rules::tool_places::{TOOL_PLACES, caches_of};
use disk::MadeDisk;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
struct Case {
    name: String,
    input: Value,
    output: Value,
}

/// A repository, by its files.
#[derive(Debug, Deserialize)]
struct Repository {
    folder: String,
    root: String,
    files: BTreeMap<String, String>,
}

fn machine_of(files: BTreeMap<String, String>) -> Machine {
    Machine {
        platform: Platform::Linux,
        home: "/home/ada".to_owned(),
        cwd: "/repo/packages/runtime".to_owned(),
        drives: Vec::new(),
        temp: "/tmp".to_owned(),
        disk: Arc::new(MadeDisk::of_files(files)),
    }
}

/// How it runs, on a Mac and on Windows.
fn running(repository: &Repository) -> Value {
    let Repository {
        folder,
        root,
        files,
    } = repository;
    let machine = machine_of(files.clone());
    let on = |platform| {
        run_command_in(folder, root, platform, &machine)
            .map(|run| json!({ "command": run.command, "setup": run.setup }))
    };
    json!([on(Platform::MacOs), on(Platform::Windows)])
}

fn worked_out(repository: &Repository) -> Value {
    let Repository {
        folder,
        root,
        files,
    } = repository;
    let machine = machine_of(files.clone());
    let commands = |platform| commands_in(folder, root, platform, &machine);
    assert_eq!(commands(Platform::Windows), commands(Platform::Linux));
    json!({
        "commands": [commands(Platform::MacOs), commands(Platform::Linux)],
        "hosts": hosts_in(folder, root, &machine),
        "writes": writes_in(folder, root, Platform::Linux, &machine),
        "run": running(repository),
    })
}

fn hold(vectors: &str) {
    let cases: Vec<Case> = serde_json::from_str(vectors).expect("the vectors are JSON");
    let mut held: BTreeMap<String, usize> = BTreeMap::new();
    for Case {
        name,
        input,
        output,
    } in cases
    {
        let (kind, rest) = name.split_once(' ').unwrap_or((&name, ""));
        *held.entry(kind.to_owned()).or_default() += 1;
        let answer = match kind {
            // Held where the list is, `places/secrets.rs`.
            "secrets" => continue,
            "tool" => {
                let tool = TOOL_PLACES.iter().find(|tool| tool.name == rest);
                let tool = tool.unwrap_or_else(|| panic!("{rest} isn't listed"));
                let platforms: Vec<Platform> = serde_json::from_value(input).expect("systems");
                json!(
                    platforms
                        .iter()
                        .map(|&on| caches_of(tool, on))
                        .collect::<Vec<_>>()
                )
            }
            "always" => json!(always(serde_json::from_value(input).expect("a system"))),
            "hooks" => {
                let mut hooks = HOOKS;
                hooks.sort_unstable();
                assert_eq!(json!(hooks), input);
                json!([HOOK])
            }
            "guard" => json!(GUARD),
            "repository" => worked_out(&serde_json::from_value(input).expect("a repository")),
            "running" => running(&serde_json::from_value(input).expect("a repository")),
            "remote" => json!(hosts_of_remote(input.as_str().expect("a remote"))),
            kind => panic!("no vector is of {kind}"),
        };
        assert_eq!(answer, output, "{name}");
    }
    assert_eq!(held.get("tool"), Some(&TOOL_PLACES.len()));
    assert!(
        held.get("repository") >= Some(&100) && held.get("remote") >= Some(&50),
        "{held:?}"
    );
}

#[test]
fn lets_through_what_the_typescript_does() {
    hold(include_str!("vectors/reach.json"));
}

/// More repositories than are kept, from `ALTHAR_FUZZ`, a file `reachVectors.test.ts` wrote with more of them.
#[test]
#[ignore = "needs a file made for it"]
fn lets_through_what_the_typescript_does_of_more() {
    let file = std::env::var("ALTHAR_FUZZ").expect("ALTHAR_FUZZ names a file");
    hold(&std::fs::read_to_string(file).expect("the file reads"));
}

/// As packages/runtime/tests/workspace/launches/setups.test.ts has them.
#[test]
fn installs_a_repositorys_packages_with_the_manager_its_lockfile_names() {
    let installs = |files: &[(&str, &str)]| {
        let files = files
            .iter()
            .map(|(at, text)| (format!("/code/{at}"), (*text).to_owned()));
        let machine = machine_of(files.collect());
        install_in("/code", "/code", &machine)
    };
    let yarn = Some("yarn install --frozen-lockfile".to_owned());
    for named in [
        r#"{"private":true,"workspaces":["packages/*"]}"#,
        r#"{"private":true,"workspaces":{"packages":["apps/*"]}}"#,
    ] {
        assert_eq!(
            installs(&[("package.json", named), ("yarn.lock", "")]),
            yarn
        );
    }
    let pnpm = installs(&[
        ("package.json", r#"{"private":true}"#),
        ("pnpm-workspace.yaml", "packages:\n  - 'packages/*'\n"),
        ("pnpm-lock.yaml", ""),
    ]);
    assert_eq!(pnpm.as_deref(), Some("pnpm install --frozen-lockfile"));
    assert_eq!(installs(&[("package.json", r#"{"workspaces":[]}"#)]), None);
    assert_eq!(installs(&[("package.json", "{ not json")]), None);
    assert_eq!(installs(&[]), None);
    let optional = installs(&[(
        "package.json",
        r#"{"optionalDependencies":{"fsevents":"2"}}"#,
    )]);
    assert_eq!(optional.as_deref(), Some("npm install --no-package-lock"));
}

/// A folder a link leads to is no project of the repository's, as a `Dirent` says it is no folder; a Podfile may be a link.
#[cfg(unix)]
#[test]
fn a_linked_folder_is_not_a_native_project() {
    let at = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::create_dir(elsewhere.path().join("App.xcodeproj")).unwrap();
    std::fs::write(elsewhere.path().join("Podfile"), "").unwrap();
    let link = |to: std::path::PathBuf, name: &str| {
        std::os::unix::fs::symlink(to, at.path().join(name)).unwrap();
    };
    let folder = at.path().to_str().unwrap();
    let ios = || {
        let commands = commands_in(folder, folder, Platform::MacOs, &Machine::local());
        commands.iter().any(|command| command == "xcodebuild")
    };
    link(elsewhere.path().join("App.xcodeproj"), "App.xcodeproj");
    link(elsewhere.path().to_owned(), "ios");
    assert!(!ios());
    link(elsewhere.path().join("Podfile"), "Podfile");
    assert!(ios());
}
