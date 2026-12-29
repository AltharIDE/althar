//! A move Auto made to a lighter model, put back as it was made (`undoTheModelMove`, packages/runtime/src/workflow).

use std::sync::Arc;

use althar_domain::MovePolicy;
use althar_record::{Ledger, Making, Options, Store};
use althar_rt_store::ActError;
use althar_rt_workflow::model_moves::undo;
use rusqlite::Connection;

const ITEM: &str = "item_00000000000000000000000000000001";

/// The line of a move the person kept a task's lead from, that keep, and another task's.
const KEPT: &str = r#"
    INSERT INTO actors (id, kind, display_name, created_at)
      VALUES ('act_00000000000000000000000000000001', 'person', 'You', '2026-11-01T09:00:00.000Z');
    INSERT INTO projects (id, name, slug, created_by_actor_id, created_at)
      VALUES ('proj_00000000000000000000000000000001', 'Shop', 'shop', 'act_00000000000000000000000000000001',
        '2026-11-01T09:00:00.000Z');
    INSERT INTO threads (id, project_id, kind, owner_actor_id, created_at)
      VALUES ('thr_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'coordinator',
        'act_00000000000000000000000000000001', '2026-11-01T09:00:00.000Z');
    INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, created_at)
      VALUES ('item_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'thr_00000000000000000000000000000001', 1, 'model_move',
        '{"taskId":"task_1","from":"opus","to":"sonnet","kept":true}', '2026-11-02T09:00:00.000Z');
    INSERT INTO task_model_keeps (task_id, agent_id, model, kept_at)
      VALUES ('task_1', 'claude-code', 'opus', '2026-11-02T09:00:00.000Z'),
        ('task_2', 'claude-code', 'opus', '2026-11-02T09:00:00.000Z');"#;

#[tokio::test]
async fn lets_the_keep_go_and_says_the_move_stands() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(Options::file(folder.path().join("althar.db"))).unwrap();
    let beside = Connection::open(store.filename()).unwrap();
    beside.pragma_update(None, "foreign_keys", false).unwrap();
    beside.execute_batch(KEPT).unwrap();
    let making = Making::new(Arc::new(|| 1_793_610_000_000), MovePolicy::refusing());
    let ledger = Ledger::new(store, making, || {});
    let undone = ledger.write(None, |writing| undo(writing, ITEM)).await;
    undone.unwrap();
    let said: (String, i64) = beside
        .query_row("SELECT content, revision FROM thread_items", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    let content = r#"{"taskId":"task_1","from":"opus","to":"sonnet","kept":false}"#;
    assert_eq!(said, (content.to_owned(), 2));
    let left: String = beside
        .query_row(
            "SELECT group_concat(task_id) FROM task_model_keeps",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, "task_2");
    let gone = "item_00000000000000000000000000000002";
    let refused: Result<(), ActError> = ledger.write(None, |writing| undo(writing, gone)).await;
    assert!(refused.is_err());
}
