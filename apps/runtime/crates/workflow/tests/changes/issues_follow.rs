//! A task's issues moved on with its pull request (`followPullRequest`, packages/runtime/src/workflow/tasks/issueChanges.ts):
//! to In Review as it opens, closed as it merges, told what landed where the task did only part of one. What the record and its
//! tracker then have is held to the TypeScript's by the harness's scenario (packages/runtime-conformance/scenarios/
//! issuesFollow.ts), whose tracker has no review status of its own.

use althar_connectors::errors::Reason;
use althar_connectors::model::{Status, StatusCategory};
use althar_connectors::testing::{FakeFailure, FakeIssue};
use althar_rt_workflow::changes::issue_parts::Whose;

use crate::merged::id;
use crate::opening::Ready;
use crate::stage::{Stage, TASK};
use crate::support::home::{PERSON, PROJECT};

/// The cards of changes to issues, in order: the thread each is on, how it went, what its note says, and what it changes.
const CARDS: &str = "SELECT substr(thread_id, -1) || ' ' || state || ' ' || direct || ' ' || coalesce(note, '') || ' '
    || coalesce(changes ->> '$[0].change.status.name', changes ->> '$[0].comment', 'close') FROM issue_changes ORDER BY created_at, rowid";

/// Ties an issue of the tracker's to the task, as `status` has it there.
async fn tie(stage: &Stage, number: u32, status: Option<(&str, StatusCategory)>) {
    let key = format!("MER-{number}");
    let issue = FakeIssue {
        status: status.map(|(name, category)| Status {
            name: name.to_owned(),
            category,
        }),
        ..FakeIssue::new(key.as_str(), "It loses a cent")
    };
    stage.tracker.add_issue(issue);
    let read = stage.changes.read_issue(PROJECT, &key).await.unwrap();
    let tied = stage.changes.attach_issue((PROJECT, TASK), read);
    tied.await.unwrap();
}

/// A coordinator, and a tracker of the person's beside the repository's own host.
async fn ready() -> Ready {
    let on = Ready::new().await;
    on.stage.run(&format!(
        "INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at)
           VALUES ('{}', '{PROJECT}', 'coordinator', '{PERSON}', '2026-11-02T08:00:00.000Z');
         INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref, state,
             created_at, updated_at)
           SELECT '{}', device_id, 'linear', 'https://linear.app', 'https://api.linear.app', account_id, account_login, auth,
             credential_ref, state, created_at, updated_at FROM connections;",
        id("thr", 9),
        id("conn", 9),
    ));
    on
}

/// A task of the issues of these statuses, its pull request opened.
async fn opened(issues: &[Option<(&str, StatusCategory)>]) -> Ready {
    let on = ready().await;
    for (issue, number) in issues.iter().zip(12..) {
        tie(&on.stage, number, *issue).await;
    }
    on.open().await.unwrap();
    on.stage.home.background.settled().await;
    on
}

#[tokio::test]
async fn each_goes_to_review_as_it_opens_and_is_closed_as_it_merges() {
    let on = opened(&[
        None,
        Some(("Done", StatusCategory::Done)),
        Some(("In Review", StatusCategory::Started)),
    ])
    .await;
    // In the task's own thread; one there already, or over, is left as it is.
    let review = "1 applied 1 PR #2 opened In Review";
    assert_eq!(on.stage.column::<String>(CARDS), [review]);
    on.merges(2).await;
    on.stage.home.background.settled().await;
    // In the coordinator's, as the task is done.
    let closed = "9 applied 1 PR #2 merged close";
    assert_eq!(on.stage.column::<String>(CARDS), [review, closed, closed]);
    // Its note goes to the pull request, and says whose it was.
    let why = "SELECT content ->> '$.noteUrl' || ' ' || (content ->> '$.task') FROM thread_items WHERE kind = 'issue_changes' LIMIT 1";
    let url = &on.opened()[0].url;
    assert_eq!(on.stage.one::<String>(why), format!("{url} Round up"));
}

#[tokio::test]
async fn one_done_in_part_is_told_what_landed_though_issues_move_by_hand() {
    let on = ready().await;
    tie(&on.stage, 12, None).await;
    tie(&on.stage, 13, None).await;
    let part = Whose::Named("MER-13".to_owned());
    (on.stage.changes)
        .set_issue_parts(TASK, true, part)
        .await
        .unwrap();
    on.open().await.unwrap();
    // Its issue moves as the pull request opens, in its own time, before issues no longer do.
    on.stage.home.background.settled().await;
    on.stage
        .run("UPDATE policies SET rules = json_set(rules, '$.moveIssues', json('false'))");
    on.merges(2).await;
    on.stage.home.background.settled().await;
    let url = &on.opened()[0].url;
    let body = format!("Part of this landed in [PR #2]({url}), merged:\n\nRound up");
    let told = on.stage.tracker.issue_comments("MER-13");
    assert_eq!(told, [body.as_str()]);
    // Each went to review while issues still moved; the one it does whole isn't closed once they don't.
    let review = "1 applied 1 PR #2 opened In Review".to_owned();
    let said = [review.clone(), review, format!("9 applied 1  {body}")];
    assert_eq!(on.stage.column::<String>(CARDS), said);
    let status = "SELECT count(*) FROM issue_changes WHERE changes ->> '$[0].change.close'";
    assert_eq!(on.stage.one::<i64>(status), 0);
}

#[tokio::test]
async fn one_its_tracker_refuses_says_why_on_its_card_and_leaves_the_other_to_move() {
    let on = opened(&[None, None]).await;
    let refusal = FakeFailure::default();
    on.stage
        .tracker
        .fail_next("update", Reason::Forbidden, refusal);
    on.merges(2).await;
    on.stage.home.background.settled().await;
    let cards: Vec<String> = on.stage.column(CARDS);
    assert_eq!(
        cards[2..],
        [
            "9 failed 1 PR #2 merged close",
            "9 applied 1 PR #2 merged close"
        ]
    );
}
