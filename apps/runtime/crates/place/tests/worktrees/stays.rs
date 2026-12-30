//! A task's worktree that holds work of its own as its task works Local instead: it stays where it is, and its thread says
//! so.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::calls::Functions;
use crate::mending::{TASK, launched, placed};
use crate::stage::{Stage, git, write};

/// A task's worktree, unused, in a launch of its own, with more put in its record.
async fn unused(more: &[&str]) -> (Stage, Functions, PathBuf, PathBuf) {
    let stage = Stage::new();
    let mut rows = placed(&stage, "ready");
    let (repo, tree) = (
        stage.root.join("repo"),
        stage.root.join("trees/meridian/pay/repo"),
    );
    let start = git(&repo, &["rev-parse", "HEAD"]);
    rows.push(format!("UPDATE folders SET base_commit = '{start}'").into());
    rows.extend(more.iter().map(|row| Value::from(*row)));
    let on = launched(&stage, rows).await;
    (stage, on, repo, tree)
}

async fn started_local(on: &Functions) -> Result<Value, Value> {
    let args = [json!(TASK), json!("checkout"), json!([]), json!({})];
    on.call("place", &args).await
}

async fn said(on: &Functions) -> Vec<String> {
    let query = "SELECT json_array(content ->> 'title', content ->> 'description') AS row FROM thread_items ORDER BY sequence";
    let rows = on.call("rows", &[query.into()]).await.unwrap();
    let rows = rows.as_array().unwrap().iter();
    let text = |row: &Value| {
        format!(
            "{}: {}",
            row[0].as_str().unwrap(),
            row[1].as_str().unwrap_or_default()
        )
    };
    rows.map(text).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_drafts_worktree_with_files_in_it_stays_as_the_task_starts_local() {
    let (_stage, on, repo, tree) = unused(&[]).await;
    write(&tree.join("notes.md"), "the person’s\n");
    assert_eq!(started_local(&on).await, Ok(json!({ "kind": "ready" })));
    assert_eq!(
        fs::read_to_string(tree.join("notes.md")).unwrap(),
        "the person’s\n"
    );
    assert_eq!(git(&tree, &["branch", "--show-current"]), "althar/pay");
    // Its branch is that folder's still, so the task's in the checkout has the next name.
    assert_eq!(git(&repo, &["branch", "--show-current"]), "althar/pay-2");
    let said = said(&on).await;
    assert_eq!(
        said[0],
        format!(
            "The repo: its worktree stays: notes.md has uncommitted changes there. It is at {}, for you to look through and remove.",
            tree.display()
        )
    );
    assert_eq!(said.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_with_commits_on_no_branch_stays_too() {
    let (_stage, on, repo, tree) = unused(&["UPDATE folders SET branched_at = NULL"]).await;
    git(&tree, &["switch", "-q", "--detach"]);
    git(
        &tree,
        &["commit", "-q", "--allow-empty", "-m", "On no branch"],
    );
    let commit = git(&tree, &["rev-parse", "HEAD"]);
    assert_eq!(started_local(&on).await, Ok(json!({ "kind": "ready" })));
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), commit);
    assert!(git(&repo, &["worktree", "list"]).contains("trees/meridian/pay/repo"));
    assert!(said(&on).await[0].contains("It has commits on no branch."));
}

/// A worktree keeps its submodules' repositories for itself, so they would go with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_whose_submodule_holds_what_is_nowhere_else_stays_as_a_running_task_moves() {
    let cloning = ["-c", "protocol.file.allow=always", "submodule"];
    for (committed, why) in [
        (false, "library has uncommitted changes there."),
        (true, "A submodule in it has commits pushed nowhere."),
    ] {
        let (stage, on, repo, tree) = unused(&[]).await;
        let library = stage.root.join("library");
        git(&repo, &["clone", "-q", ".", library.to_str().unwrap()]);
        let add = ["add", "-q", library.to_str().unwrap(), "library"];
        git(&tree, &[&cloning[..], &add].concat());
        git(&tree, &["commit", "-q", "-m", "Use the library"]);
        let inside = tree.join("library");
        if committed {
            git(&inside, &["commit", "-q", "--allow-empty", "-m", "Here"]);
            git(&tree, &["commit", "-q", "-a", "-m", "Move it on"]);
        } else {
            write(&inside.join("README.md"), "changed\n");
        }
        let went = on
            .call("moveToLocal", &[json!(TASK), Value::Null, Value::Null])
            .await;
        assert_eq!(went, Ok(json!({ "kind": "moved" })));
        assert_eq!(git(&repo, &["branch", "--show-current"]), "althar/pay");
        assert!(inside.join(".git").exists());
        assert!(said(&on).await[1].contains(why));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_locked_one_stays() {
    let (_stage, on, repo, tree) = unused(&[]).await;
    git(&repo, &["worktree", "lock", tree.to_str().unwrap()]);
    assert_eq!(started_local(&on).await, Ok(json!({ "kind": "ready" })));
    assert!(tree.join(".git").exists());
    assert!(said(&on).await[0].contains("Git couldn’t remove it."));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_whose_folder_git_cannot_read_stays() {
    let (_stage, on, _, tree) = unused(&[]).await;
    fs::remove_file(tree.join(".git")).unwrap();
    write(&tree.join("notes.md"), "the person’s\n");
    assert_eq!(started_local(&on).await, Ok(json!({ "kind": "ready" })));
    assert!(tree.join("notes.md").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_a_repositorys_config_hides_keep_it_too() {
    let (_stage, on, repo, tree) = unused(&[]).await;
    git(&repo, &["config", "status.showUntrackedFiles", "no"]);
    write(&tree.join("notes.md"), "the person’s\n");
    assert_eq!(started_local(&on).await, Ok(json!({ "kind": "ready" })));
    assert!(tree.join("notes.md").exists());
}

/// Written by a filter as the person's checkout takes the branch, after what the worktree held was committed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_written_as_a_running_task_moves_stays_where_it_was_written() {
    let (_stage, on, repo, tree) = unused(&[]).await;
    write(&tree.join("pay.md"), "pay\n");
    git(&tree, &["add", "pay.md"]);
    git(&tree, &["commit", "-q", "-m", "Pay"]);
    write(&repo.join(".git/info/attributes"), "pay.md filter=late\n");
    let late = format!("echo late > '{}/late.md'; cat", tree.display());
    git(&repo, &["config", "filter.late.smudge", &late]);
    let went = on
        .call("moveToLocal", &[json!(TASK), Value::Null, Value::Null])
        .await;
    assert_eq!(went, Ok(json!({ "kind": "moved" })));
    assert_eq!(git(&repo, &["branch", "--show-current"]), "althar/pay");
    assert_eq!(fs::read_to_string(tree.join("late.md")).unwrap(), "late\n");
    let said = said(&on).await;
    assert!(said[1].contains("late.md has uncommitted changes there."));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_ignored_file_is_never_written_over_as_a_running_task_moves() {
    let (_stage, on, repo, tree) = unused(&[]).await;
    write(&tree.join("a.log"), "the task’s\n");
    git(&tree, &["add", "a.log"]);
    git(&tree, &["commit", "-q", "-m", "A log"]);
    write(&repo.join(".git/info/exclude"), "*.log\n");
    write(&repo.join("a.log"), "the person’s\n");
    let went = on
        .call("moveToLocal", &[json!(TASK), Value::Null, Value::Null])
        .await;
    assert_eq!(went.unwrap()["kind"], "waits");
    assert_eq!(
        fs::read_to_string(repo.join("a.log")).unwrap(),
        "the person’s\n"
    );
    assert_eq!(git(&repo, &["branch", "--show-current"]), "main");
    assert_eq!(git(&tree, &["branch", "--show-current"]), "althar/pay");
}

/// The launch that runs it.
const LAUNCH: &str = "INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at) SELECT 'rt_' || printf('%032d', 1), id, 1, 'test', created_at FROM devices";
const SET_UP: &str = r#"UPDATE folders SET setup = '{"command":"make","code":0}'"#;

fn torn_down_by(line: &str) -> String {
    let recorded = json!({ "copy": [], "commands": [], "teardown": [line], "at": "2026-12-01T09:00:00.000Z", "taskId": null });
    let recorded = recorded.to_string().replace('\'', "''");
    format!("UPDATE repository_bindings SET recorded_setup = '{recorded}'")
}

/// Where it works, where it is moving, and what the checkout goes back to.
async fn kept(on: &Functions) -> Value {
    let query = "SELECT json_array(kind, moving_to, returns_to) AS row FROM folders";
    on.call("rows", &[query.into()]).await.unwrap()[0].clone()
}

async fn moves(on: &Functions) -> Value {
    let args = [json!(TASK), Value::Null, Value::Null];
    on.call("moveToLocal", &args).await.unwrap()
}

/// A teardown has minutes: the person's checkout is theirs until it is over, and the next launch carries on from there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_althar_stops_during_leaves_the_persons_checkout_as_it_was_for_the_next_launch() {
    let waits = "touch ../begun; while [ ! -e ../go ]; do sleep 0.05; done";
    let (stage, on, repo, tree) = unused(&[LAUNCH, SET_UP, &torn_down_by(waits)]).await;
    let said = on.cut_short(TASK, &tree.with_file_name("begun")).await;
    assert_eq!(said, "The store is closed.");
    assert_eq!(git(&repo, &["branch", "--show-current"]), "main");
    assert_eq!(git(&tree, &["branch", "--show-current"]), "althar/pay");

    fs::write(tree.with_file_name("go"), "").unwrap();
    let store = [
        json!(stage.root.join("record.sqlite")),
        json!(stage.root.join("trees")),
        json!([]),
    ];
    on.call("launch", &store).await.unwrap();
    assert_eq!(kept(&on).await, json!([null, "checkout", "main"]));
    assert_eq!(moves(&on).await, json!({ "kind": "moved" }));
    assert_eq!(kept(&on).await, json!(["checkout", null, "main"]));
    assert_eq!(git(&repo, &["branch", "--show-current"]), "althar/pay");
    assert!(!tree.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_cut_short_as_the_checkout_switched_still_gives_the_persons_branch_back() {
    let cut = "UPDATE folders SET moving_to = 'checkout', returns_to = 'mine'";
    let (_stage, on, repo, tree) = unused(&[cut]).await;
    git(&repo, &["branch", "mine"]);
    git(&tree, &["switch", "-q", "--detach"]);
    git(&repo, &["switch", "-q", "althar/pay"]);
    assert_eq!(moves(&on).await, json!({ "kind": "moved" }));
    assert_eq!(kept(&on).await, json!(["checkout", null, "mine"]));
    assert!(!tree.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_cut_short_before_the_checkout_switched_puts_the_worktree_back_on_its_branch() {
    let cut = "UPDATE folders SET moving_to = 'checkout', returns_to = 'main'";
    let (_stage, on, repo, tree) = unused(&[cut]).await;
    git(&tree, &["switch", "-q", "--detach"]);
    write(&repo.join("README.md"), "the person’s\n");
    git(&repo, &["add", "README.md"]);
    assert_eq!(moves(&on).await["kind"], "waits");
    assert_eq!(git(&tree, &["branch", "--show-current"]), "althar/pay");
    assert_eq!(git(&repo, &["branch", "--show-current"]), "main");
    // Called off, nothing is kept of what the checkout would have gone back to.
    on.call("dropMove", &[json!(TASK)]).await.unwrap();
    assert_eq!(kept(&on).await, json!([null, null, null]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_move_waits_where_the_checkout_changed_as_its_worktree_was_torn_down() {
    let changes = "cd \"$(git worktree list | head -1 | cut -d' ' -f1)\" && echo changed > README.md && git add README.md";
    let (_stage, on, repo, tree) = unused(&[LAUNCH, SET_UP, &torn_down_by(changes)]).await;
    assert_eq!(moves(&on).await["kind"], "waits");
    assert_eq!(git(&repo, &["branch", "--show-current"]), "main");
    assert_eq!(git(&tree, &["branch", "--show-current"]), "althar/pay");
    assert_eq!(
        fs::read_to_string(repo.join("README.md")).unwrap(),
        "changed\n"
    );
    let query = "SELECT json_array(json_extract(setup, '$.unfinished')) FROM folders";
    let unfinished = on.call("rows", &[query.into()]).await.unwrap();
    assert_eq!(unfinished, json!([[1]]));
}

/// What its setup started outside it is undone first, in it; then it goes as it would have, or stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_is_torn_down_before_it_goes_or_stays() {
    let recorded = r#"UPDATE repository_bindings SET recorded_setup =
        '{"copy":[],"commands":[],"teardown":["test -e .git && echo \"$COMPOSE_PROJECT_NAME\" >> ../went.txt"],"at":"2026-12-01T09:00:00.000Z","taskId":null}'"#;
    for (function, args, kind) in [
        ("place", json!([TASK, "checkout", [], {}]), "ready"),
        ("moveToLocal", json!([TASK, null, null]), "moved"),
    ] {
        for late in [false, true] {
            // What it writes there itself is looked at as anything is.
            let more = if late { "; echo > late.md" } else { "" };
            let recorded = recorded.replace("went.txt", &format!("went.txt{more}"));
            let (_stage, on, repo, tree) = unused(&[LAUNCH, SET_UP, &recorded]).await;
            let went = on.call(function, args.as_array().unwrap()).await;
            assert_eq!(went, Ok(json!({ "kind": kind })));
            assert_eq!(
                git(&repo, &["branch", "--show-current"]).split('-').next(),
                Some("althar/pay")
            );
            let went = fs::read_to_string(tree.with_file_name("went.txt")).unwrap();
            assert_eq!(went, "meridian-pay\n");
            assert_eq!(tree.exists(), late);
        }
    }
}
