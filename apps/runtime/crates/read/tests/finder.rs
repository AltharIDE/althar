//! Search's index (packages/runtime/tests/read/finder/finderIndex.test.ts): what is marked is read again, what an older
//! profile held fills, and a batch that fails leaves its marks for the next look.

use std::sync::Arc;

use althar_domain::{MovePolicy, SeededRandom, TaskState};
use althar_record::ledger::Statement;
use althar_record::states::tasks::new_task;
use althar_record::{Ledger, Making, Options, Store, WriteError, set, sql};
use althar_rt_read::finder::update;
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, Reads};

async fn home() -> (Reads, Ledger) {
    let store = Store::open(Options::memory()).unwrap();
    let making = Making::random_by(
        Arc::new(|| 1_796_126_400_000),
        MovePolicy::refusing(),
        SeededRandom::new(1),
    );
    let ledger = Ledger::new(store.clone(), making, || {});
    let home = (Reads::new(store), ledger);
    ran(&home, sql!("INSERT INTO devices (id, name, created_at) VALUES ('dev_' || printf('%032d', 1), 'Mac', '2026-12-01T09:00:00.000Z')")).await;
    ran(&home, sql!("INSERT INTO actors (id, kind, display_name, created_at) VALUES ('act_' || printf('%032d', 1), 'person', 'You', '2026-12-01T09:00:00.000Z')")).await;
    ran(&home, sql!("INSERT INTO projects (id, name, slug, ink, created_by_actor_id, created_at)
        VALUES ('proj_' || printf('%032d', 1), 'Meridian', 'meridian', 'rose', 'act_' || printf('%032d', 1), '2026-12-01T09:00:00.000Z')")).await;
    // Forty tasks: more than a batch of what an older profile held.
    let tasks = home.1.write(None, |writing| {
        for number in 1..=40 {
            let columns = set!("tasks";
                "id" => format!("task_{number:032}"),
                "project_id" => format!("proj_{:032}", 1),
                "slug" => format!("task-{number}"),
                "title" => format!("Receipt {number}"),
                "created_by_actor_id" => format!("act_{:032}", 1),
                "created_at" => writing.timestamp()?,
            );
            new_task(writing, TaskState::Open, columns, "tests")?;
            writing.insert(&set!("threads";
                "id" => format!("thr_{number:032}"),
                "project_id" => format!("proj_{:032}", 1),
                "task_id" => format!("task_{number:032}"),
                "kind" => "task".to_owned(),
                "created_at" => writing.timestamp()?,
            ))?;
        }
        Ok::<_, WriteError>(())
    });
    tasks.await.unwrap();
    home
}

async fn ran((_, ledger): &(Reads, Ledger), statement: Statement) {
    ledger
        .write(None, move |writing| {
            writing.run(statement, [])?;
            Ok::<_, WriteError>(())
        })
        .await
        .unwrap();
}

async fn asked((reads, _): &(Reads, Ledger), sql: &'static str) -> Vec<String> {
    let read = reads.run(Lane::Interactive, move |connection| {
        rows(connection, sql, [], |row| row.get(0))
    });
    read.await.unwrap()
}

async fn drain(home: &(Reads, Ledger)) {
    while update(&home.0, &home.1).await.unwrap() {}
}

const TITLES: &str = "SELECT title FROM finder_rows WHERE source = 'task' ORDER BY source_id";

#[tokio::test]
async fn fills_with_what_was_there_and_follows_edits() {
    let home = home().await;
    drain(&home).await;
    assert_eq!(asked(&home, TITLES).await.len(), 40);
    assert_eq!(
        asked(
            &home,
            "SELECT source FROM finder_progress WHERE done = 1 ORDER BY source"
        )
        .await,
        ["conversation", "link", "note", "said", "task"]
    );
    ran(
        &home,
        sql!("UPDATE tasks SET title = 'Payment' WHERE slug = 'task-1'"),
    )
    .await;
    assert_eq!(asked(&home, TITLES).await[0], "Receipt 1");
    drain(&home).await;
    assert_eq!(asked(&home, TITLES).await[0], "Payment");
    assert!(
        asked(&home, "SELECT source FROM finder_dirty")
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn leaves_what_failed_marked_for_the_next_look() {
    let home = home().await;
    drain(&home).await;
    ran(&home, sql!("CREATE TRIGGER fail_finder_batch BEFORE INSERT ON finder_rows BEGIN SELECT raise(ABORT, 'test write failure'); END")).await;
    ran(
        &home,
        sql!("UPDATE tasks SET title = 'Payment' WHERE slug = 'task-1'"),
    )
    .await;
    assert!(update(&home.0, &home.1).await.is_err());
    assert_eq!(
        asked(&home, "SELECT source FROM finder_dirty").await.len(),
        1
    );
    assert_eq!(asked(&home, TITLES).await[0], "Receipt 1");
    ran(&home, sql!("DROP TRIGGER fail_finder_batch")).await;
    drain(&home).await;
    assert_eq!(asked(&home, TITLES).await[0], "Payment");
}
