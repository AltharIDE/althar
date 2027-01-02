//! What a lead sends to the code host itself: its fix for failing checks, where every push is the person's, and its own tags, the
//! person's word for one asked on a card. What of it goes at once is held to the TypeScript's by the harness's scenarios (packages/
//! runtime-conformance/scenarios/leadPushes.ts); this is what an answer that comes late, a tag moved meanwhile, or a remote that
//! won't take one comes to.

use std::cell::Cell;
use std::time::Duration;

use althar_connectors::model::{CheckState, Product};
use althar_connectors::testing::FakeServiceOptions;
use althar_rt_workflow::changes::lead::Leave;
use serde_json::json;

use crate::pull_tools::hosted;
use crate::push_left::{by_lead, turn};
use crate::pushing::{Pushed, head};
use crate::stage::{WORD, check};
use crate::waiting::git;

const PUSH: &str = "push_tag (lead)";
const REFUSES: &str = "#!/bin/sh\necho 'Tags are made by the release job' >&2\nexit 1\n";

fn tags_there(on: &Pushed) -> String {
    git(&on.remote, &["tag", "--list"])
}

/// One whose lead tagged its commit v1.0.0.
async fn tagged() -> Pushed {
    let on = Pushed::new().await;
    git(&on.work, &["tag", "v1.0.0"]);
    on
}

#[tokio::test]
async fn a_fix_for_failing_checks_goes_up_at_once_and_as_althar_s_own() {
    let on = Pushed::new().await;
    on.stage
        .run("UPDATE policies SET rules = json_set(rules, '$.pushCommits', json('false'))");
    on.stage.host.set_checks(1, &[check(CheckState::Failed)]);
    on.stage.look().await;
    on.stage.looks(8).await;
    turn(&on.stage);
    let fix = by_lead(&on.work, "c.txt", "three");
    on.stage.told();
    let said = on.stage.calls("push_to_pull_request", json!({})).await;
    let said = said.unwrap();
    assert!(
        said.contains("a fix for failing checks goes up as you make it"),
        "{said}"
    );
    assert_eq!(on.there(), fix);
    // The TypeScript tells it that the person pushed its commit, as it asked them to.
    on.stage.home.background.settled().await;
    let told = on.stage.told();
    assert!(
        !told.iter().any(|told| told.0.contains("The person pushed")),
        "{told:?}"
    );
}

#[tokio::test]
async fn a_merge_an_agent_asks_for_never_leaves_what_the_lead_committed_behind() {
    let on = Pushed::new().await;
    on.stage.look().await;
    turn(&on.stage);
    let left = by_lead(&on.work, "c.txt", "three");
    on.stage.run(
        r#"UPDATE repository_bindings SET remote_fingerprints = '["https://github.com/meridian/api.git"]';
           UPDATE connections SET state = 'ready';"#,
    );
    on.stage.word();
    let merges = json!({ "pull_request": "#1", "head": on.first, "message": WORD });
    // Althar pushes them by itself here, so they go up now: what the person saw is no longer what would merge.
    let merges = on.stage.calls("merge_pull_request", merges);
    let said = merges.await.unwrap_err();
    assert!(said.contains("Althar pushed them now"), "{said}");
    assert_eq!(on.there(), left);
    assert!(on.stage.host.merged().is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn a_merge_an_agent_asks_for_waits_where_what_the_lead_committed_cant_be_sent() {
    use std::os::unix::fs::PermissionsExt;
    let on = Pushed::new().await;
    on.stage.look().await;
    turn(&on.stage);
    by_lead(&on.work, "c.txt", "three");
    on.stage.run(
        r#"UPDATE repository_bindings SET remote_fingerprints = '["https://github.com/meridian/api.git"]';
           UPDATE connections SET state = 'ready';"#,
    );
    let hook = on.remote.join("hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\necho 'Not now' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    on.stage.word();
    let merges = json!({ "pull_request": "#1", "head": on.first, "message": WORD });
    // Its card says why they wait once it was asked, which is the person's to go on past, never an agent's.
    for _ in 0..2 {
        let said = on.stage.calls("merge_pull_request", merges.clone()).await;
        let said = said.unwrap_err();
        let waits = "aren’t on PR #1 yet: they go up before it merges, with its lead’s push_to_pull_request.";
        assert!(said.contains(waits), "{said}");
    }
    assert_eq!(on.there(), on.first);
    assert!(on.stage.host.merged().is_empty());
}

#[tokio::test]
async fn a_merge_an_agent_asks_for_waits_for_the_person_where_pushing_is_theirs() {
    let on = Pushed::new().await;
    on.stage.look().await;
    turn(&on.stage);
    by_lead(&on.work, "c.txt", "three");
    on.stage.run(
        r#"UPDATE repository_bindings SET remote_fingerprints = '["https://github.com/meridian/api.git"]';
           UPDATE connections SET state = 'ready';
           UPDATE policies SET rules = json_set(rules, '$.pushCommits', json('false'));"#,
    );
    on.stage.word();
    let merges = json!({ "pull_request": "#1", "head": on.first, "message": WORD });
    let said = on.stage.calls("merge_pull_request", merges).await;
    let said = said.unwrap_err();
    let waits = "aren’t on PR #1 yet, and this project leaves pushing to the person: they push them before it merges.";
    assert!(said.contains(waits), "{said}");
    assert!(on.stage.host.merged().is_empty());
}

#[tokio::test]
async fn a_tag_the_person_allows_late_is_told_to_its_lead_and_is_the_one_they_allowed() {
    let on = tagged().await;
    // Half a minute goes by once it waits.
    let answered = Cell::new(false);
    let calls = async {
        let said = on.stage.calls(PUSH, json!({ "tag": "v1.0.0" })).await;
        answered.set(true);
        said
    };
    let goes_by = async {
        while !answered.get() {
            tokio::time::sleep(Duration::from_millis(5)).await;
            on.stage.later(30).await;
        }
    };
    let (said, ()) = tokio::join!(calls, goes_by);
    assert_eq!(
        said.unwrap(),
        "Asked the person to allow pushing v1.0.0 to origin. Nothing goes up until they do; you'll be told when it's pushed, or if it isn't."
    );
    assert_eq!(
        *on.stage.lead.leave_asked.lock().unwrap(),
        ["git push origin refs/tags/v1.0.0"]
    );
    assert_eq!(tags_there(&on), "");
    // Its lead tags something else by that name meanwhile.
    on.commits("c.txt", "three");
    git(&on.work, &["tag", "-f", "v1.0.0"]);
    on.stage.lead.answers.send(Leave::Given).unwrap();
    on.stage.home.background.settled().await;
    let pushed = format!("Pushed v1.0.0, on {}, to origin.", &on.first[..8]);
    assert_eq!(on.stage.told(), [(pushed, false)]);
    assert_eq!(head(&on.remote, "v1.0.0^{commit}"), on.first);
    assert!(
        on.stage
            .lines()
            .contains(&"Pushed tag v1.0.0 to origin.".to_owned())
    );
}

#[tokio::test]
async fn a_tag_that_isn_t_pushed_says_why() {
    let on = tagged().await;
    let calls = async || on.stage.calls(PUSH, json!({ "tag": "v1.0.0" })).await;
    let answers = &on.stage.lead.answers;
    answers.send(Leave::Refused(None)).unwrap();
    let said = "v1.0.0 wasn't pushed: the person didn't allow it. Don't push it another way.";
    assert_eq!(calls().await.unwrap(), said);
    answers.send(Leave::Gone).unwrap();
    let said = "v1.0.0 wasn't pushed: the session that asked has ended.";
    assert_eq!(calls().await.unwrap(), said);
    // The remote turns tags down, in its own words.
    let hook = on.remote.join("hooks/pre-receive");
    std::fs::write(&hook, REFUSES).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        answers.send(Leave::Given).unwrap();
        let said = "origin refused v1.0.0: Tags are made by the release job. Tell the person.";
        assert_eq!(calls().await.unwrap(), said);
    }
    std::fs::remove_file(&hook).unwrap();
    // It has one of that name on another commit, which stays.
    git(&on.work, &["push", "-q", "origin", "main:refs/tags/v1.0.0"]);
    answers.send(Leave::Given).unwrap();
    let said = "origin has a tag v1.0.0 already, on another commit, so v1.0.0 wasn't pushed. Althar doesn't move it.";
    assert_eq!(calls().await.unwrap(), said);
    // And there is no one to ask for with no lead at work.
    *on.stage.lead.running.lock().unwrap() = false;
    let said = "Only a running lead can push a tag.";
    assert_eq!(calls().await.unwrap_err(), said);
}

/// Taken out of its host's queue as it asked, a merge is no one else's doing, nor still in flight: put back, it goes in again.
#[tokio::test]
async fn a_merge_taken_out_of_its_queue_goes_in_again_once_it_is_put_back() {
    let stage = hosted(FakeServiceOptions::of(Product::GitHub)).await;
    stage.host.merge_queue();
    stage.word();
    let asked = json!({ "pull_request": "#1", "head": "a".repeat(40), "message": WORD });
    let said = stage.calls("merge_pull_request", asked).await.unwrap();
    assert!(said.contains("is in main’s merge queue"), "{said}");
    let left = stage
        .calls("leave_queue", json!({ "pull_request": 1 }))
        .await;
    let left = left.unwrap();
    assert!(
        left.contains("Took PR #1 out of main’s merge queue."),
        "{left}"
    );
    let errand = stage.one::<String>("SELECT id FROM errands");
    stage.run("UPDATE errands SET state = 'open', reason = NULL");
    let again = json!({ "errand": errand, "step": "merge" });
    let said = stage.calls("merge_pull_request", again).await.unwrap();
    assert!(said.contains("is in main’s merge queue"), "{said}");
}

/// A remote that takes a tag and then can't be heard has it all the same; one that goes away before it answers may have.
#[cfg(unix)]
#[tokio::test]
async fn a_tag_whose_answer_was_lost_is_looked_for_where_it_went() {
    use std::os::unix::fs::PermissionsExt as _;
    let on = tagged().await;
    let receives = on.remote.with_extension("receives");
    std::fs::write(&receives, "#!/bin/sh\ngit-receive-pack \"$@\"\nexit 1\n").unwrap();
    std::fs::set_permissions(&receives, std::fs::Permissions::from_mode(0o755)).unwrap();
    let by = receives.to_string_lossy();
    git(&on.work, &["config", "remote.origin.receivepack", &by]);
    on.stage.lead.answers.send(Leave::Given).unwrap();
    let said = on.stage.calls(PUSH, json!({ "tag": "v1.0.0" })).await;
    let pushed = format!("Pushed v1.0.0, on {}, to origin.", &on.first[..8]);
    assert_eq!(said.unwrap(), pushed);
    assert_eq!(head(&on.remote, "v1.0.0^{commit}"), on.first);
}

/// Asked for again, a merge that waits goes on; but one asked for beside all of its task's is its own.
#[tokio::test]
async fn a_merge_asked_for_again_is_the_one_that_waits_unless_that_one_merges_more() {
    let stage = hosted(FakeServiceOptions::of(Product::GitHub)).await;
    stage.host.set_checks(1, &[check(CheckState::Running)]);
    stage.word();
    let errands = || stage.one::<i64>("SELECT count(*) FROM errands");
    let merges = async |message: &str| {
        let asked = json!({ "pull_request": "#1", "head": "head-1", "message": message });
        stage.calls("merge_pull_request", asked).await.unwrap()
    };
    let waits = merges(WORD).await;
    assert!(waits.contains("checks are running"), "{waits}");
    let again = "input_00000000000000000000000000000008";
    stage.run(&format!(
        "INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, body, author_actor_id, disposition, state, sender_kind, accepted_at)
           SELECT '{again}', project_id, thread_id, 901, 'cmd_00000000000000000000000000000901', body, author_actor_id, disposition, state,
             sender_kind, accepted_at FROM user_inputs WHERE id = '{WORD}';
         INSERT INTO turn_delivery_inputs (delivery_id, user_input_id, project_id, position)
           SELECT delivery_id, '{again}', project_id, 2 FROM turn_delivery_inputs WHERE user_input_id = '{WORD}';"
    ));
    assert_eq!(merges(again).await, waits);
    assert_eq!(errands(), 1);
    // That errand merges another after it.
    stage.run(
        "INSERT INTO errand_steps (errand_id, project_id, step_key, position, tool, target, request, waits, state)
           SELECT errand_id, project_id, 'merge-2', 2, tool, target || '2', request, waits, 'waiting' FROM errand_steps",
    );
    merges(again).await;
    assert_eq!(errands(), 2);
}
