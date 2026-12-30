//! A task whose pull request on its fork closed, its work gone on from the same branch into the repository the fork came from.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_connectors::errors::Reason;
use althar_connectors::testing::{FakeFailure, FakePullRequest, FakeServiceOptions};
use althar_rt_store::follow_ups::{ChangeClosed, End};

use crate::attaching::attaches;
use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::pushing::head;
use crate::waiting::{commit, git};

const LINE: &str = "Following PR #3 on meridian/api, from the same branch: Add a retry";
const LINKS: &str =
    "SELECT ref || ' ' || state || ' ' || listening FROM external_links ORDER BY created_at, rowid";
const OWED: &str = "SELECT state || ' ' || attempts FROM work_items WHERE kind = 'change_closed'";

/// A fork's clone, whose pull requests open on the fork itself, and a task through to its own there, #2.
async fn on_the_fork() -> Ready {
    on_a_fork(|_| {}).await
}

async fn on_a_fork(says: impl FnOnce(&mut FakeServiceOptions)) -> Ready {
    let on = Ready::hosted(says).await;
    on.hosts(&["you", "api"], "fork.git");
    git(&on.work, &["remote", "rename", "origin", "upstream"]);
    let fork = "https://github.com/you/api.git";
    git(&on.work, &["remote", "add", "origin", fork]);
    on.stage
        .run("UPDATE repository_bindings SET change_target = 'fork'");
    on.open().await.unwrap();
    assert_eq!(on.stage.column::<String>(LINKS), ["you/api#2 open 1"]);
    // Nothing of a launch's follows before what an earlier one owed.
    on.stage.follow_ups.resume().await;
    on
}

/// Its work goes on into the repository the fork came from, from the same branch on the fork, opened by hand.
fn upstream_from(on: &Ready, target: Option<&str>) {
    on.stage.host.add_pull_request(FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Add a retry".to_owned(),
        author: "you".to_owned(),
        source: Some(BRANCH.to_owned()),
        target: target.map(str::to_owned),
        fork: Some(vec!["you".to_owned(), "api".to_owned()]),
        head_sha: Some(head(&on.root.path().join("fork.git"), BRANCH)),
        ..FakePullRequest::default()
    });
}

/// The host closes the task's, and Althar hears it.
async fn closes(on: &Ready) {
    on.stage.host.close(2);
    on.stage.look().await;
}

/// How many times the host was asked what is open from a branch.
fn looks(on: &Ready) -> usize {
    let asked = on.stage.host.calls().into_iter();
    asked.filter(|call| call == "findChanges").count()
}

impl Ready {
    /// Waits until the host was asked so many times, and Althar has what it said.
    async fn looked(&self, times: usize) {
        while looks(self) < times {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The thread's lines about a pull request it follows.
fn following(on: &Ready) -> Vec<String> {
    let lines = on.stage.lines().into_iter();
    lines.filter(|line| line.starts_with("Following")).collect()
}

#[tokio::test]
async fn the_one_open_from_its_branch_upstream_is_followed_as_if_attached_and_said_once() {
    let on = on_the_fork().await;
    upstream_from(&on, None);
    closes(&on).await;
    assert_eq!(
        on.stage.column::<String>(LINKS),
        ["you/api#2 closed 0", "meridian/api#3 open 1"]
    );
    assert_eq!(following(&on), [LINE]);
    assert_eq!(on.stage.column::<String>(OWED), ["done 1"]);
    // Althar found it: nobody asked for it.
    let by = "SELECT a.kind FROM record_events e JOIN actors a ON a.id = e.actor_id WHERE e.type = 'external_link.change_attached'";
    assert_eq!(on.stage.one::<String>(by), "system");
    // Given again, as after a restart that stopped once it had followed it: it is followed once, and said once.
    let link = "SELECT id FROM external_links WHERE ref = 'you/api#2'";
    on.stage.follow_ups.unowed(&End::ChangeClosed(ChangeClosed {
        thread_id: id("thr", 1),
        task_id: id("task", 1),
        link_id: on.stage.one(link),
    }));
    on.stage.home.background.settled().await;
    assert_eq!(looks(&on), 2);
    assert_eq!(following(&on), [LINE]);
}

#[tokio::test]
async fn a_look_its_host_couldn_t_answer_is_made_again_later_and_given_up_after_a_few() {
    let on = on_the_fork().await;
    upstream_from(&on, None);
    let fails = || {
        let failure = FakeFailure::default();
        on.stage
            .host
            .fail_next("findChanges", Reason::Unreachable, failure);
    };
    on.stage.host.close(2);
    // The first at once, then two minutes on, four, eight and sixteen.
    for (nth, minutes) in [0, 2, 4, 8, 16].into_iter().enumerate() {
        fails();
        match nth {
            0 => on.stage.changes.refresh(&id("task", 1)),
            _ => {
                let clock = &on.stage.home.clock;
                clock.advance(Duration::from_secs(minutes * 60 - 1)).await;
                assert_eq!(looks(&on), nth);
                clock.advance(Duration::from_secs(1)).await;
            }
        }
        on.looked(nth + 1).await;
    }
    on.stage.home.background.settled().await;
    assert_eq!(on.stage.column::<String>(OWED), ["done 1"]);
    assert!(following(&on).is_empty());
}

#[tokio::test]
async fn a_look_its_host_couldn_t_answer_once_follows_it_as_it_is_made_again() {
    let on = on_the_fork().await;
    upstream_from(&on, None);
    let failure = FakeFailure::default();
    on.stage
        .host
        .fail_next("findChanges", Reason::Unreachable, failure);
    on.stage.host.close(2);
    on.stage.changes.refresh(&id("task", 1));
    on.looked(1).await;
    on.stage.later(120).await;
    assert_eq!(looks(&on), 2);
    assert_eq!(following(&on), [LINE]);
}

#[tokio::test]
async fn stopped_as_it_looked_it_looks_at_the_next_launch() {
    let holding = Arc::new(AtomicBool::new(true));
    let held = holding.clone();
    let mut on = on_a_fork(|options| {
        let before = options.waits_for.take().unwrap();
        options.waits_for = Some(Arc::new(move |method| {
            if method == "findChanges" && held.load(Ordering::SeqCst) {
                return Box::pin(std::future::pending());
            }
            before(method)
        }));
    })
    .await;
    upstream_from(&on, None);
    on.stage.host.close(2);
    on.stage.changes.refresh(&id("task", 1));
    on.looked(1).await;
    holding.store(false, Ordering::SeqCst);
    on.stage.starts_again().await;
    on.stage.follow_ups.resume().await;
    on.stage.home.background.settled().await;
    assert_eq!(looks(&on), 2);
    assert_eq!(following(&on), [LINE]);
    assert_eq!(on.stage.column::<String>(OWED), ["done 2"]);
}

#[tokio::test]
async fn where_none_or_several_are_open_from_its_branch_the_person_attaches_one() {
    for targets in [&[][..], &[None, Some("release/0.8")]] {
        let on = on_the_fork().await;
        for target in targets {
            upstream_from(&on, *target);
        }
        closes(&on).await;
        assert_eq!(looks(&on), 1);
        assert!(following(&on).is_empty());
        if targets.is_empty() {
            upstream_from(&on, None);
        }
        let link = "https://github.com/meridian/api/pull/3";
        assert!(!attaches(&on, link, false).await.unwrap().asks);
        assert_eq!(following(&on), ["Following PR #3: Add a retry"]);
    }
}

#[tokio::test]
async fn one_its_branch_moved_past_the_head_of_is_left_to_the_person() {
    let on = on_the_fork().await;
    let fork = on.root.path().join("fork.git");
    // Someone rewrote the branch there since: what is there isn't in the folder.
    let rewrite = on.root.path().join("rewrite");
    git(
        on.root.path(),
        &["clone", "-q", "-b", BRANCH, "fork.git", "rewrite"],
    );
    commit(&rewrite, "z.txt", "theirs");
    git(&rewrite, &["push", "-q", fork.to_str().unwrap(), BRANCH]);
    on.commits("y.txt", "mine");
    upstream_from(&on, None);
    closes(&on).await;
    assert_eq!(looks(&on), 1);
    assert!(following(&on).is_empty());
}

#[tokio::test]
async fn its_host_is_asked_nothing_where_it_was_upstream_already_or_from_someone_else_s_fork() {
    for (seen, by) in [
        ("$.repository", r#"["meridian","api"]"#),
        ("$.head", r#"["dana","api"]"#),
    ] {
        let on = on_the_fork().await;
        upstream_from(&on, None);
        on.stage.run(&format!(
            "UPDATE external_links SET state = 'closed', listening = 0,
               snapshot = json_set(snapshot, '$.state', 'closed', '{seen}', json('{by}'))"
        ));
        on.stage.follow_ups.unowed(&End::ChangeClosed(ChangeClosed {
            thread_id: id("thr", 1),
            task_id: id("task", 1),
            link_id: on.stage.one("SELECT id FROM external_links"),
        }));
        on.stage.home.background.settled().await;
        assert_eq!(looks(&on), 0, "{seen}");
        assert!(following(&on).is_empty());
    }
}
