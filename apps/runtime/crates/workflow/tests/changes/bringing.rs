//! Someone else pushing to a task's pull request: its lead is told once a head to bring that in.

use std::sync::Arc;

use crate::conflicting::opened;
use crate::opening::{BRANCH, Ready};
use crate::waiting::{commit, git};

const PARTED: &str = "SELECT payload ->> '$.sha' FROM observations WHERE kind = 'parted'";

/// The pull request's branch gets a commit on its host that isn't here.
fn pushed_there(on: &Ready, file: &str) -> String {
    let other = on.root.path().join("other");
    if !other.exists() {
        git(on.root.path(), &["clone", "-q", "remote.git", "other"]);
    }
    git(&other, &["fetch", "-q", "origin"]);
    let theirs = format!("origin/{BRANCH}");
    git(&other, &["switch", "-q", "--detach", &theirs]);
    commit(&other, file, "from elsewhere");
    let onto = format!("HEAD:{BRANCH}");
    git(&other, &["push", "-q", "origin", &onto]);
    on.up()
}

#[tokio::test]
async fn its_lead_is_told_once_a_head_to_merge_it_in() {
    let (on, _) = opened().await;
    on.stage.looks(2).await;
    assert!(on.stage.told().is_empty());
    let there = pushed_there(&on, "e.txt");
    on.stage.looks(2).await;
    let told = on.stage.told();
    assert_eq!(told.len(), 1, "{told:?}");
    let merges = format!("git merge {there}");
    let begins = "PR #2 has commits your branch althar/ship-it doesn't:";
    assert!(
        told[0].0.starts_with(begins) && told[0].0.contains(&merges),
        "{told:?}"
    );
    assert_eq!(on.stage.column::<String>(PARTED), [there]);
    // Taken in, there is nothing to bring together; pushed to again, there is.
    let remote = on.remote.to_str().unwrap();
    git(&on.work, &["pull", "-q", "--no-rebase", remote, BRANCH]);
    on.stage.look().await;
    assert!(on.stage.told().is_empty());
    pushed_there(&on, "f.txt");
    on.stage.look().await;
    assert_eq!(on.stage.told().len(), 1);
}

#[tokio::test]
async fn cut_short_once_it_was_told_the_next_look_doesn_t_tell_it_again() {
    let mut on = opened().await.0;
    pushed_there(&on, "e.txt");
    *on.stage.lead.stops.lock().unwrap() = true;
    on.stage.look().await;
    assert_eq!(on.stage.told().len(), 1);
    assert!(on.stage.column::<String>(PARTED).is_empty());
    // That look ended all the same, a while before the next.
    on.stage
        .run("UPDATE external_links SET polled_at = '2026-11-02T09:00:30.000Z'");
    on.stage.starts_again().await;
    on.stage.looks(2).await;
    assert_eq!(on.stage.column::<String>(PARTED).len(), 1);
    assert!(on.stage.told().is_empty());
}

#[tokio::test]
async fn one_that_can_t_start_is_told_once_all_the_same() {
    let (on, _) = opened().await;
    pushed_there(&on, "e.txt");
    *on.stage.lead.running.lock().unwrap() = false;
    *on.stage.lead.unstartable.lock().unwrap() = true;
    on.stage.look().await;
    assert_eq!(on.stage.told().len(), 1);
    assert_eq!(on.stage.column::<String>(PARTED).len(), 1);
    on.stage.looks(2).await;
    assert!(on.stage.told().is_empty());
}

#[tokio::test]
async fn where_its_host_cuts_a_head_short_what_althar_pushed_is_still_no_one_else_s() {
    let on = Ready::hosted(|options| {
        let whole = options.head_of.clone().unwrap();
        options.head_of = Some(Arc::new(move |number| {
            whole(number).map(|head| head[..12].to_owned())
        }));
    })
    .await;
    on.open().await.unwrap();
    // What went up isn't on the branch any more.
    git(&on.work, &["commit", "-q", "--amend", "-m", "again"]);
    on.stage.looks(2).await;
    assert!(on.stage.told().is_empty());
    let there = pushed_there(&on, "e.txt");
    on.stage.looks(2).await;
    let told = on.stage.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].0.contains(&format!("git merge {there}")),
        "{told:?}"
    );
}
