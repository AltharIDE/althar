//! What comes of a merge a lead made, once Althar pushed it: its checks waited for, those that fail its lead's to fix within the
//! round, and the round over whatever becomes of the pull request.

use althar_connectors::model::ChecksOverall;

use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::resolving::{asked_once, done, notice, rounds};
use crate::stage::TASK;
use crate::waiting::{commit, git};

/// The checks take longer to show they run again than Althar waits for.
const SHOWS: u64 = 200;

/// A round whose merge went up, waiting for its checks.
async fn pushed() -> Ready {
    let on = asked_once().await;
    on.takes_main_in();
    done(&on.stage).await;
    assert_eq!(rounds(&on.stage), ["checking 1"]);
    on
}

impl Ready {
    /// The checks on where the branch is there stand so, and Althar looks.
    async fn checks(&self, state: ChecksOverall) {
        self.stage.host.checks_at(&self.up(), state);
        self.stage.look().await;
    }

    /// They fail, are run again once, and fail again.
    async fn checks_fail(&self) {
        self.checks(ChecksOverall::Failed).await;
        let ran = notice(&self.stage);
        assert_eq!(ran, "info: Running a failed check on PR #2 again.");
        assert!(self.stage.told().is_empty());
        self.stage.later(SHOWS).await;
        // The host says it runs for one reading, which a turn of listening meanwhile may have had or not.
        self.stage.look().await;
        self.checks(ChecksOverall::Failed).await;
    }
}

#[tokio::test]
async fn passed_or_none_after_a_while_it_is_ready_to_merge() {
    let on = pushed().await;
    on.checks(ChecksOverall::Running).await;
    assert_eq!(rounds(&on.stage), ["checking 1"]);
    on.checks(ChecksOverall::Passed).await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    let said = notice(&on.stage);
    assert_eq!(said, "info: The checks passed on PR #2. Ready to merge.");
    let on = pushed().await;
    on.stage.look().await;
    assert_eq!(rounds(&on.stage), ["checking 1"]);
    on.stage.later(125).await;
    on.stage.look().await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    let said = notice(&on.stage);
    let none = "info: No checks ran on what was pushed to PR #2. Ready to merge.";
    assert_eq!(said, none);
}

#[tokio::test]
async fn failed_twice_they_are_its_lead_s_to_fix_and_the_fix_goes_up_too() {
    let on = pushed().await;
    on.checks_fail().await;
    let told = on.stage.told();
    assert_eq!(told.len(), 1, "{told:?}");
    let begins = "Checks failed on the merge Althar pushed to PR #2: ci.";
    assert!(told[0].0.starts_with(begins), "{told:?}");
    assert_eq!(rounds(&on.stage), ["resolving 2"]);
    on.commits("c.txt", "fix");
    done(&on.stage).await;
    assert_eq!(on.up(), on.here());
    assert_eq!(rounds(&on.stage), ["checking 2"]);
    // Failed on the fix too, they are the person's, and no lead is woken for them again.
    on.checks_fail().await;
    let failed = "failed 2 The checks failed on it: ci.";
    assert_eq!(rounds(&on.stage), [failed]);
    on.stage.looks(2).await;
    assert!(on.stage.told().is_empty());
}

#[tokio::test]
async fn a_fix_not_made_or_not_alone_leaves_them_to_the_person() {
    let on = pushed().await;
    on.checks_fail().await;
    on.stage.told();
    done(&on.stage).await;
    let [round] = &rounds(&on.stage)[..] else {
        panic!("one round");
    };
    assert!(round.starts_with("failed 2 "), "{round}");
    assert!(on.stage.told().is_empty());
    let on = pushed().await;
    on.checks_fail().await;
    let was = on.up();
    on.commits("c.txt", "fix");
    on.commits("d.txt", "other work");
    done(&on.stage).await;
    assert_eq!(on.up(), was);
}

#[tokio::test]
async fn its_fix_cut_short_once_it_went_up_isn_t_pushed_or_asked_for_again() {
    let mut on = pushed().await;
    on.checks_fail().await;
    on.stage.told();
    on.commits("c.txt", "fix");
    on.stops_at("UPDATE ON conflict_resolutions");
    done(&on.stage).await;
    let went = on.up();
    assert_eq!(went, on.here());
    assert_eq!(rounds(&on.stage), ["resolving 2"]);
    on.goes_on();
    *on.stage.lead.running.lock().unwrap() = false;
    on.stage.starts_again().await;
    assert_eq!(rounds(&on.stage), ["checking 2"]);
    assert_eq!((on.up(), on.opened().len()), (went, 1));
    assert!(on.stage.told().is_empty());
}

#[tokio::test]
async fn more_committed_there_or_here_the_round_is_over_and_checks_go_as_ever() {
    // From elsewhere.
    let on = pushed().await;
    let other = on.root.path().join("other");
    git(&other, &["fetch", "-q", "origin"]);
    let theirs = format!("origin/{BRANCH}");
    git(&other, &["switch", "-q", "--detach", &theirs]);
    commit(&other, "e.txt", "from elsewhere");
    let onto = format!("HEAD:{BRANCH}");
    git(&other, &["push", "-q", "origin", &onto]);
    on.stage.look().await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    // By its lead here: what fails is told as failed checks are, not for the merge.
    let on = pushed().await;
    on.commits("c.txt", "more");
    on.checks(ChecksOverall::Failed).await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    let merge = |body: &str| body.starts_with("Checks failed on the merge");
    assert!(!on.stage.told().iter().any(|told| merge(&told.0)));
}

#[tokio::test]
async fn checks_it_may_not_read_are_the_person_s() {
    let on = pushed().await;
    assert!(on.hides_checks.set(on.stage.host.clone()).is_ok());
    on.stage.look().await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    let said: i64 = on.stage.one(
        "SELECT count(*) FROM thread_items WHERE content ->> '$.title' = 'Can''t read the checks on what was pushed to PR #2.'",
    );
    assert_eq!(said, 1);
}

#[tokio::test]
async fn main_gone_on_again_the_next_conflict_is_a_round_of_its_own() {
    let on = pushed().await;
    on.main_goes_on("theirs again");
    on.stage.later(125).await;
    assert_eq!(rounds(&on.stage), ["resolved 1", "resolving 1"]);
    assert_eq!(on.stage.told().len(), 1);
}

#[tokio::test]
async fn one_that_ended_as_a_launch_took_up_another_isn_t_ended_again() {
    let mut on = pushed().await;
    let (task, thread, round) = (id("task", 77), id("thr", 77), id("cres", 77));
    let copied = |table: &str, sets: &str, of: &str| {
        format!(
            "CREATE TEMP TABLE one AS SELECT * FROM {table} WHERE {of}; UPDATE one SET {sets};
             INSERT INTO {table} SELECT * FROM one; DROP TABLE one;"
        )
    };
    let its = format!("task_id = '{TASK}'");
    // Another task's, left resolving, is taken up first; as it ends, the person's stop has ended this one.
    on.stage.run(&[
        "UPDATE external_links SET listening = 0;".to_owned(),
        copied("tasks", &format!("id = '{task}', slug = 'another'"), &format!("id = '{TASK}'")),
        copied("threads", &format!("id = '{thread}', task_id = '{task}'"), &format!("{its} AND kind = 'task'")),
        copied(
            "conflict_resolutions",
            &format!("id = '{round}', task_id = '{task}', state = 'resolving', pushed_head = NULL, ended = NULL"),
            &its,
        ),
        format!(
            "CREATE TRIGGER stops AFTER UPDATE OF state ON conflict_resolutions WHEN NEW.id = '{round}' BEGIN
               UPDATE conflict_resolutions SET state = 'resolved', settled_at = updated_at, revision = revision + 1 WHERE {its};
             END;"
        ),
    ]
    .concat());
    let said = |on: &Ready| {
        on.stage.one::<i64>(&format!(
            "SELECT count(*) FROM thread_items i JOIN threads t ON t.id = i.thread_id WHERE t.{its}"
        ))
    };
    let revision = |on: &Ready| {
        on.stage.one::<i64>(&format!(
            "SELECT revision FROM conflict_resolutions WHERE {its}"
        ))
    };
    let (before, was) = (said(&on), revision(&on));
    *on.stage.lead.running.lock().unwrap() = false;
    on.stage.starts_again().await;
    let other = format!("SELECT state FROM conflict_resolutions WHERE id = '{round}'");
    assert_eq!(on.stage.one::<String>(&other), "failed");
    assert_eq!((said(&on), revision(&on)), (before, was + 1));
}
