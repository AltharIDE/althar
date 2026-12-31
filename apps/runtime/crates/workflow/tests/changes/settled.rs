//! What Althar reads again once a launch: how the pull requests settled tasks left open stand, and the repositories' remotes.

use crate::settling::in_repository;
use crate::stage::Stage;
use crate::support::home::PROJECT;
use crate::waiting::{cut, git};
use althar_rt_place::code_hosts::recorded_remotes::RemotesOf;

const STATE: &str = "SELECT state FROM external_links WHERE key = '#1'";
const REMOTES: &str = "SELECT remote_fingerprints FROM repository_bindings";

#[tokio::test]
async fn an_abandoned_tasks_pull_request_says_at_the_next_launch_how_it_stands_now() {
    let mut on = Stage::new().await;
    on.look().await;
    on.run("UPDATE tasks SET state = 'abandoned'; UPDATE external_links SET listening = 0;");
    on.host.close(1);
    on.turn().await;
    assert_eq!(on.one::<String>(STATE), "open");
    on.starts_again().await;
    assert_eq!(on.one::<String>(STATE), "closed", "{:?}", on.lines());
    let listening = "SELECT listening FROM external_links WHERE key = '#1'";
    assert_eq!(on.one::<i64>(listening), 0);
}

#[tokio::test]
async fn a_remote_added_after_its_repository_was_is_known_from_the_next_launch_and_the_next_read() {
    let root = tempfile::tempdir().unwrap();
    let work = cut(root.path(), "two", "three");
    for remote in git(&work, &["remote"]).lines() {
        git(&work, &["remote", "remove", remote]);
    }
    let mut on = Stage::new().await;
    in_repository(&on, work.to_str().unwrap());
    let first = "https://github.com/meridian/web.git";
    git(&work, &["remote", "add", "origin", first]);
    on.starts_again().await;
    let kept = || serde_json::from_str::<Vec<String>>(&on.one::<String>(REMOTES)).unwrap();
    assert_eq!(kept(), [first]);

    let second = "https://github.com/meridian/api.git";
    git(&work, &["remote", "set-url", "origin", second]);
    let looked = || {
        on.changes
            .look_at_remotes(RemotesOf::Project(PROJECT.into()))
    };
    looked();
    on.home.background.settled().await;
    assert_eq!(kept(), [first], "read a moment ago");
    on.later(15).await;
    looked();
    on.home.background.settled().await;
    assert_eq!(kept(), [second]);
}
