//! A move Auto made to a lighter model, whose task the person keeps on the model it had, or lets go again (`keepTheModel` and
//! `undoTheModelMove`, packages/runtime/src/workflow/reviews/fastLane.ts).

use std::sync::Arc;

use althar_domain::MovePolicy;
use althar_record::{Ledger, Making, Options, Store};
use althar_rt_store::ActError;
use althar_rt_workflow::model_moves::{Kept, keep, undo};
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

fn on(folder: &tempfile::TempDir, rows: &str) -> (Ledger, Connection) {
    let store = Store::open(Options::file(folder.path().join("althar.db"))).unwrap();
    let beside = Connection::open(store.filename()).unwrap();
    beside.pragma_update(None, "foreign_keys", false).unwrap();
    beside.execute_batch(rows).unwrap();
    let making = Making::new(Arc::new(|| 1_793_610_000_000), MovePolicy::refusing());
    (Ledger::new(store, making, || {}), beside)
}

#[tokio::test]
async fn lets_the_keep_go_and_says_the_move_stands() {
    let folder = tempfile::tempdir().unwrap();
    let (ledger, beside) = on(&folder, KEPT);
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

#[tokio::test]
async fn keeps_the_model_its_line_names_and_says_whose_thread_it_leads() {
    let folder = tempfile::tempdir().unwrap();
    let (ledger, beside) = on(&folder, KEPT);
    let line = |content: &str| {
        beside
            .execute("UPDATE thread_items SET content = ?1", [content])
            .unwrap();
    };
    let kept = || async { ledger.write(None, |writing| keep(writing, ITEM)).await };
    let keeps = || -> String {
        let all = "SELECT group_concat(task_id || ' ' || agent_id || ' ' || model || ' ' || kept_at, '; ')
            FROM (SELECT * FROM task_model_keeps ORDER BY task_id)";
        beside.query_row(all, [], |row| row.get(0)).unwrap()
    };
    let before = keeps();
    for names_none in [
        // As one kept before it named the agent.
        r#"{"taskId":"task_1","from":"opus","kept":false}"#,
        r#"{"taskId":"task_1","from":{},"kept":false}"#,
        r#"{"taskId":"task_1","from":{"agentId":"codex","model":""},"kept":false}"#,
        r#"{"from":{"agentId":"codex","model":"large"},"kept":false}"#,
    ] {
        line(names_none);
        let refused = kept().await.unwrap_err().to_string();
        assert!(refused.contains("names no model to keep"), "{refused}");
    }
    line(r#""x""#);
    let refused = kept().await.unwrap_err().to_string();
    assert!(refused.contains("isn’t here any more"), "{refused}");
    assert_eq!(keeps(), before, "nothing is kept of one refused");

    line(
        r#"{"taskId":"task_1","from":{"agentId":"codex","model":"large","effort":"high"},"kept":false}"#,
    );
    let lead = Kept {
        thread_id: None,
        agent_id: "codex".to_owned(),
        model: "large".to_owned(),
    };
    assert_eq!(kept().await.unwrap(), lead, "its task is gone");
    beside
        .execute_batch(
            "INSERT INTO threads (id, project_id, task_id, kind, created_at)
              VALUES ('thr_00000000000000000000000000000002', 'proj_00000000000000000000000000000001', 'task_1', 'task',
                '2026-11-01T09:00:00.000Z')",
        )
        .unwrap();
    let thread_id = Some("thr_00000000000000000000000000000002".to_owned());
    assert_eq!(kept().await.unwrap(), Kept { thread_id, ..lead });
    assert_eq!(
        keeps(),
        "task_1 codex large 2026-11-02T09:00:00.000Z; task_2 claude-code opus 2026-11-02T09:00:00.000Z"
    );
    let said: String = beside
        .query_row("SELECT content FROM thread_items", [], |row| row.get(0))
        .unwrap();
    assert!(said.ends_with(r#""kept":true}"#), "{said}");
}
