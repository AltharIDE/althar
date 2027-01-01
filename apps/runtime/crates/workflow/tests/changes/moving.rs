//! A change's folder on a branch that isn't its own, whose commits are never sent as the change's, and what of a change waits
//! or goes alone.

use althar_kit::errors::{ErrorCode, MergeRefusal, OpenRefusal, ShipRefusal};
use althar_rt_workflow::failed::Failed;

use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::pushing::{Pushed, code, head};
use crate::stage::{TASK, person};
use crate::waiting::{commit, git};

const AT: &str = "2026-11-02T08:00:00.000Z";

#[tokio::test]
async fn a_base_git_no_longer_has_is_found_again_before_anything_counts_from_it() {
    let on = Ready::new().await;
    let gone = format!("UPDATE folders SET base_commit = '{}'", "0".repeat(40));
    on.stage.run(&gone);
    on.open().await.unwrap();
    on.closes(2).await;
    on.commits("c.txt", "three");
    on.stage.run(&gone);
    on.open().await.unwrap();
    assert_eq!(on.opened().len(), 2);

    let on = Pushed::new().await;
    on.stage.run(&gone);
    commit(&on.work, "c.txt", "three");
    let seen = head(&on.work, "HEAD");
    let changes = &on.stage.changes;
    let push = changes.push(person(), TASK.to_owned(), seen.clone(), None);
    push.await.unwrap();
    assert_eq!(head(&on.remote, "refs/heads/althar/round-up"), seen);
}

/// The refusal that names where a change's folder is.
fn elsewhere(refused: ErrorCode, its: &str) -> String {
    match refused {
        ErrorCode::NoChangeToOpen {
            why: OpenRefusal::Elsewhere,
            branch,
            on,
            ..
        } => {
            assert_eq!(branch.as_deref(), Some(its));
            on.unwrap_or_default()
        }
        other => panic!("another refusal: {other:?}"),
    }
}

#[tokio::test]
async fn a_colleague_s_branch_checked_out_to_look_at_it_never_goes_up_as_the_task_s() {
    let on = Ready::new().await;
    git(&on.work, &["switch", "-q", "-c", "fix-login"]);
    on.commits("theirs.txt", "theirs");
    assert_eq!(elsewhere(on.refused().await, BRANCH), "fix-login");
    let heads = vec![("api".to_owned(), head(&on.work, "HEAD"))];
    let changes = &on.stage.changes;
    let push = changes.push_branch(person(), TASK.to_owned(), heads);
    assert_eq!(elsewhere(code(push.await.map(drop)), BRANCH), "fix-login");
    git(&on.work, &["switch", "-q", "--detach"]);
    assert_eq!(elsewhere(on.refused().await, BRANCH), "");
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");
    git(&on.work, &["switch", "-q", BRANCH]);
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(BRANCH), ["b.txt"]);

    let on = Pushed::new().await;
    git(&on.work, &["switch", "-q", "-c", "fix-login"]);
    commit(&on.work, "theirs.txt", "theirs");
    let seen = head(&on.work, "HEAD");
    let push = changes_push(&on, &seen).await;
    assert_eq!(elsewhere(code(push), "althar/round-up"), "fix-login");
    assert_eq!(head(&on.remote, "refs/heads/althar/round-up"), on.first);
}

async fn changes_push(on: &Pushed, seen: &str) -> Result<(), Failed> {
    let changes = &on.stage.changes;
    changes
        .push(person(), TASK.to_owned(), seen.to_owned(), None)
        .await
        .map(drop)
}

#[tokio::test]
async fn a_folder_switched_as_its_pull_request_opens_sends_the_change_s_own_commit_alone() {
    let on = Ready::new().await;
    let work = on.work.clone();
    *on.meanwhile.lock().unwrap() = Some(Box::new(move || {
        git(&work, &["switch", "-q", "-c", "fix-login", "main"]);
        commit(&work, "theirs.txt", "theirs");
    }));
    let was = head(&on.work, "HEAD");
    on.open().await.unwrap();
    assert!(on.meanwhile.lock().unwrap().is_none());
    assert_eq!(on.opened().len(), 1);
    assert_eq!(on.there(BRANCH), was);
}

#[tokio::test]
async fn a_folder_its_lead_switched_to_another_change_s_branch_sends_only_that_one() {
    // The first row says it left, and a second has its folder.
    let left = |branch: &str| {
        format!(
            "UPDATE folders SET state = 'away';
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at)
               SELECT '{}', project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, '{branch}', 'ready', created_at, branched_at FROM folders;",
            id("ws", 2)
        )
    };
    let on = Ready::new().await;
    git(&on.work, &["switch", "-q", "-c", "two"]);
    on.commits("two.txt", "two");
    on.stage.run(&left("two"));
    on.open().await.unwrap();
    let opened = on.opened();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].source, "two");
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");

    // Nor does the pull request it left count or take what is there now.
    let on = Pushed::new().await;
    git(&on.work, &["switch", "-q", "-c", "two"]);
    commit(&on.work, "two.txt", "two");
    on.stage.run(&left("two"));
    let seen = head(&on.work, "HEAD");
    let refused = code(changes_push(&on, &seen).await);
    assert_eq!(elsewhere(refused, "althar/round-up"), "two");
    assert_eq!(head(&on.remote, "refs/heads/althar/round-up"), on.first);
}

#[tokio::test]
async fn of_several_branches_the_one_that_went_up_is_said_though_the_next_is_refused_and_no_tag_goes()
 {
    let on = Ready::new().await;
    on.changes_web();
    let web = on.root.path().join("web");
    let to = on.remote.to_str().unwrap();
    git(&on.work, &["remote", "set-url", "--push", "origin", to]);
    let gone = on.root.path().join("gone.git");
    let gone = gone.to_str().unwrap();
    git(&web, &["remote", "set-url", "--push", "origin", gone]);
    // As a person may have it, for their own pushes.
    git(&on.work, &["config", "push.followTags", "true"]);
    let tag = ["tag", "-a", "mine", "-m", "Mine alone", "HEAD~1"];
    git(&on.work, &tag);
    let heads = [("api", &on.work), ("web", &web)];
    let heads = heads.map(|(slug, at)| (slug.to_owned(), head(at, "HEAD")));
    let changes = &on.stage.changes;
    let push = changes.push_branch(person(), TASK.to_owned(), heads.to_vec());
    let refused = push.await.unwrap_err();
    assert!(matches!(refused, Failed::Push(_)), "{refused:?}");
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(git(&on.remote, &["tag"]), "");
    assert_eq!(on.stage.lines(), [format!("Pushed {BRANCH}.")]);

    // One that is seen to have moved on since goes nowhere.
    let heads = vec![("web".to_owned(), "0".repeat(40))];
    let push = changes.push_branch(person(), TASK.to_owned(), heads);
    let refused = code(push.await.map(drop));
    let why = MergeRefusal::Changed;
    assert!(matches!(refused, ErrorCode::CantMerge { why: said, .. } if said == why));

    // Nor does a tag go with a pull request's.
    on.commits("c.txt", "three");
    on.open().await.unwrap();
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(git(&on.remote, &["tag"]), "");
}

#[tokio::test]
async fn what_a_turn_committed_before_a_stop_waits_for_ship() {
    // Its end was never heard: Open holds it, a first pull request's too.
    let on = Ready::new().await;
    let turn = |on: &Ready, state: &str| {
        format!(
            "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at, delivered_at, ended_at, heads)
               SELECT '{}', project_id, '{}', '{}', 1, '{state}', '{AT}', '{AT}', '{AT}', json_object(id, '{}') FROM folders",
            id("turn", 1),
            id("thr", 1),
            id("sess", 1),
            head(&on.work, "HEAD"),
        )
    };
    on.stage.run(&turn(&on, "delivered"));
    on.commits("c.txt", "three");
    let held = ErrorCode::ShipRefused {
        why: ShipRefusal::Held,
    };
    assert_eq!(on.refused().await, held);
    assert_eq!(on.opened(), []);

    // As Althar starts, it is held whether or not anyone asks.
    let mut on = Ready::merged_with(&[]).await;
    on.stage.run(&turn(&on, "interrupted"));
    on.commits("c.txt", "three");
    on.stage.starts_again().await;
    let holds = "SELECT count(*) FROM folders WHERE held_at IS NOT NULL";
    assert_eq!(on.stage.one::<i64>(holds), 1);
}
