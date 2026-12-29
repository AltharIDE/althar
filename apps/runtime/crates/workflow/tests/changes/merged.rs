//! What follows once a task's pull request merged: what is stacked on it is pointed where it went, once, and what waited for
//! it has it.

use std::path::Path;
use std::process::Command;

use althar_connectors::model::{ChangeState, Product};
use althar_connectors::testing::{FakePullRequest, FakeServiceOptions};

use crate::stage::{DEVICE, LINK, Stage, TASK};
use crate::support::home::PROJECT;

const AT: &str = "2026-11-02T08:00:00.000Z";
const TOWARD: &str = "SELECT toward FROM folders WHERE branch = 'althar/receipts'";
const EDITS: &str = "SELECT count(*) FROM mutation_receipts WHERE operation = 'edit_change'";

/// A stage whose task has two folders, the first the pull request's, the second as `second` says: its columns and values.
async fn stage(second: &str, path: &str) -> Stage {
    let stage = Stage::on(FakeServiceOptions::of(Product::GitHub)).await;
    let url: String = stage.one("SELECT url FROM external_links");
    stage.run(&format!(
        "UPDATE external_links SET snapshot = json_set(snapshot, '$.target', 'main');
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at, toward)
           VALUES ('{first}', '{PROJECT}', '{TASK}', '{binding}', '{DEVICE}', 'write', '/nowhere', 'main', 'althar/round-up', 'ready',
             '{AT}', NULL);
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at, {second});
         INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, branch, pull_request_url,
             pull_request_state, created_at, updated_at)
           VALUES ('{change}', '{PROJECT}', '{set}', '{binding}', '{first}', 'althar/round-up', '{url}', 'open', '{AT}', '{AT}');",
        second = second.replace(
            "VALUES (",
            &format!(
                "VALUES ('{}', '{PROJECT}', '{TASK}', '{}', '{DEVICE}', 'write', '{path}', 'main', 'althar/receipts', 'ready', '{AT}', ",
                id("ws", 2),
                id("repo", 1),
            ),
        ),
        first = id("ws", 1),
        binding = id("repo", 1),
        change = id("rchg", 1),
        set = id("cset", 1),
    ));
    stage
}

fn id(kind: &str, number: u32) -> String {
    format!("{kind}_{number:032}")
}

#[tokio::test]
async fn a_pull_request_stacked_on_one_merged_is_pointed_where_it_went_once() {
    let stage = stage("toward) VALUES ('althar/round-up'", "/nowhere").await;
    let above = stage.host.add_pull_request(FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Send receipts".to_owned(),
        author: "you".to_owned(),
        source: Some("althar/receipts".to_owned()),
        target: Some("althar/round-up".to_owned()),
        head_sha: Some("b".repeat(40)),
        ..FakePullRequest::default()
    });
    stage.run(&format!(
        "INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
             listening, cursor, created_at, updated_at, state)
           SELECT '{second}', project_id, task_id, connection_id, product, kind, '{external}', 'meridian/api#2', '#2', '{url}',
             json_set(snapshot, '$.number', 2, '$.url', '{url}', '$.target', 'althar/round-up', '$.headSha', '{head}'),
             1, cursor, created_at, updated_at, 'open' FROM external_links;
         INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, branch, pull_request_url,
             pull_request_state, created_at, updated_at)
           VALUES ('{change}', '{PROJECT}', '{set}', '{binding}', '{folder}', 'althar/receipts', '{url}', 'open', '{AT}', '{AT}');",
        second = id("xlink", 2),
        external = above.id,
        url = above.url,
        head = "b".repeat(40),
        change = id("rchg", 2),
        set = id("cset", 1),
        binding = id("repo", 2),
        folder = id("ws", 2),
    ));
    stage.look().await;
    stage.host.merge_by_hand(1);
    stage.look().await;
    let said = "PR #2 goes into main now, as PR #1 merged.";
    let pointed = |stage: &Stage| {
        let now = stage.host.change_of(2).unwrap();
        assert_eq!(
            (now.target.as_str(), now.state),
            ("main", ChangeState::Open)
        );
        assert_eq!(stage.one::<Option<String>>(TOWARD), None);
        assert_eq!(stage.one::<i64>(EDITS), 1);
        let target = "SELECT snapshot ->> '$.target' FROM external_links WHERE key = '#2'";
        assert_eq!(stage.one::<String>(target), "main");
    };
    pointed(&stage);
    assert!(stage.lines().iter().any(|line| line == said));
    assert_eq!(stage.one::<String>("SELECT state FROM tasks"), "open");

    // As it stood had Althar stopped once its host was asked, before it wrote so.
    stage.run(&format!(
        "UPDATE folders SET toward = 'althar/round-up' WHERE branch = 'althar/receipts';
         UPDATE external_links SET snapshot = json_set(snapshot, '$.target', 'althar/round-up') WHERE key = '#2';
         UPDATE external_links SET listening = 1, polled_at = NULL WHERE id = '{LINK}';"
    ));
    stage.look().await;
    pointed(&stage);
}

fn git(folder: &Path, args: &[&str]) -> String {
    let ended = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@althar.test"])
        .args([
            "-c",
            "protocol.file.allow=always",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    String::from_utf8(ended.stdout).unwrap().trim().to_owned()
}

/// A repository with a branch cut from its main, main gone on in `main`'s words on the origin, the branch in `its`.
fn cut(root: &Path, main: &str, its: &str) -> std::path::PathBuf {
    let (origin, work) = (root.join("origin"), root.join("clone"));
    let commit = |folder: &Path, file: &str, words: &str| {
        std::fs::write(folder.join(file), words).unwrap();
        git(folder, &["add", "-A"]);
        git(folder, &["commit", "-q", "-m", words]);
    };
    std::fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "-q", "-b", "main"]);
    commit(&origin, "a.txt", "one");
    git(root, &["clone", "-q", "origin", "clone"]);
    git(&work, &["switch", "-q", "-c", "althar/receipts"]);
    commit(&work, "b.txt", its);
    commit(&origin, "b.txt", main);
    work
}

const WAITS: &str = "waits_for) VALUES ('ws_00000000000000000000000000000001'";
const WAITING: &str = "SELECT waits_for FROM folders WHERE branch = 'althar/receipts'";

#[tokio::test]
async fn what_waited_for_one_merged_has_it_and_a_merge_its_lead_is_in_is_left_alone() {
    for (main, its, says) in [
        (
            "two",
            "two",
            "PR #1 merged: althar/receipts has main in now, and waits no more.",
        ),
        (
            "two",
            "three",
            "PR #1 merged: althar/receipts waits no more, but bringing main in conflicts; its lead brings it in.",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let work = cut(root.path(), main, its);
        let stage = stage(WAITS, work.to_str().unwrap()).await;
        stage.look().await;
        stage.host.merge_by_hand(1);
        stage.look().await;
        assert!(
            stage.lines().iter().any(|line| line == says),
            "{:?}",
            stage.lines()
        );
        assert_eq!(stage.one::<Option<String>>(WAITING), None);
        assert_eq!(git(&work, &["status", "--porcelain"]), "");
    }

    let root = tempfile::tempdir().unwrap();
    let work = cut(root.path(), "two", "three");
    git(&work, &["fetch", "-q", "origin", "main"]);
    git(&work, &["merge", "-q", "origin/main"]);
    std::fs::write(work.join("b.txt"), "both, by its lead").unwrap();
    git(&work, &["add", "-A"]);
    let theirs = git(&work, &["rev-parse", "MERGE_HEAD"]);
    let stage = stage(WAITS, work.to_str().unwrap()).await;
    stage.look().await;
    stage.host.merge_by_hand(1);
    stage.look().await;
    assert_eq!(git(&work, &["rev-parse", "MERGE_HEAD"]), theirs);
    let kept = std::fs::read_to_string(work.join("b.txt")).unwrap();
    assert_eq!(kept, "both, by its lead");
    assert!(
        stage
            .lines()
            .iter()
            .any(|line| line.contains("bringing main in didn’t work"))
    );
}
