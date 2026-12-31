//! A task attached to a pull request it didn't open: what the person hears before anything moves, its own commits on top of
//! that one's head, and its work going there after.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_connectors::errors::Reason;
use althar_connectors::testing::{FakeFailure, FakeListing, FakePullRequest};
use althar_kit::errors::{AttachRefusedWhy as Why, ErrorCode, PushRefusal};
use althar_rt_store::ActError;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_workflow::changes::{Attached, Ended, Ending};
use althar_rt_workflow::failed::Failed;

use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::pushing::head;
use crate::stage::{TASK, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

/// Someone else's branch, and pull request #2 is from it.
pub const THEIRS: &str = "colleague/retry";
pub const LISTENED: &str = "SELECT key || ' ' || listening FROM external_links ORDER BY key";
const BASE: &str = "SELECT base_commit FROM folders ORDER BY id LIMIT 1";

pub async fn attaches(on: &Ready, asked: &str, start: bool) -> Result<Attached, Failed> {
    let changes = &on.stage.changes;
    let asked = asked.to_owned();
    let attached = changes
        .attach(person(), TASK.to_owned(), asked, start)
        .await;
    on.stage.home.background.settled().await;
    attached
}

pub async fn refused(on: &Ready, asked: &str, start: bool) -> ErrorCode {
    match attaches(on, asked, start).await.unwrap_err() {
        Failed::Act(ActError::Refused(code)) => *code,
        other => panic!("another refusal: {other:?}"),
    }
}

pub async fn why(on: &Ready, asked: &str, start: bool) -> Why {
    match refused(on, asked, start).await {
        ErrorCode::AttachRefused { why, .. } => why,
        other => panic!("another refusal: {other:?}"),
    }
}

/// Someone commits to their branch of the host's repository, giving its head.
pub fn they_commit(on: &Ready, file: &str, words: &str) -> String {
    let theirs = on.root.path().join("theirs");
    if !theirs.exists() {
        git(on.root.path(), &["clone", "-q", "remote.git", "theirs"]);
        git(&theirs, &["switch", "-q", "-c", THEIRS]);
    }
    commit(&theirs, file, words);
    git(&theirs, &["push", "-q", "origin", THEIRS]);
    head(&theirs, "HEAD")
}

/// A task with a commit of its own on its branch, and #2 open, which it follows nothing of yet.
pub async fn beside() -> Ready {
    let on = Ready::hosted(|options| {
        let kept = options.push_url.clone().unwrap();
        options.head_of = Some(Arc::new(move |number| {
            let remote = kept(&["meridian".to_owned(), "api".to_owned()]);
            let branch = match number {
                1 => return Some("a".repeat(40)),
                2 | 3 => THEIRS,
                _ => BRANCH,
            };
            Some(head(&PathBuf::from(remote), branch))
        }));
    });
    let on = on.await;
    they_commit(&on, "retry.txt", "retry");
    on.stage.host.add_pull_request(theirs_from(THEIRS));
    *on.stage.lead.running.lock().unwrap() = false;
    on
}

pub fn theirs_from(source: &str) -> FakePullRequest {
    FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Retry twice".to_owned(),
        author: "colleague".to_owned(),
        source: Some(source.to_owned()),
        ..FakePullRequest::default()
    }
}

fn url_of(on: &Ready, number: usize) -> String {
    on.stage.host.changes()[number - 1].url.clone()
}

pub fn on_branch(work: &Path) -> String {
    git(work, &["symbolic-ref", "--short", "HEAD"])
}

#[tokio::test]
async fn it_asks_before_the_branch_starts_from_there_and_its_own_commits_go_on_top() {
    let on = beside().await;
    let before = head(&on.work, "HEAD");
    let asks = attaches(&on, "#2", false).await.unwrap();
    let expected = Attached {
        name: "PR #2".to_owned(),
        source: THEIRS.to_owned(),
        started: false,
        own: 1,
        asks: true,
    };
    assert_eq!(asks, expected);
    assert_eq!(head(&on.work, "HEAD"), before);
    assert!(on.stage.column::<String>(LISTENED).is_empty());

    let attached = attaches(&on, " 2 ", true).await.unwrap();
    let started = Attached {
        started: true,
        asks: false,
        ..expected
    };
    assert_eq!(attached, started);
    assert_eq!(on_branch(&on.work), BRANCH);
    assert_eq!(head(&on.work, "HEAD^"), on.there(THEIRS));
    assert_eq!(
        std::fs::read_to_string(on.work.join("b.txt")).unwrap(),
        "two"
    );
    let kept = format!("refs/althar/before-attach/{BRANCH}");
    assert_eq!(head(&on.work, &kept), before);
    assert_eq!(on.stage.one::<String>(BASE), head(&on.work, "main"));
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1"]);
    let recorded = "SELECT head_commit || ' ' || pull_request_state FROM repository_changes";
    let theirs = format!("{} ready", on.there(THEIRS));
    assert_eq!(on.stage.one::<String>(recorded), theirs);
    assert!(
        on.stage
            .lines()
            .contains(&"Following PR #2: Retry twice".to_owned())
    );
    let told = on.stage.told();
    let [(told, true)] = &told[..] else {
        panic!("{told:?}");
    };
    assert!(
        told.contains("starts from its head now, with your own commits on top. read_pull_request"),
        "{told}"
    );

    // Its commits go onto that one's branch from here on.
    let ours = head(&on.work, "HEAD");
    let changes = &on.stage.changes;
    let pushed = changes.push(person(), TASK.to_owned(), ours.clone(), None);
    pushed.await.unwrap();
    assert_eq!(on.there(THEIRS), ours);
}

#[tokio::test]
async fn one_whose_branch_is_on_its_head_follows_it_at_once() {
    let on = beside().await;
    git(
        &on.work,
        &["fetch", "-q", on.remote.to_str().unwrap(), THEIRS],
    );
    git(&on.work, &["reset", "-q", "--hard", "FETCH_HEAD"]);
    let ours = on.commits("c.txt", "three");
    let attached = attaches(&on, &url_of(&on, 2), false).await.unwrap();
    assert_eq!(
        (attached.started, attached.asks, attached.own),
        (false, false, 1)
    );
    assert_eq!(head(&on.work, "HEAD"), ours);
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1"]);
    assert_eq!(on.stage.one::<String>(BASE), head(&on.work, "main"));
}

#[tokio::test]
async fn it_follows_this_one_in_place_of_the_one_it_opened() {
    let on = beside().await;
    on.open().await.unwrap();
    assert_eq!(on.stage.column::<String>(LISTENED), ["#3 1"]);
    attaches(&on, "2", true).await.unwrap();
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1", "#3 0"]);
    // Again by its link, it is the same link.
    attaches(&on, &url_of(&on, 2), false).await.unwrap();
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1", "#3 0"]);
}

#[tokio::test]
async fn it_says_what_it_can_t_find_and_changes_nothing() {
    let on = beside().await;
    let elsewhere = "https://github.com/meridian/other/pull/2";
    on.stage.host.add_repository(&["meridian", "other"]);
    for (asked, expected) in [
        (
            "https://example.com/meridian/api/pull/2",
            Why::LinkUnconnected,
        ),
        (
            "https://github.com/meridian/api/issues/2",
            Why::NotAPullRequest,
        ),
        (elsewhere, Why::OtherRepository),
        ("the retry one", Why::NoNumber),
        ("#", Why::NoNumber),
        ("99", Why::NotThere),
    ] {
        assert_eq!(why(&on, asked, true).await, expected, "{asked}");
    }
    on.stage.host.close(2);
    match refused(&on, "2", true).await {
        ErrorCode::AttachRefused {
            why, name, state, ..
        } => {
            assert_eq!(why, Why::Closed);
            assert_eq!(
                (name.unwrap(), state.unwrap()),
                ("PR #2".to_owned(), "closed".to_owned())
            );
        }
        other => panic!("{other:?}"),
    }
    on.stage.run("UPDATE tasks SET state = 'done'");
    assert_eq!(why(&on, "2", true).await, Why::TaskClosed);
    assert!(on.stage.column::<String>(LISTENED).is_empty());
}

#[tokio::test]
async fn it_leaves_a_folder_at_work_uncommitted_or_in_conflict_as_it_was() {
    let on = beside().await;
    let before = on.commits("retry.txt", "ours");
    *on.stage.lead.running.lock().unwrap() = true;
    assert_eq!(why(&on, "2", true).await, Why::LeadWorking);
    *on.stage.lead.running.lock().unwrap() = false;
    match refused(&on, "2", true).await {
        ErrorCode::AttachRefused { why, files, .. } => {
            assert_eq!(why, Why::Conflicts);
            assert_eq!(files.unwrap(), ["retry.txt"]);
        }
        other => panic!("{other:?}"),
    }
    std::fs::write(on.work.join("b.txt"), "not committed").unwrap();
    assert_eq!(why(&on, "2", true).await, Why::Uncommitted);
    assert_eq!(
        std::fs::read_to_string(on.work.join("b.txt")).unwrap(),
        "not committed"
    );
    assert_eq!(head(&on.work, "HEAD"), before);
    assert_eq!(on_branch(&on.work), BRANCH);
    assert!(on.stage.column::<String>(LISTENED).is_empty());
}

#[tokio::test]
async fn one_another_task_follows_is_left_to_it() {
    let on = beside().await;
    on.stage.run(&format!(
        "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           SELECT '{other}', project_id, 'Retries', 'retries', 'open', created_by_actor_id, created_at FROM tasks WHERE id = '{TASK}';
         INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
             listening, created_at, updated_at, state)
           SELECT '{link}', '{PROJECT}', '{other}', id, 'github', 'change', 'their-2', 'meridian/api#2', '#2', '{url}', '{{}}', 1,
             '2026-11-02T08:00:00.000Z', '2026-11-02T08:00:00.000Z', 'open' FROM connections LIMIT 1;",
        other = id("task", 2),
        link = id("xlink", 9),
        url = url_of(&on, 2),
    ));
    match refused(&on, "2", true).await {
        ErrorCode::AttachRefused { why, task, .. } => {
            assert_eq!((why, task.unwrap()), (Why::Followed, "retries".to_owned()));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn cut_short_before_its_record_it_is_kept_as_the_person_presses_again() {
    let on = beside().await;
    on.stops_at("INSERT ON change_sets");
    attaches(&on, "2", true).await.unwrap_err();
    let ours = head(&on.work, "HEAD");
    assert_eq!(head(&on.work, "HEAD^"), on.there(THEIRS));
    on.goes_on();
    let attached = attaches(&on, "2", false).await.unwrap();
    assert_eq!((attached.asks, attached.own), (false, 1));
    assert_eq!(head(&on.work, "HEAD"), ours);
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1"]);
}

#[tokio::test]
async fn a_folder_with_no_branch_yet_gets_the_task_s_unless_one_was_left() {
    let on = beside().await;
    git(&on.work, &["checkout", "-q", "--detach", "main"]);
    on.stage.run("UPDATE folders SET branched_at = NULL");
    assert_eq!(why(&on, "2", true).await, Why::BranchTaken);
    git(&on.work, &["branch", "-q", "-D", BRANCH]);
    let attached = attaches(&on, "2", true).await.unwrap();
    assert_eq!((attached.started, attached.own), (true, 0));
    assert_eq!(on_branch(&on.work), BRANCH);
    assert_eq!(head(&on.work, "HEAD"), on.there(THEIRS));
    let branched = "SELECT branched_at IS NOT NULL FROM folders";
    assert!(on.stage.one::<bool>(branched));
}

/// A task beside a pull request from someone's own fork, #3, at the commit #2 is at.
async fn beside_a_fork() -> Ready {
    let on = beside().await;
    on.hosts(&["you", "api"], "fork.git");
    on.stage.host.add_pull_request(FakePullRequest {
        fork: Some(vec!["you".to_owned(), "api".to_owned()]),
        head_sha: Some(on.there(THEIRS)),
        ..theirs_from(THEIRS)
    });
    on
}

#[tokio::test]
async fn one_from_a_fork_is_attached_only_where_its_author_lets_maintainers_push() {
    let on = beside_a_fork().await;
    let (ours, host) = (head(&on.work, "HEAD"), &on.stage.host);
    match refused(&on, "3", true).await {
        ErrorCode::AttachRefused { why, path, .. } => {
            assert_eq!(
                (why, path.unwrap()),
                (Why::EditsDisabled, "you/api".to_owned())
            );
        }
        other => panic!("{other:?}"),
    }
    host.allow_fork_push(3, true);
    host.let_push(&["meridian", "api"], false);
    assert_eq!(why(&on, "3", true).await, Why::CantPush);
    host.let_push(&["meridian", "api"], true);
    host.lose_fork(3);
    assert_eq!(why(&on, "3", true).await, Why::ForkGone);
    assert_eq!(head(&on.work, "HEAD"), ours);
    assert!(on.stage.column::<String>(LISTENED).is_empty());
}

#[tokio::test]
async fn work_attached_to_one_from_a_fork_goes_to_the_fork_and_nowhere_else() {
    let on = beside_a_fork().await;
    on.stage.host.allow_fork_push(3, true);
    let (before, fork) = (on.there(THEIRS), on.root.path().join("fork.git"));
    let on = at_its_end_on(on, "3").await;
    let ours = head(&on.work, "HEAD");
    let ended = ends(&on, TaskEnd::Draft).await.unwrap();
    assert_eq!(
        ended.summary,
        "Pushed to pull request #3, which the task follows."
    );
    assert_eq!(head(&fork, THEIRS), ours);
    assert_eq!(on.there(THEIRS), before);
    assert_eq!(on.stage.host.changes().len(), 3);
}

/// A task attached to #2, which it listens to no more, with a commit after, and its run at its plan's end.
async fn at_its_end() -> Ready {
    at_its_end_on(beside().await, "2").await
}

async fn at_its_end_on(on: Ready, number: &str) -> Ready {
    let on = on.with_plan("");
    attaches(&on, number, true).await.unwrap();
    // A Ship of its own can't go up, and stands for the run that ends.
    let link = url_of(&on, number.parse().unwrap());
    let stopped = on.stage.changes.stop_listening(person(), TASK, &link);
    stopped.await.unwrap();
    on.commits("d.txt", "four");
    on.holds();
    on.ship("push").await.unwrap();
    on.stage.run(
        "UPDATE node_attempts SET state = 'running' WHERE state = 'waiting_attention'; UPDATE folders SET held_at = NULL",
    );
    on
}

async fn ends(on: &Ready, end: TaskEnd) -> Result<Ended, Failed> {
    let ending = Ending {
        run_id: on.stage.one("SELECT id FROM runs ORDER BY rowid"),
        attempt_id: on.stage.one("SELECT id FROM node_attempts ORDER BY rowid"),
        end,
        opened: Arc::default(),
    };
    let changes = &on.stage.changes;
    let ended = changes.publish_ending(TASK.to_owned(), ending).await;
    on.stage.home.background.settled().await;
    ended
}

const SENT: &str = "SELECT head_commit FROM repository_changes ORDER BY rowid";
const SEEN: &str = "SELECT snapshot ->> '$.headSha' FROM external_links";

#[tokio::test]
async fn its_plan_ends_on_the_one_it_was_attached_to_and_opens_no_other() {
    let on = at_its_end().await;
    let ours = head(&on.work, "HEAD");
    let ended = ends(&on, TaskEnd::Draft).await.unwrap();
    assert_eq!(
        ended.summary,
        "Pushed to pull request #2, which the task follows."
    );
    assert!(
        ended.published.text().contains("\"attached\":true"),
        "{:?}",
        ended.published
    );
    assert_eq!(on.there(THEIRS), ours);
    assert_eq!(on.stage.host.changes().len(), 2);
    assert_eq!(on.stage.one::<String>(SENT), ours);
    assert_eq!(on.stage.one::<String>(SEEN), ours);
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1"]);
}

#[tokio::test]
async fn a_plan_that_ends_on_its_branch_sends_the_one_it_was_attached_to_nothing() {
    let on = at_its_end().await;
    // Stepped back from a pull request, whose plan says it stays as it is.
    on.stage.run(&format!(
        "INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, state, parameters, proposed_by_actor_id, proposed_at)
           SELECT '{}', project_id, id, (SELECT id FROM workflow_versions LIMIT 1), 'accepted', '{{\"keptOpen\":true}}', created_by_actor_id, created_at FROM tasks WHERE id = '{TASK}'",
        id("plan", 1),
    ));
    let theirs = on.there(THEIRS);
    let ended = ends(&on, TaskEnd::None).await.unwrap();
    assert!(
        ended
            .summary
            .starts_with("It ends on its branch here: PR #2 stays as it is"),
        "{}",
        ended.summary
    );
    assert_eq!(on.there(THEIRS), theirs);
}

#[tokio::test]
async fn what_someone_pushed_there_meanwhile_is_never_pushed_over() {
    let on = at_its_end().await;
    let theirs = they_commit(&on, "more.txt", "more");
    match ends(&on, TaskEnd::Draft).await.unwrap_err() {
        Failed::Push(refused) => assert_eq!(refused.why, PushRefusal::Behind),
        other => panic!("{other:?}"),
    }
    assert_eq!(on.there(THEIRS), theirs);
    assert_eq!(on.stage.host.changes().len(), 2);
}

#[tokio::test]
async fn what_went_up_is_kept_though_its_host_doesn_t_answer_after() {
    let on = at_its_end().await;
    let ours = head(&on.work, "HEAD");
    let said = FakeFailure::default();
    on.stage.host.fail_next("change", Reason::Unreachable, said);
    let ended = ends(&on, TaskEnd::Draft).await;
    assert_eq!(on.there(THEIRS), ours);
    assert_eq!(on.stage.one::<String>(SENT), ours, "{ended:?}");
    assert_eq!(on.stage.one::<String>(SEEN), ours);
    assert!(ended.is_err());
}

#[tokio::test]
async fn a_run_stopped_as_it_ends_sends_nothing() {
    let on = at_its_end().await;
    let theirs = on.there(THEIRS);
    on.stage.run("UPDATE node_attempts SET state = 'cancelled'");
    ends(&on, TaskEnd::Draft).await.unwrap_err();
    assert_eq!(on.there(THEIRS), theirs);
}

/// A task attached to #2 as it goes from its repository's default branch, or one protected once the task follows it.
async fn from_a_shared_branch(protected: bool) -> Ready {
    let on = beside().await;
    if !protected {
        let (path, listing) = (["meridian", "api"], FakeListing::default());
        on.stage.host.add_repository_as(&path, THEIRS, listing);
    }
    let on = at_its_end_on(on, "2").await;
    if protected {
        on.stage.host.protect(THEIRS);
    }
    on
}

const ONLY_THEIRS: &str = "Nothing went up: PR #2 is from colleague/retry, a default or protected branch, so its commits are yours to push.";

#[tokio::test]
async fn nothing_goes_onto_a_branch_others_build_on_but_by_the_person_s_push() {
    for protected in [false, true] {
        let on = from_a_shared_branch(protected).await;
        let (before, ours) = (on.there(THEIRS), head(&on.work, "HEAD"));
        match ends(&on, TaskEnd::Draft).await {
            Err(Failed::Refused(why)) => assert_eq!(why, ONLY_THEIRS),
            other => panic!("{other:?}"),
        }
        assert_eq!(on.there(THEIRS), before);
        // Nor by a Ship of what was held before: nothing of it waits for one any more, and it is kept as the person's.
        on.stage
            .run("UPDATE runs SET state = 'succeeded', ended_at = '2026-11-02T08:00:00.000Z'");
        on.holds();
        on.stage
            .run("UPDATE external_links SET listening = 1, snapshot = json_remove(snapshot, '$.guarded')");
        on.ship("push").await.unwrap();
        on.stage.home.background.settled().await;
        assert_eq!(on.there(THEIRS), before);
        let held = "SELECT count(*) FROM folders WHERE held_at IS NOT NULL";
        assert_eq!(on.stage.one::<i64>(held), 0);
        let guarded = "SELECT snapshot ->> '$.guarded' FROM external_links";
        assert_eq!(on.stage.one::<i64>(guarded), 1);
        let link = url_of(&on, 2);
        let pushed = on
            .stage
            .changes
            .push(person(), TASK.to_owned(), ours.clone(), Some(link));
        pushed.await.unwrap();
        assert_eq!(on.there(THEIRS), ours);
    }
}

#[tokio::test]
async fn a_fork_s_own_default_branch_is_what_was_offered_and_a_protected_one_of_it_isn_t() {
    for protected in [false, true] {
        let on = beside_a_fork().await;
        let (fork, listing) = (["you", "api"], FakeListing::default());
        on.stage.host.add_repository_as(&fork, THEIRS, listing);
        git(&on.work, &["remote", "rename", "origin", "upstream"]);
        let origin = "https://github.com/you/api.git";
        git(&on.work, &["remote", "add", "origin", origin]);
        on.stage
            .run("UPDATE repository_bindings SET change_target = 'upstream'");
        let on = at_its_end_on(on, "3").await;
        if protected {
            on.stage.host.protect(THEIRS);
        }
        let there = || head(&on.root.path().join("fork.git"), THEIRS);
        let before = there();
        match (ends(&on, TaskEnd::Draft).await, protected) {
            (Ok(_), false) => assert_eq!(there(), head(&on.work, "HEAD")),
            (Err(Failed::Refused(why)), true) => {
                assert_eq!(why, ONLY_THEIRS.replace("#2", "#3"));
                assert_eq!(there(), before);
            }
            (other, _) => panic!("{protected}: {other:?}"),
        }
    }
}
