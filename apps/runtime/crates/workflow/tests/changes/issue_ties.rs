//! The issues a task comes from, moved to In Progress on their tracker as its work begins (`started`, packages/runtime/src/
//! connections/issues/issues.ts): each once, one its tracker refuses leaving the others to move. What the record and its
//! tracker then have is held to the TypeScript's by the harness's scenarios (packages/runtime-conformance/scenarios/issues.ts).

use althar_connectors::errors::Reason;
use althar_connectors::testing::{FakeFailure, FakeIssue};
use althar_rt_workflow::changes::issue_parts::Whose;

use crate::stage::{Stage, TASK};
use crate::support::home::PROJECT;

/// Its task, from two issues of its repository.
async fn from_two() -> Stage {
    let stage = Stage::new().await;
    // A link is read through a connection that is signed in.
    stage.run("UPDATE connections SET state = 'ready'");
    for (number, title) in [(12, "It loses a cent"), (13, "And the tax")] {
        let issue = FakeIssue::new(format!("meridian/api#{number}"), title);
        stage.host.add_issue(issue);
        let link = format!("https://github.com/meridian/api/issues/{number}");
        let read = stage.changes.read_issue(PROJECT, &link).await.unwrap();
        let tied = stage.changes.attach_issue((PROJECT, TASK), read);
        tied.await.unwrap();
    }
    stage
}

#[tokio::test]
async fn each_moves_once_and_one_refused_says_why_and_leaves_the_other_to_move() {
    let stage = from_two().await;
    let refusal = FakeFailure {
        message: Some("It is locked.".to_owned()),
        ..FakeFailure::default()
    };
    stage.host.fail_next("start", Reason::Rejected, refusal);
    stage.changes.issues_started(TASK);
    stage.home.background.settled().await;
    let said = [
        "Couldn’t move #12 to In Progress: It is locked",
        "Moved #13 to In Progress",
    ];
    assert_eq!(stage.lines(), said);
    // Started again, by a plan after its first, it leaves both to the person.
    stage.changes.issues_started(TASK);
    stage.home.background.settled().await;
    assert_eq!(stage.lines(), said);
    let kept =
        "SELECT snapshot ->> '$.status.name' FROM external_links WHERE kind = 'issue' ORDER BY key";
    let kept: Vec<String> = stage.column(kept);
    assert_eq!(kept[1], "In Progress");
    assert_ne!(kept[0], "In Progress");
}

#[tokio::test]
async fn one_tied_again_is_one_and_each_is_done_in_part_or_whole_alone_or_with_the_others() {
    let stage = from_two().await;
    let read = stage
        .changes
        .read_issue(PROJECT, "https://github.com/meridian/api/issues/12");
    let read = read.await.unwrap();
    let tied = stage.changes.attach_issue((PROJECT, TASK), read);
    tied.await.unwrap();
    let parts = || -> Vec<i64> {
        stage.column("SELECT part_of FROM external_links WHERE kind = 'issue' ORDER BY key")
    };
    let set = async |part, whose| stage.changes.set_issue_parts(TASK, part, whose).await;
    set(true, Whose::First).await.unwrap();
    assert_eq!(parts(), [1, 0]);
    set(true, Whose::Each).await.unwrap();
    assert_eq!(parts(), [1, 1]);
    set(false, Whose::Named(" #13 ".to_owned())).await.unwrap();
    assert_eq!(parts(), [1, 0]);
    assert!(set(true, Whose::Named("#99".to_owned())).await.is_err());
}
