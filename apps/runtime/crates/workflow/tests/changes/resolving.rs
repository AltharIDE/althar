//! A lead resolving its task's conflict on its own: asked once, looked at by its branch as it is done, and pushed only where what
//! is there is the merge it was asked for; each once, whatever stops Althar on the way.

use althar_rt_workflow::changes::lead_stopped::{Stopped, StoppedOf};

use crate::conflicting::opened;
use crate::ends::{ends, over, session_lost, taken, turn_ended};
use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::push_left::{AT, by_lead};
use crate::pushing::head;
use crate::stage::{Stage, TASK, person};
use crate::waiting::{commit, git};

const ROUNDS: &str =
    "SELECT state || ' ' || attempt || coalesce(' ' || failure, '') FROM conflict_resolutions
    ORDER BY created_at, rowid";
const NOTICES: &str = "SELECT (content ->> '$.severity') || ': ' || (content ->> '$.title') || coalesce(' ' || (content ->> '$.description'), '')
    FROM thread_items WHERE kind = 'notice' ORDER BY sequence";

pub fn rounds(stage: &Stage) -> Vec<String> {
    stage.column(ROUNDS)
}

/// The last thing the thread says.
pub fn notice(stage: &Stage) -> String {
    stage.one(NOTICES)
}

/// The turn a lead had on all it was told ends, after others it had.
pub async fn done(stage: &Stage) {
    stage.run("DELETE FROM turn_delivery_inputs; DELETE FROM turn_deliveries");
    taken(stage);
    ends(stage, &turn_ended("completed")).await;
}

impl Ready {
    /// What the pull request's branch is at on its host.
    pub fn up(&self) -> String {
        self.there(BRANCH)
    }

    pub fn here(&self) -> String {
        head(&self.work, "HEAD")
    }
}

/// A task whose pull request conflicts with main, its lead asked to resolve it.
pub async fn asked() -> Ready {
    let (on, says) = opened().await;
    says.conflicts(Some(true));
    on.main_goes_on("theirs");
    on.stage.look().await;
    on
}

/// The same, once.
pub async fn asked_once() -> Ready {
    let on = asked().await;
    let told = on.stage.told();
    assert_eq!(told.len(), 1, "{told:?}");
    on
}

#[tokio::test]
async fn it_is_asked_once_and_the_merge_it_makes_goes_up_once() {
    let on = asked().await;
    let main = git(&on.remote, &["rev-parse", "main"]);
    let told = on.stage.told();
    assert_eq!(told.len(), 1);
    let begins = "main has moved on, and PR #2 conflicts with it in b.txt. Bring the branch up to date: merge origin/main into it, which Althar has fetched,";
    assert!(told[0].0.starts_with(begins), "{told:?}");
    assert_eq!(
        notice(&on.stage),
        "info: PR #2 conflicts with main, in b.txt. The lead is resolving it."
    );
    let conflict = "SELECT conflicts -> '$[0]' ->> '$.target' FROM conflict_resolutions";
    assert_eq!(on.stage.one::<String>(conflict), main);
    // Looked at again while it is at it, nothing more is asked.
    on.stage.looks(2).await;
    on.sweep().await;
    assert!(on.stage.told().is_empty());
    assert_eq!(rounds(&on.stage), ["resolving 1"]);
    on.takes_main_in();
    done(&on.stage).await;
    assert_eq!(rounds(&on.stage), ["checking 1"]);
    assert_eq!(on.up(), on.here());
    let went = "SELECT count(*) FROM observations WHERE kind = 'pushed'";
    assert_eq!(on.stage.one::<i64>(went), 1);
    assert_eq!(
        notice(&on.stage),
        "info: The lead resolved the conflict with main, in b.txt, and pushed the merge to PR #2."
    );
    assert!(on.stage.told().is_empty());
}

#[tokio::test]
async fn cut_short_once_the_merge_went_up_the_next_launch_finds_it_there() {
    let mut on = asked_once().await;
    on.takes_main_in();
    // It went, and nothing after was kept.
    on.stops_at("UPDATE OF head_commit ON repository_changes");
    let before = on.stage.one::<i64>("SELECT count(*) FROM thread_items");
    // As a stop has it: what tells the person it couldn't go isn't kept either.
    on.stage.run(
        "CREATE TRIGGER stopped BEFORE UPDATE ON conflict_resolutions BEGIN SELECT RAISE(ABORT, 'stopped here'); END;",
    );
    done(&on.stage).await;
    assert_eq!(on.up(), on.here());
    assert_eq!(rounds(&on.stage), ["resolving 1"]);
    assert_eq!(
        on.stage.one::<i64>("SELECT count(*) FROM thread_items"),
        before
    );
    on.goes_on();
    on.stage.run("DROP TRIGGER stopped");
    let went = on.up();
    *on.stage.lead.running.lock().unwrap() = false;
    on.stage.starts_again().await;
    assert_eq!(rounds(&on.stage), ["checking 1"]);
    assert_eq!((on.up(), on.here()), (went.clone(), went));
    assert_eq!(on.opened().len(), 1);
    assert!(on.stage.told().is_empty());
}

#[tokio::test]
async fn not_resolved_it_is_asked_once_more_with_why_then_it_is_the_person_s() {
    let on = asked_once().await;
    done(&on.stage).await;
    let told = on.stage.told();
    assert_eq!(told.len(), 1);
    let begins = "The conflict isn't resolved yet: origin/main isn't merged into the branch. Try once more. main has moved on,";
    assert!(told[0].0.starts_with(begins), "{told:?}");
    assert_eq!(rounds(&on.stage), ["resolving 2"]);
    // Merged and not committed, it is only asked to commit it.
    let remote = on.remote.to_str().unwrap();
    git(&on.work, &["fetch", "-q", remote, "main"]);
    let merge = ["merge", "-q", "-X", "ours", "--no-commit", "FETCH_HEAD"];
    git(&on.work, &merge);
    done(&on.stage).await;
    let why = "The merge of origin/main isn't committed.";
    assert_eq!(rounds(&on.stage), [format!("failed 2 {why}")]);
    let couldnt = "warning: The lead couldn’t resolve the conflict with main, in b.txt.";
    assert_eq!(notice(&on.stage), format!("{couldnt} {why}"));
    // Nothing moved since: it isn't asked again.
    on.stage.look().await;
    on.sweep().await;
    assert!(on.stage.told().is_empty());
    // The person's Resolve now asks it all the same.
    git(&on.work, &["merge", "--abort"]);
    on.resolve_now().await;
    assert_eq!(on.stage.told().len(), 1);
}

#[tokio::test]
async fn markers_left_in_a_file_of_any_name_are_no_resolution() {
    let (on, says) = opened().await;
    // Windows takes no quotes in a name; git quotes one for its letters alone too.
    let name = if cfg!(windows) {
        "naïve.txt"
    } else {
        "naïve \"quoted\".txt"
    };
    commit(&on.work, name, "ours");
    git(
        &on.work,
        &["push", "-q", on.remote.to_str().unwrap(), BRANCH],
    );
    on.stage.look().await;
    on.main_goes_on("theirs");
    commit(&on.root.path().join("other"), name, "main's");
    git(
        &on.root.path().join("other"),
        &["push", "-q", "origin", "main"],
    );
    says.conflicts(Some(true));
    on.stage.look().await;
    let told = on.stage.told();
    assert!(told[0].0.contains(name), "{told:?}");
    on.takes_main_in();
    let left = "<<<<<<< HEAD\nours\n=======\nmain's\n>>>>>>> main\n";
    std::fs::write(on.work.join(name), left).unwrap();
    git(&on.work, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    let was = on.up();
    done(&on.stage).await;
    assert_eq!(on.up(), was);
    let told = on.stage.told();
    let why = format!("{name} still has conflict markers in it.");
    assert!(told[0].0.contains(&why), "{told:?}");
}

#[tokio::test]
async fn what_isn_t_the_merge_alone_or_was_asked_for_by_another_waits_for_the_person() {
    let not_pushed =
        "info: The lead resolved the conflict with main, in b.txt. Not pushed to PR #2.";
    // More than the one commit after it.
    let on = asked_once().await;
    let was = on.up();
    on.takes_main_in();
    on.commits("c.txt", "fix");
    on.commits("d.txt", "other work");
    done(&on.stage).await;
    assert_eq!((on.up(), notice(&on.stage)), (was, not_pushed.to_owned()));
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    // Something else was said to it meanwhile.
    let on = asked_once().await;
    let was = on.up();
    on.stage.run(&format!(
        "INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at)
           SELECT '{}', project_id, thread_id, sequence + 1, 'cmd_00000000000000000000000000000077', disposition, 'And this', author_actor_id, 'queued', accepted_at
             FROM user_inputs ORDER BY sequence DESC LIMIT 1",
        id("input", 77),
    ));
    on.takes_main_in();
    done(&on.stage).await;
    assert_eq!((on.up(), notice(&on.stage)), (was, not_pushed.to_owned()));
    // The merge and its one fix go together.
    let on = asked_once().await;
    on.takes_main_in();
    on.commits("c.txt", "fix");
    done(&on.stage).await;
    assert_eq!(on.up(), on.here());
    assert_eq!(rounds(&on.stage), ["checking 1"]);
    assert!(notice(&on.stage).ends_with("and pushed the merge and its fix to PR #2."));
}

/// The person pressed Stop just now, and what else that does waits for what holds the task.
fn stop_pressed(stage: &Stage) {
    stage.run(&format!(
        "INSERT INTO observations (id, project_id, subject_type, subject_id, kind, payload, source, observed_at)
           SELECT '{}', project_id, 'external_link', id, 'taken', '{{\"id\":\"taken:now\",\"how\":\"stopped\"}}', 'althar', '2026-11-02T09:59:00.000Z'
             FROM external_links WHERE task_id = '{TASK}'",
        id("obs", 77),
    ));
}

#[tokio::test]
async fn a_stop_pressed_while_the_round_waited_for_the_task_leaves_its_merge_to_the_person() {
    // As its turn ends, and as Althar starts.
    for starts in [false, true] {
        let mut on = asked_once().await;
        let was = on.up();
        on.takes_main_in();
        stop_pressed(&on.stage);
        if starts {
            *on.stage.lead.running.lock().unwrap() = false;
            on.stage.starts_again().await;
        } else {
            done(&on.stage).await;
        }
        assert_eq!(on.up(), was);
        assert_eq!(rounds(&on.stage), ["resolved 1"]);
        assert!(notice(&on.stage).ends_with("Not pushed to PR #2."));
        assert!(on.stage.told().is_empty());
    }
    // Not resolved, nobody is asked again.
    let on = asked_once().await;
    stop_pressed(&on.stage);
    done(&on.stage).await;
    let why = "failed 1 You stopped the lead. origin/main isn't merged into the branch.";
    assert_eq!(rounds(&on.stage), [why]);
    assert!(on.stage.told().is_empty());
}

#[tokio::test]
async fn what_a_round_left_to_the_person_waits_until_more_comes_on_it() {
    for again in [true, false] {
        leaves_to_the_person(again).await;
    }
}

async fn leaves_to_the_person(again: bool) {
    let mut on = asked_once().await;
    let was = on.up();
    on.takes_main_in();
    let in_its_turn = ["commit", "-q", "--amend", "--no-edit", "--date", AT];
    git(&on.work, &in_its_turn);
    by_lead(&on.work, "c.txt", "fix");
    by_lead(&on.work, "d.txt", "other work");
    done(&on.stage).await;
    assert!(notice(&on.stage).ends_with("Not pushed to PR #2."));
    // Another turn that commits nothing.
    done(&on.stage).await;
    assert_eq!(on.up(), was);
    if again {
        on.stage.starts_again().await;
        assert_eq!(on.up(), was);
        return;
    }
    // Its lead goes on from there: that goes up as any commit does, on what it is made on.
    by_lead(&on.work, "e.txt", "more");
    done(&on.stage).await;
    assert_eq!(on.up(), on.here());
}

#[tokio::test]
async fn main_taken_in_through_another_branch_with_work_of_its_own_isn_t_pushed() {
    let on = asked_once().await;
    let was = on.up();
    git(&on.work, &["switch", "-q", "-c", "elsewhere"]);
    on.takes_main_in();
    on.commits("theirs.txt", "elsewhere");
    git(&on.work, &["switch", "-q", BRANCH]);
    let merge = ["merge", "-q", "--no-ff", "--no-edit", "elsewhere"];
    git(&on.work, &merge);
    done(&on.stage).await;
    assert_eq!(on.up(), was);
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    assert!(notice(&on.stage).ends_with("Not pushed to PR #2."));
}

#[tokio::test]
async fn held_for_ship_nothing_failed_and_where_the_push_does_the_person_makes_it() {
    let on = asked_once().await;
    let was = on.up();
    on.takes_main_in();
    on.stage
        .run("UPDATE folders SET held_at = '2026-11-02T09:00:00.000Z'");
    done(&on.stage).await;
    assert_eq!(on.up(), was);
    assert_eq!(
        notice(&on.stage),
        "info: The lead resolved the conflict with main, in b.txt. It goes up with Ship."
    );
    let on = asked_once().await;
    on.takes_main_in();
    std::fs::rename(&on.remote, on.root.path().join("away.git")).unwrap();
    done(&on.stage).await;
    let said = notice(&on.stage);
    let begins = "warning: The lead resolved the conflict with main, in b.txt, but Althar couldn’t push the merge.";
    assert!(
        said.starts_with(begins) && said.ends_with("Push it from PR #2’s card."),
        "{said}"
    );
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
}

#[tokio::test]
async fn stopped_or_interrupted_what_it_did_is_the_person_s() {
    let stop = async |on: &Ready, how| {
        let changes = &on.stage.changes;
        changes.lead_stopped(StoppedOf::Task(TASK), how).await;
        over(&on.stage).await;
    };
    // Not resolved yet.
    let on = asked_once().await;
    stop(&on, Stopped::Interrupted).await;
    let why = "You interrupted the lead. origin/main isn't merged into the branch.";
    assert_eq!(rounds(&on.stage), [format!("failed 1 {why}")]);
    // Resolved, and nothing goes up for it.
    let on = asked_once().await;
    let was = on.up();
    on.takes_main_in();
    stop(&on, Stopped::Stopped).await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    assert_eq!(on.up(), was);
    // Its checks waited for.
    let on = asked_once().await;
    on.takes_main_in();
    done(&on.stage).await;
    stop(&on, Stopped::Stopped).await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    assert_eq!(
        notice(&on.stage),
        "info: You stopped the lead. The checks on PR #2 are yours."
    );
}

#[tokio::test]
async fn gone_on_its_own_it_is_asked_again_once_for_each_try() {
    let on = asked_once().await;
    *on.stage.lead.running.lock().unwrap() = false;
    on.stage.run("UPDATE user_inputs SET state = 'delivered'");
    ends(&on.stage, &session_lost()).await;
    let told = on.stage.told();
    assert_eq!(told.len(), 1);
    assert!(
        told[0]
            .0
            .contains("Your agent stopped before you were done."),
        "{told:?}"
    );
    assert_eq!(rounds(&on.stage), ["resolving 1"]);
    // Again, it takes its other try.
    on.stage.run("UPDATE user_inputs SET state = 'delivered'");
    ends(&on.stage, &session_lost()).await;
    assert_eq!(on.stage.told().len(), 1);
    assert_eq!(rounds(&on.stage), ["resolving 2"]);
}

#[tokio::test]
async fn with_no_lead_to_start_or_none_to_tell_the_round_says_so() {
    let (on, says) = opened().await;
    says.conflicts(Some(true));
    on.main_goes_on("theirs");
    *on.stage.lead.running.lock().unwrap() = false;
    *on.stage.lead.starts.lock().unwrap() = false;
    on.stage.look().await;
    let left = "origin/main isn't merged into the branch.";
    assert_eq!(
        rounds(&on.stage),
        [format!("failed 1 There was no lead to ask. {left}")]
    );
    let (on, says) = opened().await;
    says.conflicts(Some(true));
    on.main_goes_on("theirs");
    *on.stage.lead.fails.lock().unwrap() = true;
    on.stage.look().await;
    let [round] = &rounds(&on.stage)[..] else {
        panic!("one round");
    };
    assert!(
        round.starts_with("failed 1 The lead couldn't start. ") && round.ends_with(left),
        "{round}"
    );
}

#[tokio::test]
async fn several_repositories_merging_here_are_asked_for_at_once() {
    let on = Ready::new().await;
    on.changes_web();
    on.main_moved_on_here("theirs");
    let web = on.root.path().join("web");
    git(&web, &["switch", "-q", "main"]);
    commit(&web, "w.txt", "main's");
    git(&web, &["switch", "-q", BRANCH]);
    on.stage
        .changes
        .look_for_conflicts(crate::support::home::PROJECT.to_owned());
    on.stage.home.background.settled().await;
    let told = on.stage.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].0.contains("main conflicts in w.txt"), "{told:?}");
    let merge = ["merge", "-q", "-X", "ours", "--no-edit", "main"];
    git(&on.work, &merge);
    git(&web, &merge);
    done(&on.stage).await;
    assert_eq!(rounds(&on.stage), ["resolved 1"]);
    assert_eq!(
        notice(&on.stage),
        "info: The lead resolved the conflict with the default branch in 2 repositories. Merge it again."
    );
}

#[tokio::test]
async fn it_is_the_person_s_once_they_stop_listening_there() {
    let on = asked_once().await;
    let url: String = on
        .stage
        .one("SELECT url FROM external_links WHERE listening = 1");
    let changes = &on.stage.changes;
    changes.stop_listening(person(), TASK, &url).await.unwrap();
    assert_eq!(
        rounds(&on.stage),
        ["failed 1 Althar stopped listening to PR #2."]
    );
    on.takes_main_in();
    let was = on.up();
    done(&on.stage).await;
    assert_eq!(on.up(), was);
}
