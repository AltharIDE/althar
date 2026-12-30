//! The commits after a task's last pull requests that the person leaves out: history from then on, and nothing where the task
//! isn't merged whole.

use crate::merged::id;
use crate::opening::Ready;
use crate::pushing::head;
use crate::stage::{TASK, person};
use crate::support::home::PROJECT;

const STATE: &str = "SELECT state FROM tasks";
const HELD: &str = "SELECT count(*) FROM folders WHERE held_at IS NOT NULL";

impl Ready {
    async fn leaves_out(&self) {
        let changes = &self.stage.changes;
        changes.leave_out(person(), TASK.to_owned()).await.unwrap();
    }

    /// What each of the task's folders has waits for Ship.
    fn holds_all(&self) {
        self.stage
            .run("UPDATE folders SET held_at = '2026-11-02T08:30:00.000Z'");
    }

    fn abandoned(&self) -> Vec<String> {
        let lines = self.stage.lines().into_iter();
        lines.filter(|line| line.starts_with("Abandoned")).collect()
    }
}

#[tokio::test]
async fn what_came_after_a_merge_is_left_out_once_and_the_next_pull_request_has_what_came_since() {
    let on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    let settled = "SELECT state || ' ' || settled_at FROM tasks";
    let before = on.stage.one::<String>(settled);
    on.holds_all();
    for _ in 0..2 {
        on.leaves_out().await;
        assert_eq!(on.abandoned(), ["Abandoned 2 commits."]);
    }
    assert_eq!(on.stage.one::<i64>(HELD), 0);
    assert_eq!(on.stage.one::<String>(settled), before);
    let kept = format!("refs/althar/left-out/{}", id("ws", 1));
    assert_eq!(head(&on.work, &kept), head(&on.work, "HEAD"));
    let by = "SELECT count(*) FROM record_events e JOIN actors a ON a.id = e.actor_id WHERE e.type = 'task.left_out' AND a.kind = 'person'";
    assert_eq!(on.stage.one::<i64>(by), 1);
    on.commits("e.txt", "five");
    on.open().await.unwrap();
    let opened = on.opened().pop().unwrap();
    assert_eq!(on.files_past_main(&opened.source), ["e.txt"]);
}

#[tokio::test]
async fn open_as_what_came_after_was_there_as_it_merged_it_is_done_without_it() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.commits("c.txt", "three");
    on.merges(2).await;
    assert_eq!(on.stage.one::<String>(STATE), "open");
    on.leaves_out().await;
    assert_eq!(on.stage.one::<String>(STATE), "done");
    assert_eq!(on.abandoned(), ["Abandoned 1 commit."]);
}

#[tokio::test]
async fn not_merged_whole_nothing_is_left_out_and_what_waits_for_ship_waits_on() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    // The other repository's work is in no pull request.
    on.changes_web();
    on.merges(2).await;
    on.commits("c.txt", "three");
    on.holds_all();
    on.leaves_out().await;
    assert_eq!(on.stage.one::<String>(STATE), "open");
    assert!(on.abandoned().is_empty());
    assert_eq!(on.stage.one::<i64>(HELD), 2);
}

#[tokio::test]
async fn while_a_round_of_work_is_under_way_nothing_is_left_out() {
    let on = Ready::merged_with(&[("c.txt", "three")]).await;
    on.stage.run(&format!(
        "INSERT INTO runs (id, project_id, task_id, workflow_version_id, policy_id, state, created_at)
           VALUES ('{}', '{PROJECT}', '{TASK}', 'wfv_1', 'pol_1', 'running', '2026-11-02T09:00:00.000Z')",
        id("run", 2)
    ));
    on.leaves_out().await;
    assert!(on.abandoned().is_empty());
}
