//! A task's branch pushed to its pull request: what the person saw and nothing else, never forced but where they said so of
//! what they saw there, and once, over a stop between the push and the record.

use std::path::{Path, PathBuf};

use althar_connectors::model::Product;
use althar_connectors::testing::FakeServiceOptions;
use althar_kit::errors::{ErrorCode, PushRefusal, ShipRefusal};
use althar_rt_store::ActError;
use althar_rt_workflow::failed::Failed;

use crate::merged::id;
use crate::settling::in_repository;
use crate::stage::{DEVICE, Stage, TASK, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};
use std::sync::Arc;

const AT: &str = "2026-11-02T08:00:00.000Z";
const BRANCH: &str = "althar/round-up";
const KEPT: &str =
    "SELECT c.head_commit || ' ' || (l.snapshot ->> '$.headSha') FROM repository_changes c
    JOIN external_links l ON l.url = c.pull_request_url";
const ASKED: &str = "SELECT content ->> '$.state' FROM thread_items WHERE kind = 'push_request'";

/// A task whose branch has a commit its pull request has, and its remote a folder.
pub struct Pushed {
    pub stage: Stage,
    pub work: PathBuf,
    pub remote: PathBuf,
    /// What the pull request has.
    pub first: String,
    _root: tempfile::TempDir,
}

pub fn head(at: &Path, of: &str) -> String {
    git(at, &["rev-parse", of])
}

impl Pushed {
    pub async fn new() -> Self {
        Self::pushed_at(|remote| remote.to_owned()).await
    }

    /// One whose host says its remote's address so.
    pub async fn pushed_at(says: fn(&str) -> String) -> Self {
        let root = tempfile::tempdir().unwrap();
        let (remote, work) = (root.path().join("remote.git"), root.path().join("work"));
        std::fs::create_dir(&work).unwrap();
        git(
            root.path(),
            &["init", "-q", "--bare", "-b", "main", "remote.git"],
        );
        git(&work, &["init", "-q", "-b", "main"]);
        let to = remote.to_str().unwrap().to_owned();
        git(&work, &["remote", "add", "origin", &to]);
        commit(&work, "a.txt", "one");
        git(&work, &["push", "-q", "origin", "main"]);
        git(&work, &["switch", "-q", "-c", BRANCH]);
        commit(&work, "b.txt", "two");
        git(&work, &["push", "-q", "origin", BRANCH]);
        let first = head(&work, "HEAD");
        let at = remote.clone();
        let stage = Stage::on(FakeServiceOptions {
            push_url: Some(Arc::new(move |_| says(&to))),
            head_of: Some(Arc::new(move |_| {
                Some(head(&at, "refs/heads/althar/round-up"))
            })),
            ..FakeServiceOptions::of(Product::GitHub)
        })
        .await;
        let path = work.to_str().unwrap();
        in_repository(&stage, path);
        let url: String = stage.one("SELECT url FROM external_links");
        stage.run(&format!(
            "UPDATE external_links SET snapshot = json_set(snapshot, '$.target', 'main', '$.source', '{BRANCH}', '$.headSha', '{first}');
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at)
               VALUES ('{folder}', '{PROJECT}', '{TASK}', '{binding}', '{DEVICE}', 'write', '{path}', 'main', '{base}', '{BRANCH}', 'ready', '{AT}', '{AT}');
             INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, branch, head_commit, pull_request_url,
                 pull_request_state, created_at, updated_at)
               VALUES ('{change}', '{PROJECT}', '{set}', '{binding}', '{folder}', '{BRANCH}', '{first}', '{url}', 'open', '{AT}', '{AT}');",
            folder = id("ws", 1),
            binding = id("repo", 1),
            base = head(&work, "main"),
            change = id("rchg", 1),
            set = id("cset", 1),
        ));
        Self {
            stage,
            work,
            remote,
            first,
            _root: root,
        }
    }

    /// Commits, giving the branch's head.
    pub fn commits(&self, file: &str, words: &str) -> String {
        commit(&self.work, file, words);
        head(&self.work, "HEAD")
    }

    /// Writes its last commit again.
    fn amends(&self, file: &str, words: &str) {
        std::fs::write(self.work.join(file), words).unwrap();
        git(&self.work, &["commit", "-qa", "--amend", "-m", words]);
    }

    /// What the remote's branch is on.
    pub fn there(&self) -> String {
        head(&self.remote, "refs/heads/althar/round-up")
    }

    pub async fn push(&self, seen: &str) -> Result<(), Failed> {
        let changes = &self.stage.changes;
        changes
            .push(person(), TASK.to_owned(), seen.to_owned(), None)
            .await
            .map(|url| assert!(url.ends_with("/pull/1"), "{url}"))
    }

    pub async fn replace(&self, seen: &str, replaces: &str) -> Result<(), Failed> {
        let said = (seen.to_owned(), replaces.to_owned());
        let changes = &self.stage.changes;
        changes.replace(person(), TASK.to_owned(), said, None).await
    }

    /// The lead asked for a push of the branch as it is, one commit past its pull request.
    fn asks(&self, item: u32) {
        self.stage.run(&format!(
            "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
               SELECT '{}', '{PROJECT}', '{}', 90 + {item}, 'push_request', json_object('url', url, 'state', 'open', 'where', 'PR #1',
                 'head', '{}', 'count', 1), '{AT}' FROM external_links;",
            id("item", 900 + item),
            id("thr", 1),
            head(&self.work, "HEAD"),
        ));
    }

    pub fn is_kept(&self, head: &str) {
        assert_eq!(self.stage.one::<String>(KEPT), format!("{head} {head}"));
    }
}

/// The code something was refused by.
pub fn code(refused: Result<(), Failed>) -> ErrorCode {
    match refused.unwrap_err() {
        Failed::Act(ActError::Refused(code)) => *code,
        other => panic!("{other:?}"),
    }
}

fn why(refused: Result<(), Failed>) -> PushRefusal {
    match refused.unwrap_err() {
        Failed::Push(refused) => refused.why,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn what_the_person_saw_goes_up_and_is_kept_and_nothing_made_since() {
    let on = Pushed::new().await;
    let seen = on.commits("c.txt", "three");
    on.asks(1);
    let since = on.commits("d.txt", "four");
    std::fs::write(on.work.join("e.txt"), "not committed").unwrap();
    on.push(&seen).await.unwrap();
    assert_eq!(on.there(), seen);
    on.is_kept(&seen);
    assert_eq!(head(&on.work, "HEAD"), since);
    assert!(on.work.join("e.txt").exists());
    assert_eq!(on.stage.one::<String>(ASKED), "pushed");
    let told = on.stage.told();
    let said = "The person pushed your commit to PR #1, as you asked: the pull request has it now.";
    assert_eq!(told, [(said.to_owned(), true)]);

    // Asked for again, there is nothing to send and nothing more to say.
    on.push(&seen).await.unwrap();
    assert_eq!(on.there(), seen);
    assert_eq!(on.stage.told(), []);
}

#[tokio::test]
async fn a_push_cut_short_before_it_is_kept_is_kept_by_the_next_press_and_told_once() {
    let on = Pushed::new().await;
    let seen = on.commits("c.txt", "three");
    on.asks(1);
    on.stage
        .run("CREATE TRIGGER stopped BEFORE UPDATE OF head_commit ON repository_changes BEGIN SELECT raise(ABORT, 'stopped'); END");
    on.push(&seen).await.unwrap_err();
    assert_eq!(on.there(), seen);
    on.is_kept(&on.first);
    assert_eq!(on.stage.one::<String>(ASKED), "open");
    assert_eq!(on.stage.told().len(), 1);
    on.stage.run("DROP TRIGGER stopped");
    on.push(&seen).await.unwrap();
    on.is_kept(&seen);
    assert_eq!(on.stage.one::<String>(ASKED), "pushed");
    assert_eq!(on.stage.told(), []);
}

#[tokio::test]
async fn one_rewritten_away_since_or_that_names_no_commit_is_not_pushed() {
    let on = Pushed::new().await;
    let seen = on.commits("c.txt", "three");
    on.asks(1);
    git(&on.work, &["commit", "-q", "--amend", "-m", "three, again"]);
    let branch = |refused| matches!(code(refused), ErrorCode::ChangedSinceSeen { what: Some(_) });
    assert!(branch(on.push(&seen).await));
    for said in ["HEAD", BRANCH, "--all", "", &format!("{seen}~1")] {
        assert!(branch(on.push(said).await), "{said}");
    }
    assert_eq!(on.there(), on.first);
    on.is_kept(&on.first);
    // What the lead asked for shows what is on the branch now.
    let shown = "SELECT content ->> '$.head' FROM thread_items WHERE kind = 'push_request'";
    assert_eq!(on.stage.one::<String>(shown), head(&on.work, "HEAD"));
    assert_eq!(on.stage.one::<String>(ASKED), "open");
}

#[tokio::test]
async fn a_pull_request_with_commits_the_branch_does_not_have_is_never_pushed_over() {
    let on = Pushed::new().await;
    let other = on.remote.parent().unwrap().join("other");
    let from = on.remote.to_str().unwrap();
    git(
        on.remote.parent().unwrap(),
        &["clone", "-q", "-b", BRANCH, from, "other"],
    );
    commit(&other, "f.txt", "theirs");
    git(&other, &["push", "-q", "origin", BRANCH]);
    let theirs = head(&other, "HEAD");
    let seen = on.commits("c.txt", "three");
    assert_eq!(why(on.push(&seen).await), PushRefusal::Behind);
    assert_eq!(on.there(), theirs);
    // Nor replaced by who saw it before that.
    assert_eq!(why(on.replace(&seen, &on.first).await), PushRefusal::Moved);
    assert_eq!(on.there(), theirs);
    on.is_kept(&on.first);

    let note = on
        .stage
        .changes
        .merge_note(person(), TASK.to_owned(), None)
        .await;
    let note = note.unwrap();
    assert!(note.starts_with("PR #1 has commits your branch althar/round-up doesn't"));
    assert!(note.contains(&format!("git merge {theirs}")));
    assert_eq!(
        head(&on.work, "refs/althar/pull-request/althar/round-up"),
        theirs
    );
}

#[tokio::test]
async fn what_the_person_saw_there_is_replaced_once_and_the_record_says_so() {
    let on = Pushed::new().await;
    on.amends("b.txt", "two, again");
    let seen = head(&on.work, "HEAD");
    assert_eq!(why(on.push(&seen).await), PushRefusal::Behind);

    let note = on
        .stage
        .changes
        .merge_note(person(), TASK.to_owned(), None)
        .await;
    assert!(note.unwrap().contains("was rewritten after it was pushed"));

    for said in ["HEAD", "", &on.first[..12], "origin/main"] {
        let refused = code(on.replace(&seen, said).await);
        assert!(matches!(
            refused,
            ErrorCode::ChangedSinceSeen { what: None }
        ));
    }
    assert_eq!(on.there(), on.first);
    on.replace(&seen, &on.first).await.unwrap();
    assert_eq!(on.there(), seen);
    on.is_kept(&seen);
    let forced = "SELECT payload ->> '$.replaced' FROM record_events WHERE type = 'external_link.force_pushed'";
    assert_eq!(
        on.stage.column::<String>(forced),
        std::slice::from_ref(&on.first)
    );
    assert!(
        on.stage
            .lines()
            .contains(&"Force-pushed to PR #1.".to_owned())
    );
}

/// Someone else's branch, which its author lets maintainers push to or not.
#[tokio::test]
async fn a_contributor_s_branch_takes_a_plain_push_only_while_its_author_allows_it() {
    let on = Pushed::new().await;
    on.stage.run(
        "UPDATE external_links SET snapshot = json_set(snapshot, '$.maintainerEdit', json('true'))",
    );
    let seen = on.commits("c.txt", "three");
    let refused = why(on.push(&seen).await);
    assert_eq!(refused, PushRefusal::MaintainerEditsDisabled);
    let refused = why(on.replace(&seen, &on.first).await);
    assert_eq!(refused, PushRefusal::ContributorForcePush);
    on.stage.host.close(1);
    let refused = code(on.push(&seen).await);
    assert!(matches!(
        refused,
        ErrorCode::ChangedSinceSeen { what: None }
    ));
    assert_eq!(on.there(), on.first);
}

#[tokio::test]
async fn a_project_that_never_allows_a_force_push_has_none() {
    let on = Pushed::new().await;
    on.stage.look().await;
    on.amends("b.txt", "two, again");
    let seen = head(&on.work, "HEAD");
    // A first try makes the project's rules, for the person to change.
    assert_eq!(
        why(on.replace(&seen, &"b".repeat(40)).await),
        PushRefusal::Moved
    );
    on.stage
        .run("UPDATE policies SET rules = json_set(rules, '$.never', json_array('force-push'))");
    assert_eq!(why(on.replace(&seen, &on.first).await), PushRefusal::Never);
    assert_eq!(on.there(), on.first);
}

/// A turn the person's words began, on what the branch had then.
fn turn(on: &Pushed, heads: &str) {
    on.stage.run(&format!(
        "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at, delivered_at, heads)
           VALUES ('{}', '{PROJECT}', '{}', '{}', 1, 'delivered', '{AT}', '{AT}', '{heads}')",
        id("turn", 1),
        id("thr", 1),
        id("sess", 1),
    ));
}

#[tokio::test]
async fn what_a_turn_of_the_person_s_committed_waits_for_ship() {
    let held = |refused| {
        matches!(
            code(refused),
            ErrorCode::ShipRefused {
                why: ShipRefusal::Held
            }
        )
    };
    let on = Pushed::new().await;
    turn(&on, &format!(r#"{{"{}":"{}"}}"#, id("ws", 1), on.first));
    // What it hasn't moved goes nowhere, and holds nothing.
    on.push(&on.first).await.unwrap();
    let seen = on.commits("c.txt", "three");
    for _ in 0..2 {
        assert!(held(on.push(&seen).await));
        assert_eq!(on.there(), on.first);
    }
    assert_eq!(
        on.stage
            .column::<String>("SELECT type FROM record_events WHERE type LIKE 'folder.%'"),
        ["folder.held_for_ship"]
    );

    // What it began on that doesn't read isn't taken for nothing.
    let on = Pushed::new().await;
    turn(&on, r#"["unknown"]"#);
    let seen = on.commits("c.txt", "three");
    on.push(&seen).await.unwrap_err();
    assert_eq!(on.there(), on.first);

    // Its base brought in and nothing of its own is none of the task's work: it goes up as it is.
    let on = Pushed::new().await;
    turn(&on, &format!(r#"{{"{}":"{}"}}"#, id("ws", 1), on.first));
    git(&on.work, &["switch", "-q", "main"]);
    commit(&on.work, "m.txt", "main's");
    git(&on.work, &["switch", "-q", BRANCH]);
    git(&on.work, &["merge", "-q", "--no-edit", "main"]);
    let seen = head(&on.work, "HEAD");
    on.push(&seen).await.unwrap();
    assert_eq!(on.there(), seen);
}

#[tokio::test]
async fn a_branch_with_no_pull_request_goes_to_its_remote_up_to_what_was_seen() {
    let on = Pushed::new().await;
    on.stage.run("DELETE FROM repository_changes");
    let push = async |head: &str| {
        let heads = vec![("api".to_owned(), head.to_owned())];
        on.stage
            .changes
            .push_branch(person(), TASK.to_owned(), heads)
            .await
            .map(|went| assert_eq!(went, [("althar/round-up".to_owned(), "origin".to_owned())]))
    };
    let seen = on.commits("c.txt", "three");
    on.commits("d.txt", "four");
    let gone = "0".repeat(40);
    for said in ["HEAD", "--force", &gone] {
        assert!(
            matches!(code(push(said).await), ErrorCode::CantMerge { .. }),
            "{said}"
        );
        assert_eq!(on.there(), on.first);
    }
    push(&seen).await.unwrap();
    assert_eq!(on.there(), seen);
    assert_eq!(head(&on.work, "refs/remotes/origin/althar/round-up"), seen);
    assert_eq!(on.stage.lines(), ["Pushed althar/round-up."]);

    // Rewritten since, it is never forced.
    git(&on.work, &["reset", "-q", "--hard", &on.first]);
    let again = on.commits("g.txt", "another way");
    assert_eq!(why(push(&again).await), PushRefusal::Behind);
    assert_eq!(on.there(), seen);
}
