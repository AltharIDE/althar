//! What a lead left on its task's branch goes up on its own, once, where nothing says it is the person's to send: and where it
//! can't, its card says why, once per reason.

use althar_connectors::errors::Reason;
use althar_connectors::testing::FakeFailure;

use crate::merged::id;
use crate::opening::BRANCH;
use crate::pushing::{Pushed, head};
use crate::stage::Stage;
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

/// Within the turn below.
pub const AT: &str = "2026-11-02T08:00:30Z";
/// Outside every turn, by the clock of the tests.
const LATER: &str = "2026-11-02T08:30:00Z";
const HELD: &str = "SELECT payload ->> '$.why' FROM observations WHERE kind = 'push_held' ORDER BY observed_at, rowid";
const UP: &str = "Pushed 1 commit to PR #1 as the lead's turn ended.";

/// A turn Althar's own words began, long over: it holds nothing for Ship.
pub fn turn(stage: &Stage) {
    stage.run(&format!(
        "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at, delivered_at, ended_at)
           VALUES ('{}', '{PROJECT}', '{}', '{}', 1, 'completed', '2026-11-02T08:00:00.000Z', '2026-11-02T08:00:00.000Z', '2026-11-02T08:01:00.000Z')",
        id("turn", 1),
        id("thr", 1),
        id("sess", 1),
    ));
}

/// Commits as its lead did, in that turn.
pub fn by_lead(work: &std::path::Path, file: &str, words: &str) -> String {
    commit_at(work, (file, words), AT)
}

fn commit_at(work: &std::path::Path, (file, words): (&str, &str), at: &str) -> String {
    commit(work, file, words);
    git(
        work,
        &["commit", "-q", "--amend", "--no-edit", "--date", at],
    );
    head(work, "HEAD")
}

impl Pushed {
    /// One whose lead committed in its turn, with nothing pushed yet.
    async fn left() -> (Self, String) {
        let on = Self::new().await;
        on.stage.look().await;
        turn(&on.stage);
        let left = by_lead(&on.work, "c.txt", "three");
        (on, left)
    }

    async fn goes(&self) {
        self.stage.changes.push_now(PROJECT);
        self.stage.home.background.settled().await;
    }

    /// Nothing went up, for `why` as its card says it.
    fn waits(&self, why: &str) {
        assert_eq!(self.stage.column::<String>(HELD).last().unwrap(), why);
        assert!(!self.stage.lines().contains(&UP.to_owned()));
    }
}

#[tokio::test]
async fn it_goes_up_once_and_says_so_and_its_lead_hears_nothing() {
    let (on, left) = Pushed::left().await;
    on.stage.told();
    for _ in 0..2 {
        on.goes().await;
        assert_eq!(on.there(), left);
        on.is_kept(&left);
        let said = on.stage.lines();
        assert_eq!(said.iter().filter(|line| *line == UP).count(), 1);
    }
    assert!(on.stage.told().is_empty());
    assert!(on.stage.column::<String>(HELD).is_empty());
}

#[tokio::test]
async fn what_a_stop_left_goes_up_at_the_launch() {
    let (mut on, left) = Pushed::left().await;
    on.stage.starts_again().await;
    assert_eq!(on.there(), left);
    assert!(on.stage.lines().contains(&UP.to_owned()));
}

#[tokio::test]
async fn cut_short_before_its_record_it_isn_t_sent_again() {
    let (mut on, left) = Pushed::left().await;
    // The push got there, and Althar stopped before keeping that it did.
    git(&on.work, &["push", "-q", "origin", "HEAD"]);
    on.stage.starts_again().await;
    assert_eq!(on.there(), left);
    assert!(!on.stage.lines().contains(&UP.to_owned()));
    assert!(on.stage.column::<String>(HELD).is_empty());
}

#[tokio::test]
async fn what_the_person_committed_by_hand_waits_for_ship() {
    let (on, _) = Pushed::left().await;
    // Outside every turn: now, by the computer's own clock.
    on.commits("d.txt", "four");
    on.goes().await;
    assert_eq!(on.there(), on.first);
    let events = "SELECT type FROM record_events WHERE type LIKE 'folder.%'";
    let events = || on.stage.column::<String>(events);
    assert_eq!(events(), ["folder.held_for_ship"]);
    // Pushed there by the person themselves, nothing waits any more.
    git(&on.work, &["push", "-q", "origin", "HEAD"]);
    on.stage.look().await;
    on.goes().await;
    assert_eq!(events(), ["folder.held_for_ship", "folder.hold_left"]);
}

#[tokio::test]
async fn a_project_that_leaves_every_push_to_the_person_sends_nothing_until_it_does() {
    let (on, left) = Pushed::left().await;
    let says = |pushes: bool| {
        let rules = "UPDATE policies SET rules = json_set(rules, '$.pushCommits', json(";
        on.stage.run(&format!("{rules}'{pushes}'))"));
    };
    on.replace(&left, &"b".repeat(40)).await.unwrap_err();
    says(false);
    on.goes().await;
    assert_eq!(on.there(), on.first);
    assert!(on.stage.column::<String>(HELD).is_empty());
    says(true);
    on.goes().await;
    assert_eq!(on.there(), left);
}

#[tokio::test]
async fn nothing_goes_over_what_someone_else_pushed() {
    let (on, _) = Pushed::left().await;
    // On top of what the lead has: a push of the person's own, from this folder.
    git(&on.work, &["push", "-q", "origin", "HEAD"]);
    let theirs = on.there();
    by_lead(&on.work, "d.txt", "four");
    on.goes().await;
    assert_eq!(on.there(), theirs);
    on.waits("Someone else pushed to PR #1");
    // From elsewhere: a commit this branch hasn't.
    let tree = format!("{theirs}^{{tree}}");
    let args = ["commit-tree", &tree, "-p", &theirs, "-m", "Theirs"];
    let far = git(&on.remote, &args);
    git(
        &on.remote,
        &["update-ref", "refs/heads/althar/round-up", &far],
    );
    on.goes().await;
    assert_eq!(on.there(), far);
    assert!(!on.stage.lines().contains(&UP.to_owned()));
}

#[tokio::test]
async fn a_branch_althar_brought_up_to_date_on_its_host_is_still_its_own() {
    let on = Pushed::new().await;
    on.stage.look().await;
    turn(&on.stage);
    // The host's merge of main, which Althar asked for and this folder has since.
    let update = by_lead(&on.work, "main.txt", "main");
    git(&on.work, &["push", "-q", "origin", "HEAD"]);
    let link: String = on.stage.one("SELECT id FROM external_links");
    let from = &on.first;
    on.stage.run(&format!(
        "INSERT INTO observations (id, source, project_id, subject_type, subject_id, kind, payload, observed_at)
           VALUES ('{}', 'test', '{PROJECT}', 'external_link', '{link}', 'branch_updated',
             '{{\"id\":\"one\",\"from\":\"{from}\",\"head\":\"{update}\"}}', '2026-11-02T08:00:40.000Z')",
        id("obs", 900),
    ));
    let left = by_lead(&on.work, "c.txt", "three");
    // The host says that head isn't the merge it made: someone else's, asked once and kept.
    on.goes().await;
    on.waits("Someone else pushed to PR #1");
    let read = "SELECT payload ->> '$.made' FROM observations WHERE kind = 'branch_update_read'";
    assert_eq!(on.stage.column::<Option<String>>(read), [None]);
    // Where it was, it is Althar's own.
    on.stage.run(&format!(
        "UPDATE observations SET payload = json_set(payload, '$.made', '{update}') WHERE kind = 'branch_update_read'"
    ));
    on.goes().await;
    assert_eq!(on.there(), left);
}

#[tokio::test]
async fn out_of_reach_it_waits_with_why_until_the_person_pushes() {
    let (on, left) = Pushed::left().await;
    let host = &on.stage.host;
    host.fail_next("change", Reason::Unreachable, FakeFailure::default());
    on.goes().await;
    on.waits("Althar couldn't reach PR #1");
    on.push(&left).await.unwrap();
    assert_eq!(on.there(), left);
}

#[tokio::test]
async fn once_the_person_stopped_its_lead_it_waits_for_them() {
    let (on, _) = Pushed::left().await;
    let link: String = on.stage.one("SELECT id FROM external_links");
    on.stage.run(&format!(
        "INSERT INTO observations (id, source, project_id, subject_type, subject_id, kind, payload, observed_at)
           VALUES ('{}', 'test', '{PROJECT}', 'external_link', '{link}', 'taken', '{{\"how\":\"stopped\"}}', '2099-01-01T00:00:00.000Z')",
        id("obs", 901),
    ));
    on.goes().await;
    assert_eq!(on.there(), on.first);
    on.waits("You stopped the lead before it pushed");
}

#[tokio::test]
async fn what_the_person_commits_as_its_host_is_asked_stays_and_waits_for_ship() {
    let (on, held) = crate::shipping_refused::held().await;
    on.stage.run("UPDATE folders SET held_at = NULL");
    let before = git(&on.work, &["rev-parse", "HEAD~1"]);
    git(&on.work, &["reset", "-q", "--hard", &before]);
    turn(&on.stage);
    let left = by_lead(&on.work, "c.txt", "three");
    held.holds("change");
    on.stage.changes.push_now(PROJECT);
    held.is_asked().await;
    let theirs = commit_at(&on.work, ("d.txt", "four"), LATER);
    held.lets_go();
    on.stage.home.background.settled().await;
    assert_eq!(on.there(BRANCH), left);
    // Theirs is found by the next look.
    on.stage.changes.push_now(PROJECT);
    on.stage.home.background.settled().await;
    assert_eq!(on.there(BRANCH), left);
    assert_eq!(head(&on.work, "HEAD"), theirs);
    let held = "SELECT payload ->> '$.head' FROM record_events WHERE type = 'folder.held_for_ship'";
    assert_eq!(on.stage.column::<String>(held), [theirs]);
}

#[tokio::test]
async fn a_turn_a_crash_left_open_ended_with_the_last_thing_it_did() {
    // What it did last, by a line of its own; a line it had after the launch isn't one of the turn's.
    for (last, goes) in [
        (None, false),
        (Some("08:29:00"), true),
        (Some("08:50:00"), false),
    ] {
        let (on, _) = Pushed::left().await;
        on.stage.run(
            "UPDATE turn_deliveries SET state = 'interruption_uncertain', error_class = 'runtime_restarted',
               ended_at = '2026-11-02T08:45:00.000Z'",
        );
        if let Some(at) = last {
            on.stage.run(&format!(
                "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, delivery_id, content, created_at)
                   VALUES ('{}', '{PROJECT}', '{}', 900, 'agent_message', '{}', '{{}}', '2026-11-02T{at}.000Z')",
                id("item", 900),
                id("thr", 1),
                id("turn", 1),
            ));
        }
        let made = commit_at(&on.work, ("d.txt", "four"), LATER);
        on.goes().await;
        assert_eq!(on.there() == made, goes, "{last:?}");
    }
}
