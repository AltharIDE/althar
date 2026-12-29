//! What a person's folders become on the disk as they are made projects' repositories, however it ends, and what goes with
//! a project removed. What a project's calls answer and write is held to the TypeScript's by the harness's scenarios
//! (packages/runtime-conformance/scenarios/folders.ts and openings.ts).
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;
use std::process::Command;

use althar_kit::errors::{ErrorCode, FolderRefusal, RepositoryRefusedWhy};
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::projects::By;
use althar_rt_place::projects::folder_setup::{prepare, prepare_folder};
use althar_rt_place::projects::found::HomeFolders;
use althar_rt_place::projects::grants::Grants;
use althar_rt_place::projects::names::{free_slug, ink_for, role_for, slugify};
use althar_rt_place::projects::new_repository::{make_repository, place_repository};
use althar_rt_store::ActError;
use althar_wire::generated::PreparedFolderDid;
use tempfile::TempDir;

use common::support::home::{Home, PROJECT, list, text};
use common::support::vectors;
use common::{git, instance, same};

/// Git as the person runs it, its words trimmed.
fn asked(cwd: &Path, args: &[&str]) -> String {
    let said = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    String::from_utf8_lossy(&said.stdout).trim().to_owned()
}

fn write(at: &Path, words: &str) {
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(at, words).unwrap();
}

/// A folder of the test's own, by its real path.
fn folder() -> (TempDir, std::path::PathBuf) {
    let held = tempfile::tempdir().unwrap();
    let at = fs::canonicalize(held.path()).unwrap();
    (held, at)
}

fn named(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Why a folder was refused.
#[track_caller]
fn why(refused: ActError) -> FolderRefusal {
    match refused {
        ActError::Refused(code) => match *code {
            ErrorCode::FolderRefused { why, .. } => why,
            other => panic!("{other:?}"),
        },
        other => panic!("{other}"),
    }
}

/// Everything in a folder but git's own, by name, hidden ones too.
fn inside(at: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(at)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_project_and_its_repositories_are_called_and_drawn_as_the_typescript_has_them() {
    for case in vectors("projectNames.json") {
        let named = text(&case.input);
        let taken: Vec<String> = list(case.output.get("taken"))
            .iter()
            .map(|one| text(one).to_owned())
            .collect();
        let slug = slugify(named, "project");
        let mine = fields! {
            "slug" => slug.as_str(),
            "folder" => slugify(named, ""),
            "taken" => taken.clone(),
            "free" => free_slug(&slug, &taken),
            "role" => role_for(named).as_str(),
            "ink" => ink_for(named, &[]).as_str(),
            "inked" => ink_for(named, &[ink_for(named, &[]).as_str().to_owned()]).as_str(),
        };
        same(&case.name, &mine, &case.output);
    }
}

#[tokio::test]
async fn a_folder_git_could_not_start_in_is_as_it_was() {
    let (_held, at) = folder();
    write(&at.join("one.ts"), "one\n");
    write(&at.join(".gitignore"), "dist/\n");
    write(&at.join("two.ts"), "two\n");
    write(&at.join("three.ts"), "three\n");
    let before = inside(&at);
    let refused = prepare(&git(), named(&at), "/nowhere", 1).await;
    assert_eq!(why(refused.unwrap_err()), FolderRefusal::TooMany);
    assert_eq!(inside(&at), before);
    assert_eq!(
        fs::read_to_string(at.join(".gitignore")).unwrap(),
        "dist/\n"
    );
    // Without one of the person's, the one written for it goes too.
    fs::remove_file(at.join(".gitignore")).unwrap();
    let refused = prepare(&git(), named(&at), "/nowhere", 1).await;
    assert_eq!(why(refused.unwrap_err()), FolderRefusal::TooMany);
    assert_eq!(inside(&at), ["one.ts", "three.ts", "two.ts"]);
}

#[tokio::test]
async fn what_the_person_staged_stays_staged_where_a_first_commit_fails() {
    let (_held, at) = folder();
    asked(&at, &["init", "-q", "-b", "main"]);
    write(&at.join("staged.ts"), "staged\n");
    asked(&at, &["add", "staged.ts"]);
    write(&at.join("staged.ts"), "changed since\n");
    write(&at.join("other.ts"), "other\n");
    let staged = asked(&at, &["ls-files", "--stage"]);
    assert!(staged.contains("staged.ts"));
    let refused = prepare(&git(), named(&at), "/nowhere", 1).await;
    assert_eq!(why(refused.unwrap_err()), FolderRefusal::TooMany);
    assert_eq!(asked(&at, &["ls-files", "--stage"]), staged);
    assert_eq!(
        asked(&at, &["status", "--porcelain"]),
        "AM staged.ts\n?? other.ts"
    );
    assert!(!at.join(".git/index.lock").exists());
}

#[tokio::test]
async fn a_folder_of_the_disk_the_home_or_a_damaged_repository_is_never_started_in() {
    let (_held, at) = folder();
    write(&at.join("one.ts"), "one\n");
    let refused = prepare_folder(&git(), named(&at), named(&at)).await;
    assert_eq!(why(refused.unwrap_err()), FolderRefusal::TooWide);
    write(&at.join(".git/kept"), "someone's\n");
    let refused = prepare_folder(&git(), named(&at), "/nowhere").await;
    assert_eq!(why(refused.unwrap_err()), FolderRefusal::BrokenRepository);
    assert_eq!(inside(&at.join(".git")), ["kept"]);
    let refused = prepare_folder(&git(), "/", "/nowhere").await;
    assert_eq!(why(refused.unwrap_err()), FolderRefusal::TooWide);
}

#[tokio::test]
async fn what_holds_secrets_is_never_in_a_first_commit() {
    let (_held, at) = folder();
    for path in [
        "main.ts",
        ".env",
        "app/.env.local",
        "certs/site.pem",
        "my file.key",
    ] {
        write(&at.join(path), "held\n");
    }
    let prepared = prepare_folder(&git(), named(&at), "/nowhere")
        .await
        .unwrap();
    assert_eq!(prepared.did, PreparedFolderDid::Started);
    let committed = asked(&at, &["ls-tree", "-r", "--name-only", "HEAD"]);
    assert_eq!(committed, ".gitignore\nmain.ts");
    assert!(at.join("app/.env.local").exists());
    let again = prepare_folder(&git(), named(&at), "/nowhere")
        .await
        .unwrap();
    assert_eq!(again.did, PreparedFolderDid::Nothing);
}

/// Where git can't start in a folder, what git said of it is said, as where any git command fails.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_folder_that_takes_no_git_says_what_git_said() {
    let refused = prepare_folder(&git(), "/proc/self", "/nowhere").await;
    let refused = refused.unwrap_err().to_string();
    assert!(refused.starts_with("git init: "), "{refused}");
}

fn taken(refused: ActError) -> bool {
    let ActError::Refused(code) = refused else {
        return false;
    };
    matches!(
        *code,
        ErrorCode::RepositoryRefused {
            why: RepositoryRefusedWhy::Taken,
            ..
        }
    )
}

#[tokio::test]
async fn a_repository_is_made_only_where_nothing_is() {
    let (_held, at) = folder();
    let parent = named(&at).to_owned();
    write(&at.join("work/mine.md"), "mine\n");
    fs::create_dir(at.join("empty")).unwrap();
    symlink(at.join("empty"), at.join("link")).unwrap();
    for name in ["Work", "Link"] {
        assert!(
            taken(place_repository(&parent, name).await.unwrap_err()),
            "{name}"
        );
        assert!(
            taken(make_repository(&git(), &parent, name).await.unwrap_err()),
            "{name}"
        );
    }
    assert_eq!(inside(&at), ["empty", "link", "work"]);
    let made = make_repository(&git(), &parent, "Empty").await.unwrap();
    assert_eq!(made.path, named(&at.join("empty")));
    assert_eq!(
        asked(&at.join("empty"), &["rev-list", "--count", "HEAD"]),
        "1"
    );
    // Its place is made where it isn't there yet.
    let deeper = at.join("code/new");
    let made = make_repository(&git(), named(&deeper), "Ops")
        .await
        .unwrap();
    assert_eq!(made.name, "ops");
    assert!(deeper.join("ops/.git").is_dir());
    assert_eq!(inside(&deeper), ["ops"]);
}

#[tokio::test]
async fn two_made_at_once_of_one_name_leave_one_whole_and_nothing_beside_it() {
    let (_held, at) = folder();
    let parent = named(&at);
    let (one, other) = (git(), git());
    let both = tokio::join!(
        make_repository(&one, parent, "Ops"),
        make_repository(&other, parent, "Ops")
    );
    let made = [both.0.is_ok(), both.1.is_ok()];
    assert_eq!(made.iter().filter(|made| **made).count(), 1, "{made:?}");
    assert_eq!(inside(&at), ["ops"]);
    assert_eq!(
        asked(&at.join("ops"), &["rev-list", "--count", "HEAD"]),
        "1"
    );
}

#[tokio::test]
async fn a_place_that_can_not_be_written_is_left_as_it_was() {
    let (_held, at) = folder();
    let place = at.join("place");
    fs::create_dir(&place).unwrap();
    fs::set_permissions(&place, fs::Permissions::from_mode(0o555)).unwrap();
    // A run as root writes there all the same.
    let stopped = fs::File::create(place.join("probe")).is_err();
    let made = make_repository(&git(), named(&place), "Ops").await;
    fs::set_permissions(&place, fs::Permissions::from_mode(0o755)).unwrap();
    if stopped {
        assert!(made.is_err());
        assert!(inside(&place).is_empty());
    }
}

/// A repository as looking for one tells it: a `.git` of its own, on a branch.
fn repository(at: &Path, branch: &str) {
    write(
        &at.join(".git/HEAD"),
        &format!("ref: refs/heads/{branch}\n"),
    );
}

#[tokio::test]
async fn repositories_are_found_a_folder_or_two_down_each_once() {
    let (_held, home) = folder();
    repository(&home.join("code/one"), "main");
    // One inside a repository, a worktree, what a build fills, what is hidden and one too far down are passed over.
    repository(&home.join("code/one/inner"), "main");
    write(
        &home.join("code/worktree/.git"),
        "gitdir: ../one/.git/worktrees/worktree\n",
    );
    repository(&home.join("code/node_modules/dep"), "main");
    repository(&home.join("code/.hidden/two"), "main");
    repository(&home.join("code/a/b/c"), "main");
    repository(&home.join("code/a/b2"), "topic/x");
    // A place that is a link to another is looked in once.
    symlink(home.join("code"), home.join("work")).unwrap();
    let folders = HomeFolders::new(Grants::default(), home.clone());
    let found = folders.found().await.unwrap();
    let mut names: Vec<(&str, &str, Option<&str>)> = found
        .repositories
        .iter()
        .map(|one| (one.name.as_str(), one.shown.as_str(), one.branch.as_deref()))
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            ("b2", "~/code/a/b2", Some("topic/x")),
            ("one", "~/code/one", Some("main")),
        ]
    );
    // Found again, each is by the grant it had.
    let again = folders.found().await.unwrap();
    assert_eq!(again, found);
}

#[tokio::test]
async fn a_grant_of_what_was_found_never_goes_through_a_link_put_in_its_place() {
    let (_held, home) = folder();
    repository(&home.join("code/one"), "main");
    repository(&home.join("private"), "main");
    let grants = Grants::default();
    let found = HomeFolders::new(grants.clone(), home.clone())
        .found()
        .await
        .unwrap();
    let (one, place) = (&found.repositories[0].grant, &found.place.grant);
    assert_eq!(
        grants.path(one).await.unwrap(),
        named(&home.join("code/one"))
    );
    assert_eq!(
        grants.place(place).await.unwrap(),
        named(&home.join("code"))
    );
    assert!(grants.path(place).await.is_err());
    assert!(grants.place(one).await.is_err());
    fs::rename(home.join("code"), home.join("moved")).unwrap();
    symlink(home.join("private"), home.join("code")).unwrap();
    assert!(grants.path(one).await.is_err());
    assert!(grants.place(place).await.is_err());
}

/// A project with a run on its way, a plan that waits to start and a call open.
const UNDER_WAY: &str = r#"
INSERT INTO devices (id, name, created_at) VALUES ('dev_00000000000000000000000000000001', 'Mac', '2026-11-02T08:00:00.000Z');
INSERT INTO actors (id, kind, display_name, created_at) VALUES ('act_00000000000000000000000000000001', 'person', 'You', '2026-11-02T08:00:00.000Z');
INSERT INTO projects (id, name, slug, created_by_actor_id, created_at)
  VALUES ('proj_00000000000000000000000000000001', 'One', 'one', 'act_00000000000000000000000000000001', '2026-11-02T08:00:00.000Z');
INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at)
  VALUES ('thr_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'coordinator', 'act_00000000000000000000000000000001', '2026-11-02T08:00:00.000Z');
INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, state, started_at)
  VALUES ('sess_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'thr_00000000000000000000000000000001', 'codex', 'ready', '2026-11-02T08:00:00.000Z');
INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, proposed_by_actor_id, state, proposed_at, starts_at)
  VALUES ('plan_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'task_00000000000000000000000000000001', 'wver_00000000000000000000000000000001', 'act_00000000000000000000000000000001', 'proposed', '2026-11-02T08:00:00.000Z', '2026-11-02T09:01:00.000Z');
INSERT INTO attention_requests (id, project_id, kind, state, created_at)
  VALUES ('attn_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'question', 'open', '2026-11-02T08:00:00.000Z');
INSERT INTO runs (id, project_id, task_id, workflow_version_id, policy_id, state, created_at)
  VALUES ('run_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'task_00000000000000000000000000000001', 'wver_00000000000000000000000000000001', 'pol_00000000000000000000000000000001', 'running', '2026-11-02T08:00:00.000Z'),
         ('run_00000000000000000000000000000002', 'proj_00000000000000000000000000000001', 'task_00000000000000000000000000000001', 'wver_00000000000000000000000000000001', 'pol_00000000000000000000000000000001', 'completed', '2026-11-02T08:00:00.000Z');
INSERT INTO run_attempts (id, project_id, run_id, attempt_number, device_id, controller_instance_id, state, started_at)
  VALUES ('ratt_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'run_00000000000000000000000000000001', 1, 'dev_00000000000000000000000000000001', 'rti_00000000000000000000000000000001', 'active', '2026-11-02T08:00:00.000Z');
INSERT INTO workflow_executions (id, project_id, run_id, workflow_version_id, state, created_at)
  VALUES ('wexe_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'run_00000000000000000000000000000001', 'wver_00000000000000000000000000000001', 'running', '2026-11-02T08:00:00.000Z');
INSERT INTO nodes (id, project_id, execution_id, node_key, type, added_in_revision, state, created_at)
  VALUES ('node_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'wexe_00000000000000000000000000000001', 'lead', 'agent', 1, 'active', '2026-11-02T08:00:00.000Z');
INSERT INTO node_attempts (id, project_id, node_id, attempt_number, run_attempt_id, controller_generation, state, hold_reason, admitted_at)
  VALUES ('natt_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'node_00000000000000000000000000000001', 1, 'ratt_00000000000000000000000000000001', 1, 'succeeded', NULL, '2026-11-02T08:00:00.000Z'),
         ('natt_00000000000000000000000000000002', 'proj_00000000000000000000000000000001', 'node_00000000000000000000000000000001', 2, 'ratt_00000000000000000000000000000001', 1, 'held', 'usage_limit', '2026-11-02T08:00:00.000Z');
"#;

#[tokio::test]
async fn what_a_removed_project_had_under_way_ends() {
    let home = Home::of(&fields! { "seed" => vec![UNDER_WAY] });
    let removed = home.ledger.write::<Vec<String>, ActError>(None, |writing| {
        let instance = instance();
        let by = By {
            instance: &instance,
            command_id: None,
        };
        by.remove(writing, PROJECT)
    });
    // Whose agents the caller stops.
    assert_eq!(
        removed.await.unwrap(),
        ["thr_00000000000000000000000000000001"]
    );
    let states = home.read(
        "SELECT 'plan', state, starts_at IS NULL FROM task_plans UNION ALL SELECT 'call', state, 1 FROM attention_requests
        UNION ALL SELECT 'run', state, ended_at IS NOT NULL FROM runs UNION ALL SELECT 'run attempt', state, ended_at IS NOT NULL FROM run_attempts
        UNION ALL SELECT 'execution', state, ended_at IS NOT NULL FROM workflow_executions
        UNION ALL SELECT 'attempt', state, ended_at IS NOT NULL FROM node_attempts
        UNION ALL SELECT 'project', iif(archived_at IS NULL, 'there', 'removed'), 1 FROM projects",
    );
    let expected = r#"[["plan","declined",1],["call","withdrawn",1],["run","cancelled",1],["run","completed",0],["run attempt","cancelled",1],["execution","cancelled",1],["attempt","succeeded",0],["attempt","cancelled",1],["project","removed",1]]"#;
    assert_eq!(states, Json::parse(expected).unwrap());
    let facts = home.read("SELECT type FROM record_events ORDER BY rowid");
    let expected = r#"[["task_plan.declined"],["attention_request.withdrawn"],["run.cancelled"],["project.removed"]]"#;
    assert_eq!(facts, Json::parse(expected).unwrap());
}
