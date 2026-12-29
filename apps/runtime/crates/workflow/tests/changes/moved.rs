//! A repository renamed: what Althar has by its pull request's address goes with it.

use crate::merged::{id, stage};
use crate::stage::{Stage, TASK};
use crate::support::home::PROJECT;

const AT: &str = "2026-11-02T08:00:00.000Z";
const NEW: &str = "https://github.com/meridian/service/pull/1";

fn addresses(stage: &Stage) -> Vec<String> {
    stage.column(
        "SELECT url FROM external_links UNION ALL SELECT snapshot ->> '$.url' FROM external_links
            UNION ALL SELECT pull_request_url FROM repository_changes UNION ALL SELECT pull_request_url FROM conflict_resolutions
            UNION ALL SELECT content ->> '$.url' FROM thread_items WHERE kind = 'push_request'",
    )
}

#[tokio::test]
async fn what_is_kept_by_a_pull_request_s_address_goes_with_it_as_its_repository_is_renamed() {
    let waits = "waits_for) VALUES ('ws_00000000000000000000000000000001'";
    let stage = stage(waits, "/nowhere").await;
    stage.run(&format!(
        "INSERT INTO conflict_resolutions (id, project_id, task_id, pull_request_url, conflicts, state, created_at, updated_at)
           SELECT '{}', '{PROJECT}', '{TASK}', url, '[]', 'resolving', '{AT}', '{AT}' FROM external_links;
         INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
           SELECT '{}', '{PROJECT}', '{}', 1, 'push_request', json_object('url', url, 'state', 'open'), '{AT}' FROM external_links;",
        id("cres", 1),
        id("item", 1),
        id("thr", 1),
    ));
    stage.look().await;
    stage.host.move_by_hand(1, NEW);
    stage.look().await;
    assert_eq!(addresses(&stage), [NEW; 5]);

    // What waits for it is found by where it is now, and let go as it merges.
    stage.host.merge_by_hand(1);
    stage.look().await;
    let waiting = "SELECT waits_for FROM folders WHERE branch = 'althar/receipts'";
    assert_eq!(stage.one::<Option<String>>(waiting), None);
    let asked = "SELECT content ->> '$.state' FROM thread_items WHERE kind = 'push_request'";
    assert_eq!(stage.one::<String>(asked), "closed");
    let kept = "SELECT pull_request_state FROM repository_changes";
    assert_eq!(stage.one::<String>(kept), "merged");
}

#[tokio::test]
async fn one_renamed_and_merged_between_two_looks_lets_go_of_what_waits_for_it() {
    let waits = "waits_for) VALUES ('ws_00000000000000000000000000000001'";
    let stage = stage(waits, "/nowhere").await;
    stage.look().await;
    stage.host.move_by_hand(1, NEW);
    stage.host.merge_by_hand(1);
    stage.look().await;
    let waiting = "SELECT waits_for FROM folders WHERE branch = 'althar/receipts'";
    assert_eq!(stage.one::<Option<String>>(waiting), None);
}
