//! What follows a lead's turn as it ends, once the lead is done: the checks it was to fix, what it committed, and what it did
//! with git.

use std::path::Path;
use std::time::Duration;

use althar_connectors::testing::FakePullRequest;
use althar_rt_store::ActError;
use althar_rt_store::follow_ups::{End, SessionEnd, TurnEnd};
use althar_rt_workflow::changes::lead::Idle;

use crate::listening::failing;
use crate::merged::id;
use crate::opening::{BRANCH, NEXT, Ready};
use crate::push_left::{by_lead, turn};
use crate::pushing::{Pushed, head};
use crate::stage::Stage;
use crate::support::home::PROJECT;
use crate::waiting::git;

const UP: &str = "Pushed 1 commit to PR #1 as the lead's turn ended.";
const HELD: &str = "SELECT payload ->> '$.why' FROM observations WHERE kind = 'push_held'";
const HANDED: &str = "SELECT payload ->> '$.why' FROM observations WHERE kind = 'checks_handed'";
const CHANGES: &str =
    "SELECT coalesce(name, '-') || ' ' || branch || ' ' || state FROM folders ORDER BY rowid";
const LISTENED: &str = "SELECT key || ' ' || listening FROM external_links ORDER BY key";

pub fn turn_ended(state: &str) -> End {
    End::TurnEnded(TurnEnd {
        thread_id: id("thr", 1),
        turn_id: id("turn", 1),
        state: state.to_owned(),
        compacting: false,
        error_class: None,
        failure: None,
        stop_reason: None,
        stopped_by: None,
        refused: None,
    })
}

pub fn session_lost() -> End {
    End::SessionEnded(SessionEnd {
        thread_id: id("thr", 1),
        session_id: id("sess", 1),
        state: "lost".to_owned(),
        reason: None,
        stopped_by: None,
    })
}

/// Time goes by until all that follows from an end is over.
pub async fn over(stage: &Stage) {
    let settled = stage.home.background.settled();
    tokio::pin!(settled);
    loop {
        tokio::select! {
            () = &mut settled => return,
            () = tokio::time::sleep(Duration::from_millis(20)) => {
                stage.home.clock.advance(Duration::from_millis(500)).await;
            }
        }
    }
}

pub async fn ends(stage: &Stage, end: &End) {
    stage.follow_ups.unowed(end);
    over(stage).await;
}

pub async fn turn_ends(stage: &Stage) {
    ends(stage, &turn_ended("completed")).await;
}

pub fn switch(work: &Path, args: &[&str]) {
    let mut all = vec!["switch", "-q"];
    all.extend(args);
    git(work, &all);
}

fn titled(stage: &Stage, begins: &str) -> Vec<String> {
    let lines = stage.lines().into_iter();
    lines.filter(|line| line.starts_with(begins)).collect()
}

#[tokio::test]
async fn a_branch_its_lead_switched_to_is_a_change_of_its_own_and_the_one_it_left_waits() {
    let on = Ready::new().await;
    let base = head(&on.work, "main");
    switch(&on.work, &["-c", "retry-twice"]);
    on.commits("c.txt", "three");
    turn_ends(&on.stage).await;
    let changed = [
        format!("- {BRANCH} away"),
        "retry-twice retry-twice ready".to_owned(),
    ];
    assert_eq!(on.stage.column::<String>(CHANGES), changed);
    let its = "SELECT base_commit FROM folders WHERE name = 'retry-twice'";
    assert_eq!(on.stage.one::<String>(its), base);
    let said = ["New change · retry-twice, on retry-twice."];
    assert_eq!(titled(&on.stage, "New change"), said);
    // Said and made once, however often its turns end there.
    turn_ends(&on.stage).await;
    assert_eq!(on.stage.column::<String>(CHANGES), changed);
    // Back on the first, that one takes its folder back, and nothing new is made.
    switch(&on.work, &[BRANCH]);
    turn_ends(&on.stage).await;
    let back = [
        format!("- {BRANCH} ready"),
        "retry-twice retry-twice away".to_owned(),
    ];
    assert_eq!(on.stage.column::<String>(CHANGES), back);
    assert_eq!(titled(&on.stage, "New change"), said);
}

#[tokio::test]
async fn a_branch_althar_itself_moved_to_as_a_stop_came_is_no_change_of_its_lead_s() {
    let on = Ready::merged_with(&[("c.txt", "three")]).await;
    on.cut_short();
    turn_ends(&on.stage).await;
    on.is_on(NEXT);
    let one = [format!("- {NEXT} ready")];
    assert_eq!(on.stage.column::<String>(CHANGES), one);
    assert!(titled(&on.stage, "New change").is_empty());
}

#[tokio::test]
async fn a_folder_left_on_no_branch_or_on_main_is_said_once_and_makes_no_change() {
    let mut on = Ready::new().await;
    let before = on.stage.column::<String>(CHANGES);
    switch(&on.work, &["--detach"]);
    turn_ends(&on.stage).await;
    let none =
        format!("The folder of {BRANCH} is on no branch: its lead puts it back on {BRANCH}.");
    assert_eq!(titled(&on.stage, "The folder"), std::slice::from_ref(&none));
    on.stage.starts_again().await;
    turn_ends(&on.stage).await;
    assert_eq!(titled(&on.stage, "The folder"), std::slice::from_ref(&none));
    switch(&on.work, &["main"]);
    turn_ends(&on.stage).await;
    let main = format!(
        "The folder of {BRANCH} is on main, the branch its change works toward: its lead puts it back on {BRANCH}."
    );
    assert_eq!(titled(&on.stage, "The folder"), [none, main]);
    assert_eq!(on.stage.column::<String>(CHANGES), before);
}

fn from_its_branch(target: &str) -> FakePullRequest {
    FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Round up".to_owned(),
        author: "you".to_owned(),
        source: Some(BRANCH.to_owned()),
        target: Some(target.to_owned()),
        ..FakePullRequest::default()
    }
}

#[tokio::test]
async fn a_pull_request_its_lead_opened_from_its_branch_is_the_task_s() {
    let on = Ready::new().await;
    on.commits("c.txt", "three");
    git(
        &on.work,
        &["push", "-q", on.remote.to_str().unwrap(), BRANCH],
    );
    on.stage.host.add_pull_request(from_its_branch("main"));
    turn_ends(&on.stage).await;
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1"]);
    // Althar took it: nobody asked for it.
    let by = "SELECT a.kind FROM record_events e JOIN actors a ON a.id = e.actor_id WHERE e.type = 'external_link.change_attached'";
    assert_eq!(on.stage.one::<String>(by), "system");
}

#[tokio::test]
async fn one_from_its_branch_into_another_is_named_and_left() {
    let on = Ready::new().await;
    git(
        &on.work,
        &["push", "-q", on.remote.to_str().unwrap(), BRANCH],
    );
    on.stage.host.add_pull_request(from_its_branch("release"));
    for _ in 0..2 {
        turn_ends(&on.stage).await;
    }
    assert!(on.stage.column::<String>(LISTENED).is_empty());
    let said = format!(
        "PR #2, from {BRANCH} into release, isn't taken as its change's: attach it if it is."
    );
    assert_eq!(titled(&on.stage, "PR #2"), [said]);
}

/// A pull request with a commit its lead made in its turn, which hasn't gone up.
async fn committed() -> (Pushed, String) {
    let on = Pushed::new().await;
    on.stage.look().await;
    turn(&on.stage);
    let left = by_lead(&on.work, "c.txt", "three");
    (on, left)
}

#[tokio::test]
async fn what_it_committed_goes_up_as_its_turn_ends_and_once() {
    let (on, left) = committed().await;
    for _ in 0..2 {
        turn_ends(&on.stage).await;
        assert_eq!(on.there(), left);
        assert_eq!(titled(&on.stage, UP).len(), 1);
    }
}

#[tokio::test]
async fn at_work_still_long_after_its_turn_what_it_committed_waits_for_the_person() {
    let (on, _) = committed().await;
    *on.stage.lead.idle.lock().unwrap() = Idle::Late;
    turn_ends(&on.stage).await;
    assert_eq!(on.there(), on.first);
    let why = ["The lead was still at work after its turn"];
    assert_eq!(on.stage.column::<String>(HELD), why);
}

#[tokio::test]
async fn what_a_turn_the_person_s_words_began_committed_is_held_for_ship() {
    let (on, _) = committed().await;
    on.stage.run(&format!(
        "UPDATE turn_deliveries SET heads = json_object((SELECT id FROM folders), '{}')",
        on.first
    ));
    turn_ends(&on.stage).await;
    assert_eq!(on.there(), on.first);
    let held = "SELECT held_at IS NOT NULL FROM folders";
    assert!(on.stage.one::<bool>(held));
}

#[tokio::test]
async fn cut_short_as_it_waited_what_follows_is_done_at_the_next_launch() {
    let mut on = Pushed::new().await;
    on.stage.look().await;
    // Althar stops before anything follows from an end of this launch.
    on.stage.starts_listening().await;
    turn(&on.stage);
    let left = by_lead(&on.work, "c.txt", "three");
    let follow_ups = on.stage.follow_ups.clone();
    let owing = move |writing: &althar_record::Writing<'_>| {
        follow_ups
            .owe(writing, PROJECT, turn_ended("completed"))
            .map(drop)
            .map_err(ActError::from)
    };
    on.stage.home.ledger.write(None, owing).await.unwrap();
    // The launch's own look is kept from it, so only what was owed sends it.
    on.stage.run("UPDATE external_links SET listening = 0");
    on.stage.starts_listening().await;
    assert_eq!(on.there(), on.first);
    on.stage.run("UPDATE external_links SET listening = 1");
    on.stage.follow_ups.resume().await;
    over(&on.stage).await;
    assert_eq!(on.there(), left);
}

/// Its lead was told its checks failed, and what told it so was in a turn.
async fn told() -> Stage {
    let stage = Stage::new().await;
    failing(&stage).await;
    // It was told after Althar ran them again.
    stage.later(1).await;
    stage.looks(2).await;
    assert_eq!(stage.told().len(), 1);
    stage
}

/// All that waits on its thread was in a turn that ended.
pub fn taken(stage: &Stage) {
    turn(stage);
    stage.run(&format!(
        "INSERT INTO turn_delivery_inputs (project_id, delivery_id, user_input_id, position)
           SELECT project_id, '{}', id, row_number() OVER (ORDER BY rowid) FROM user_inputs WHERE state = 'queued';
         UPDATE user_inputs SET state = 'delivered' WHERE state = 'queued'",
        id("turn", 1)
    ));
}

#[tokio::test]
async fn checks_it_did_nothing_with_are_asked_about_once_and_then_are_the_person_s() {
    let stage = told().await;
    taken(&stage);
    turn_ends(&stage).await;
    let asked = stage.told();
    assert_eq!(asked.len(), 1);
    let begins =
        "Your turn ended, but the checks on PR #1 still fail (test), and you haven't pushed a fix";
    assert!(asked[0].0.starts_with(begins), "{asked:?}");
    assert!(stage.column::<String>(HANDED).is_empty());
    // What asked it waits still for its next turn.
    turn_ends(&stage).await;
    assert!(stage.column::<String>(HANDED).is_empty());
    stage.run("UPDATE user_inputs SET state = 'delivered'");
    turn_ends(&stage).await;
    assert!(stage.told().is_empty());
    let why = stage.column::<String>(HANDED);
    assert_eq!(why.len(), 1);
    assert!(
        why[0].ends_with("and the lead stopped. Tell it what to do."),
        "{why:?}"
    );
    assert!(stage.lines().contains(&why[0]));
}

#[tokio::test]
async fn a_turn_the_person_interrupted_or_one_that_never_had_them_asks_nothing() {
    let stage = told().await;
    turn_ends(&stage).await;
    taken(&stage);
    ends(&stage, &turn_ended("interrupted")).await;
    assert!(stage.told().is_empty());
    assert!(stage.column::<String>(HANDED).is_empty());
}

#[tokio::test]
async fn gone_before_it_dealt_with_them_it_is_started_again_or_they_are_the_person_s() {
    for starts in [true, false] {
        let stage = told().await;
        *stage.lead.running.lock().unwrap() = false;
        *stage.lead.starts.lock().unwrap() = starts;
        ends(&stage, &session_lost()).await;
        assert_eq!(stage.told().len(), 1);
        let handed = stage.column::<String>(HANDED);
        assert_eq!(handed.is_empty(), starts);
        // The person's now, no lead started later for something else takes them up.
        let waits = "SELECT count(*) FROM user_inputs i JOIN observations o ON o.payload ->> '$.inputId' = i.id
            WHERE o.kind = 'checks_sent' AND i.state = 'queued'";
        assert_eq!(stage.one::<i64>(waits), i64::from(starts));
    }
}
