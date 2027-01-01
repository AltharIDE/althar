//! The search index filled for the tasks that have no row: those an Althar before this one left, closed before it had filled it
//! (`backfill`, packages/runtime/src/store/threads/searchRows.ts).
#![cfg(unix)]

mod support;

use althar_record::json::Json;
use althar_rt_store::Reads;
use althar_rt_store::search_rows::index_missing;

use support::home::{Home, PERSON, PROJECT};

/// How often the store was written to, as SQLite counts it for another connection.
fn version(home: &Home) -> i64 {
    (home.beside)
        .pragma_query_value(None, "data_version", |row| row.get(0))
        .unwrap()
}

#[tokio::test]
async fn each_task_without_a_row_is_given_one_and_nothing_is_written_once_all_have() {
    let home = Home::of(&Json::Null);
    let at = "2026-11-02T08:00:00.000Z";
    let project = format!(
        "INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{at}');
         INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{PROJECT}', 'shop', 'Shop', '{PERSON}', '{at}');"
    );
    home.beside.execute_batch(&project).unwrap();
    // More than one transaction's worth.
    for n in 0..120 {
        let task = format!(
            "INSERT INTO tasks (id, project_id, slug, title, state, created_by_actor_id, created_at)
             VALUES ('task_{n:032}', '{PROJECT}', 'task-{n}', 'Round amount {n}', 'open', '{PERSON}', '{at}')"
        );
        home.beside.execute_batch(&task).unwrap();
    }
    let reads = Reads::new(home.ledger.store().clone());
    index_missing(&home.ledger, &reads).await.unwrap();
    let rows = "SELECT count(*), count(DISTINCT task_id) FROM task_search_rows";
    assert_eq!(home.read(rows).text(), "[[120,120]]");
    // Found by its words, as search finds it.
    let found =
        "SELECT r.task_id FROM task_search s JOIN task_search_rows r ON r.id = s.rowid WHERE task_search MATCH '\"amount 77\"'";
    assert_eq!(home.read(found).text(), format!("[[\"task_{:032}\"]]", 77));
    let before = version(&home);
    index_missing(&home.ledger, &reads).await.unwrap();
    assert_eq!(version(&home), before);
}
