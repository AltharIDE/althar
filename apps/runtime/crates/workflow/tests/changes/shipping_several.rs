//! What a Ship says went up, and what it merges, where a task has several changes or its published commits were rewritten:
//! nothing is said shipped that stayed here, nothing merges on checks nobody read, and what the person pressed on is what goes.

use std::path::PathBuf;
use std::sync::Arc;

use althar_connectors::errors::Reason;
use althar_connectors::model::CheckState;
use althar_connectors::testing::{FakeFailure, FakeServiceOptions};
use althar_kit::errors::ShipRefusal;
use althar_rt_workflow::changes::ship::MergeHow;
use althar_rt_workflow::changes::ship::recovery::StuckAnswer;
use althar_rt_workflow::failed::Failed;

use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::push_left::{by_lead, turn};
use crate::pushing::head;
use crate::shipping::{OVER, RUNS, is_refused};
use crate::shipping_far::requires_on;
use crate::stage::{DEVICE, TASK, check, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

pub const LANES: &str = "althar/lanes";
pub const DETAIL: &str =
    "SELECT payload ->> '$.detail' FROM attention_requests WHERE kind = 'stuck' AND state = 'open'";
/// Each folder, and whether its work waits for Ship.
pub const WAITS: &str = "SELECT name || ' ' || (held_at IS NOT NULL) FROM folders ORDER BY id";
const NEXT: &str =
    "SELECT parameters ->> '$.ships.nextHeads' FROM runs ORDER BY rowid DESC LIMIT 1";
const LATER: &str = "2026-11-02T08:00:01.000Z";

/// The pull request of the second change, #3, is at its branch on the host.
pub fn lanes_third(options: &mut FakeServiceOptions) {
    let kept = options.push_url.clone().unwrap();
    let remote = kept(&["meridian".to_owned(), "api".to_owned()]);
    let others = options.head_of.clone().unwrap();
    options.head_of = Some(Arc::new(move |number| match number {
        3 => Some(head(remote.as_ref(), LANES)),
        number => others(number),
    }));
}

pub fn last_of(folder: &std::path::Path, branch: &str) -> String {
    git(folder, &["log", "-1", "--format=%s", branch])
}

impl Ready {
    /// A task of two changes in one repository: its first, whose pull request is open, and lanes, with a commit: stacked on the
    /// first, or cut from main.
    pub async fn of_two(on: Ready, stacked: bool) -> (Self, PathBuf) {
        let lanes = on.root.path().join("lanes");
        let from = if stacked { BRANCH } else { "main" };
        let path = lanes.to_str().unwrap();
        git(
            &on.work,
            &["worktree", "add", "-q", "-b", LANES, path, from],
        );
        commit(&lanes, "lanes.txt", "taller");
        let toward = if stacked {
            format!("'{BRANCH}'")
        } else {
            "NULL".to_owned()
        };
        on.stage.run(&format!(
            "UPDATE folders SET name = 'retry';
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at, name, toward)
               VALUES ('{folder}', '{PROJECT}', '{TASK}', '{binding}', '{DEVICE}', 'write', '{path}', '{from}', '{base}', '{LANES}', 'ready', '{LATER}', '{LATER}', 'lanes', {toward})",
            folder = id("ws", 2),
            binding = id("repo", 1),
            base = head(&on.work, from),
        ));
        (on, lanes)
    }

    fn pushes_to_branch(&self, branch: &str) {
        let theirs = self.root.path().join("theirs");
        let clone = ["clone", "-q", "-b", branch, "remote.git", "theirs"];
        git(self.root.path(), &clone);
        commit(&theirs, "f.txt", "theirs");
        git(&theirs, &["push", "-q", "origin", branch]);
    }

    /// Main went on, and `folder` has it merged in.
    fn brings_main(&self, folder: &std::path::Path) {
        self.pushes_to_branch("main");
        let fetch = [
            "fetch",
            "-q",
            self.remote.to_str().unwrap(),
            "main:refs/remotes/origin/main",
        ];
        git(folder, &fetch);
        git(folder, &["merge", "-q", "--no-edit", "origin/main"]);
    }

    fn passes(&self, number: u64) {
        let passed = [check(CheckState::Passed)];
        self.stage.host.set_checks(number, &passed);
    }

    /// What the second change's branch on the host ends with, by its words: a commit credited as it is pushed is another.
    pub fn lanes_there(&self) -> String {
        last_of(&self.remote, LANES)
    }

    pub fn says(&self, said: &str) -> bool {
        self.lines().iter().any(|line| line == said)
    }

    pub fn numbers(&self) -> Vec<u64> {
        let merged = self.stage.merges().into_iter();
        merged.map(|(number, _)| number).collect()
    }

    async fn merge_now(&self, number: Option<u64>, head: &str) -> Result<(), Failed> {
        let url = number.map(|number| self.stage.host.change_of(number).unwrap().url);
        let at = (head.to_owned(), url);
        let changes = &self.stage.changes;
        let merged = changes
            .merge_waiting(person(), TASK.to_owned(), MergeHow::Now, at)
            .await;
        self.stage.home.background.settled().await;
        merged
    }
}

#[tokio::test]
async fn a_rewritten_branch_stops_it_with_its_hold_kept_until_the_person_replaces_what_is_there() {
    let on = Ready::held().await;
    let was = on.there(BRANCH);
    git(&on.work, &["reset", "-q", "--soft", "main"]);
    git(&on.work, &["commit", "-q", "-m", "All of it at once"]);
    on.ship("merge").await.unwrap();
    let why = "Nothing went up: PR #2 has commits this branch no longer does, as after an amend or a rebase. Have the lead bring them in, then ship again.";
    assert_eq!(on.stage.column::<String>(DETAIL), [why]);
    assert_eq!(on.there(BRANCH), was);
    assert_eq!(on.stage.column::<String>(HELD), ["1"]);
    assert_eq!(on.times(), 0);
    // Replaced, it goes on as it was pressed.
    let now = head(&on.work, "HEAD");
    let changes = &on.stage.changes;
    let replaced = changes.replace(person(), TASK.to_owned(), (now.clone(), was), None);
    replaced.await.unwrap();
    on.stage.home.background.settled().await;
    let again = althar_record::fields! { "kind" => "retry", "agentId" => "codex" };
    on.answers(StuckAnswer::Retry(again)).await.unwrap();
    assert_eq!(on.there(BRANCH), now);
    assert_eq!(on.times(), 1, "{:?}", on.lines());
    assert_eq!(on.stage.column::<String>(HELD), ["0"]);
}

const HELD: &str = "SELECT CAST(held_at IS NOT NULL AS TEXT) FROM folders ORDER BY id";

/// A Ship as far as `far` that a rewritten branch stopped, its lead having mended that since: brought the published commits in
/// by a merge, or done its work again on them. With what was published, and the branch's head.
async fn mended(merges: bool, far: &str) -> (Ready, String, String) {
    let on = Ready::held().await;
    let was = on.there(BRANCH);
    git(&on.work, &["reset", "-q", "--soft", "main"]);
    git(&on.work, &["commit", "-q", "-m", "All of it at once"]);
    on.ship(far).await.unwrap();
    assert_eq!(on.stage.column::<String>(DETAIL).len(), 1);
    if merges {
        git(&on.work, &["merge", "-q", "--no-edit", &was]);
    } else {
        git(&on.work, &["reset", "-q", "--hard", &was]);
        on.commits("c.txt", "three, again");
    }
    let now = head(&on.work, "HEAD");
    assert_ne!(now, was);
    (on, was, now)
}

const SHIPS: &str = "SELECT state FROM runs WHERE plan_id IS NULL AND json_type(parameters, '$.ships') = 'object' ORDER BY rowid";
const OPEN: &str = "SELECT state FROM attention_requests WHERE state = 'open'";

pub fn again() -> StuckAnswer {
    StuckAnswer::Retry(althar_record::fields! { "kind" => "retry", "agentId" => "codex" })
}

#[tokio::test]
async fn once_its_lead_mended_the_branch_it_goes_up_tried_again_or_a_fresh_ship_takes_its_place() {
    for merges in [true, false] {
        let (on, _, now) = mended(merges, "merge").await;
        on.answers(again()).await.unwrap();
        assert_eq!(on.there(BRANCH), now);
        assert_eq!(on.stage.column::<String>(SHIPS), ["succeeded"]);
        assert_eq!(on.times(), 1, "{:?}", on.lines());

        let (on, _, now) = mended(merges, "push").await;
        on.ship("merge").await.unwrap();
        assert_eq!(on.there(BRANCH), now);
        assert_eq!(on.stage.column::<String>(SHIPS), ["cancelled", "succeeded"]);
        assert!(on.stage.column::<String>(OPEN).is_empty());
        assert_eq!(on.stage.column::<String>(HELD), ["0"]);
        assert_eq!(on.times(), 1);
    }
}

#[tokio::test]
async fn sent_by_its_lead_itself_a_fresh_ship_has_nothing_and_trying_again_ends_it() {
    let (on, _, now) = mended(false, "push").await;
    let to = on.remote.to_str().unwrap();
    git(&on.work, &["push", "-q", to, &format!("HEAD:{BRANCH}")]);
    on.stage.look().await;
    on.stage
        .run("UPDATE repository_changes SET head_commit = (SELECT snapshot ->> '$.headSha' FROM external_links WHERE url = pull_request_url)");
    on.stage.run("UPDATE folders SET held_at = NULL");
    let nothing = on.ship("push").await.unwrap_err();
    assert!(is_refused(nothing, ShipRefusal::Nothing));
    on.answers(again()).await.unwrap();
    assert_eq!(on.stage.column::<String>(SHIPS), ["succeeded"]);
    assert_eq!(on.there(BRANCH), now);
}

#[tokio::test]
async fn what_can_still_go_goes_tried_again_and_nothing_after_it() {
    let on = Ready::held().await;
    let pressed = head(&on.work, "HEAD");
    let no = FakeFailure::default();
    on.stage
        .host
        .fail_next("change", Reason::Unreachable, no.clone());
    on.stage
        .host
        .fail_next("repository", Reason::Unreachable, no);
    on.ship("push").await.unwrap();
    assert_eq!(on.stage.column::<String>(OPEN), ["open"]);
    on.commits("d.txt", "four");
    on.answers(again()).await.unwrap();
    assert_eq!(on.there(BRANCH), pressed);
    assert_eq!(on.stage.column::<String>(HELD), ["1"]);
}

#[tokio::test]
async fn amended_once_more_it_stays_refused_and_nothing_goes_up() {
    let (on, was, _) = mended(true, "push").await;
    git(&on.work, &["reset", "-q", "--soft", "main"]);
    git(&on.work, &["commit", "-q", "-m", "At once, again"]);
    on.answers(again()).await.unwrap();
    on.ship("push").await.unwrap();
    assert_eq!(on.stage.column::<String>(SHIPS), ["cancelled", "running"]);
    assert_eq!(on.stage.column::<String>(OPEN), ["open"]);
    assert_eq!(on.there(BRANCH), was);
    assert_eq!(on.stage.column::<String>(HELD), ["1"]);
}

#[tokio::test]
async fn merge_now_of_a_rewritten_branch_merges_nothing() {
    let on = Ready::held().await;
    let was = on.there(BRANCH);
    git(&on.work, &["reset", "-q", "--soft", "main"]);
    git(&on.work, &["commit", "-q", "-m", "All of it at once"]);
    let refused = on.merge_now(None, &was).await.unwrap_err();
    assert!(
        matches!(&refused, Failed::Refused(why) if why.starts_with("Nothing went up: PR #2 has commits")),
        "{refused:?}"
    );
    assert_eq!(on.times(), 0);
    assert_eq!(on.stage.column::<String>(HELD), ["1"]);
}

#[tokio::test]
async fn one_whose_pull_request_isn_t_followed_any_more_stops_and_says_so() {
    let on = Ready::held().await;
    let was = on.there(BRANCH);
    on.stage.run("UPDATE external_links SET listening = 0");
    on.ship("push").await.unwrap();
    let why = "Nothing went up: the task doesn’t follow PR #2 any more. Attach it again, then ship again.";
    assert_eq!(on.stage.column::<String>(DETAIL), [why]);
    assert_eq!(on.there(BRANCH), was);
    assert_eq!(on.stage.column::<String>(HELD), ["1"]);
}

#[tokio::test]
async fn one_moved_onto_a_fresh_branch_ships_its_next_and_leaves_the_old_one_as_it_was() {
    let on = Ready::held().await;
    let was = on.there(BRANCH);
    // As its lead has it work toward another branch: its commits picked onto a fresh one, and its pull request let go of.
    let fresh = format!("{BRANCH}-2");
    let release = "release/0.8.0";
    git(
        &on.work,
        &["push", "-q", "origin", &format!("main:{release}")],
    );
    let base = head(&on.work, "main");
    let range = format!("{base}..{BRANCH}");
    git(&on.work, &["checkout", "-q", "-b", &fresh, &base]);
    git(
        &on.work,
        &["commit", "-q", "--allow-empty", "-m", "the release"],
    );
    let base = head(&on.work, "HEAD");
    git(
        &on.work,
        &["push", "-q", "origin", &format!("HEAD:{release}")],
    );
    git(&on.work, &["cherry-pick", &range]);
    on.stage.run(&format!(
        "UPDATE external_links SET listening = 0;
         UPDATE folders SET branch = '{fresh}', toward = '{release}', base_commit = '{base}' WHERE access = 'write'"
    ));

    on.ship("push").await.unwrap();
    assert_eq!(on.stage.column::<String>(DETAIL), [""; 0]);
    let opened = on.opened();
    let opened = opened.iter().map(|one| (&*one.source, &*one.target));
    let both = [(BRANCH, "main"), (&*fresh, release)];
    assert_eq!(opened.collect::<Vec<_>>(), both);
    assert_eq!(on.there(BRANCH), was);
    assert!(last_of(&on.remote, &fresh).starts_with("three "));
    assert_eq!(on.stage.column::<String>(HELD), ["0"]);
}

#[tokio::test]
async fn a_stack_merges_once_each_of_it_passes_its_own_checks_and_none_of_it_past_what_was_shipped()
{
    let stacked = async || {
        let on = requires_on(lanes_third).await;
        let (on, lanes) = Ready::of_two(on, true).await;
        on.ships(Some("lanes"), crate::shipping::route("push"))
            .await
            .unwrap();
        on.stage.later(5).await;
        assert_eq!(on.opened().len(), 2, "{:?}", on.stage.lines());
        commit(&lanes, "lanes.txt", "taller still");
        on.holds();
        on.passes(3);
        on.ships(Some("lanes"), crate::shipping::route("merge"))
            .await
            .unwrap();
        on.waits().await;
        assert_eq!(on.times(), 0, "{:?}", on.lines());
        assert!(on.says(crate::shipping_far::WAITS), "{:?}", on.lines());
        on
    };
    let on = stacked().await;
    on.passes(2);
    on.waits().await;
    assert_eq!(on.numbers(), [2, 3], "{:?}", on.lines());

    let on = stacked().await;
    // Run again once by Althar, it fails again.
    for state in [CheckState::Failed, CheckState::Running, CheckState::Failed] {
        on.stage.host.set_checks(2, &[check(state)]);
        on.waits().await;
    }
    assert_eq!(on.times(), 0);
    let said = "Not merged: test failed on PR #2, so it stays ready for review.";
    assert!(on.says(said), "{:?}", on.lines());

    // Someone pushed to the one beneath as it waited.
    let on = stacked().await;
    on.pushes_to_branch(BRANCH);
    on.stage.look().await;
    on.passes(2);
    on.waits().await;
    assert_eq!(on.times(), 0);
    let lines = on.lines();
    let said = |line: &String| line.starts_with("Shipped, but not merged: ");
    assert!(lines.iter().any(said), "{lines:?}");
}

#[tokio::test]
async fn what_only_brings_the_base_in_merges_once_its_checks_run_again() {
    let on = requires_on(|_| {}).await;
    on.ship("push").await.unwrap();
    on.passes(2);
    on.brings_main(&on.work);
    on.holds();
    on.stage.host.set_checks(2, &[check(CheckState::Running)]);
    on.ship("merge").await.unwrap();
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(on.times(), 0, "{:?}", on.lines());
    on.passes(2);
    on.waits().await;
    assert_eq!(on.times(), 1);
}

#[tokio::test]
async fn what_only_brings_the_base_in_goes_beside_one_with_nothing_waiting() {
    let on = Ready::hosted(lanes_third).await.with_plan("");
    on.open().await.unwrap();
    let (on, lanes) = Ready::of_two(on, false).await;
    on.ship("push").await.unwrap();
    on.stage.later(5).await;
    assert_eq!(on.opened().len(), 2, "{:?}", on.stage.lines());
    let was = on.there(BRANCH);
    on.brings_main(&lanes);
    on.holds();
    on.ship("push").await.unwrap();
    assert_eq!(on.there(LANES), head(&lanes, "HEAD"));
    assert_eq!(on.there(BRANCH), was);
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    assert_eq!(on.stage.column::<String>(WAITS), ["retry 0", "lanes 0"]);
}

#[tokio::test]
async fn merge_now_of_one_sends_and_merges_that_one_alone() {
    let on = Ready::hosted(lanes_third).await.with_plan("");
    on.open().await.unwrap();
    let (on, lanes) = Ready::of_two(on, false).await;
    on.ship("push").await.unwrap();
    on.stage.later(5).await;
    let (first, seen) = (on.there(BRANCH), on.there(LANES));
    on.commits("c.txt", "three");
    commit(&lanes, "lanes.txt", "taller still");
    on.holds();
    on.merge_now(Some(3), &seen).await.unwrap();
    assert_eq!(on.numbers(), [3]);
    assert_eq!(on.there(LANES), head(&lanes, "HEAD"));
    assert_eq!(on.there(BRANCH), first);
    assert_eq!(on.stage.column::<String>(WAITS), ["retry 1", "lanes 0"]);
}

/// Two changes, each with its pull request open, its lead's turn over.
pub async fn both_open() -> (Ready, PathBuf) {
    let on = Ready::hosted(lanes_third).await.with_plan("");
    on.open().await.unwrap();
    let (on, lanes) = Ready::of_two(on, false).await;
    on.ship("push").await.unwrap();
    on.stage.later(5).await;
    assert_eq!(on.opened().len(), 2, "{:?}", on.stage.lines());
    turn(&on.stage);
    (on, lanes)
}

#[tokio::test]
async fn one_the_person_pushed_themselves_lets_go_of_its_own_hold_and_no_other() {
    let (on, lanes) = both_open().await;
    let was = on.there(LANES);
    by_lead(&on.work, "c.txt", "three");
    by_lead(&lanes, "lanes.txt", "taller still");
    on.holds();
    git(
        &on.work,
        &["push", "-q", on.remote.to_str().unwrap(), BRANCH],
    );
    on.stage.look().await;
    for _ in 0..2 {
        on.stage.changes.push_now(PROJECT);
        on.stage.home.background.settled().await;
        assert_eq!(on.stage.column::<String>(WAITS), ["retry 0", "lanes 1"]);
        assert_eq!(on.there(LANES), was);
    }
}

#[tokio::test]
async fn while_the_ship_of_one_is_stuck_the_other_merges_at_what_the_person_saw() {
    let (on, lanes) = both_open().await;
    let seen = on.there(LANES);
    on.commits("c.txt", "three");
    git(&on.work, &["reset", "-q", "--soft", "main"]);
    git(&on.work, &["commit", "-q", "-m", "All of it at once"]);
    on.stage
        .run("UPDATE folders SET held_at = '2026-11-02T09:00:00.000Z' WHERE name = 'retry'");
    on.ship("push").await.unwrap();
    assert_eq!(on.stage.column::<String>(DETAIL).len(), 1);
    by_lead(&lanes, "lanes.txt", "taller still");
    on.passes(3);
    for _ in 0..2 {
        // What its lead left can't go up while the Ship publishes: the person's press merges without it.
        on.stage.merge_at(&seen, 3, false).await.unwrap();
        assert_eq!(on.numbers(), [3]);
        assert_eq!(on.there(LANES), seen);
    }
}

/// Two changes to ship, the first at its merge stop as the second waits for its turn: its folder, and what it was at.
async fn queued() -> (Ready, PathBuf, String) {
    let on = requires_on(lanes_third).await;
    let (on, lanes) = Ready::of_two(on, false).await;
    on.holds();
    on.ship("merge").await.unwrap();
    assert!(on.says(crate::shipping_far::WAITS), "{:?}", on.lines());
    let pressed = head(&lanes, "HEAD");
    let next = on.stage.one::<String>(NEXT);
    assert_eq!(next, format!(r#"{{"{}":"{pressed}"}}"#, id("ws", 2)));
    let pressed = last_of(&lanes, "HEAD");
    (on, lanes, pressed)
}

#[tokio::test]
async fn each_ships_at_what_it_was_as_the_person_pressed_and_what_came_after_waits() {
    let (on, lanes, pressed) = queued().await;
    commit(&lanes, "lanes.txt", "taller still");
    on.passes(2);
    on.waits().await;
    on.stage.later(5).await;
    assert_eq!(on.lanes_there(), pressed, "{:?}", on.stage.lines());
    assert_eq!(on.stage.column::<String>(WAITS), ["retry 0", "lanes 1"]);
}

#[tokio::test]
async fn stopped_between_one_and_the_next_the_next_ships_at_the_launch_and_given_up_it_is_said() {
    let between = async || {
        let (on, lanes, pressed) = queued().await;
        // As it was between the end of the first's Ship and the start of the next's.
        on.stage.run(
            "UPDATE runs SET state = 'succeeded' WHERE state = 'running';
             UPDATE node_attempts SET state = 'succeeded' WHERE state = 'running'",
        );
        (on, lanes, pressed)
    };
    let (mut on, _, pressed) = between().await;
    on.restarts(false).await;
    on.stage.later(5).await;
    assert_eq!(on.lanes_there(), pressed, "{:?}", on.stage.lines());

    let (mut on, _, _) = between().await;
    // The task never rests: its lead waits for a place to go on in, and none comes free.
    on.stage.one_place_taken();
    on.stage
        .run("UPDATE threads SET waits_for_place = '2026-11-02T09:00:00.000Z' WHERE kind = 'task'");
    on.restarts(false).await;
    for _ in 0..260 {
        on.stage.later(1).await;
    }
    let said = "Not shipped: lanes. The task was still at work. Ship it once that is done.";
    assert!(on.says(said), "{:?}", on.lines());
    assert_eq!(on.stage.column::<Option<String>>(NEXT), [None]);
}
