//! The writer and the readers, as the TypeScript store's (`tests/database/readLane.test.ts`): a transaction commits
//! whole or not at all, a reader reads what was committed and never waits for the writer, and a lane holds thirty-two
//! reads, eight of them at its thread at once.

use std::sync::{Arc, Barrier};
use std::time::Duration;

use althar_record::rusqlite::{self, ErrorCode};
use althar_record::{Lane, Options, Store, StoreError, Version};

const PERSON: &str = "act_0123456789abcdef0123456789abcdef";
const AT: &str = "2026-12-20T10:00:00.000Z";

fn file_store() -> (tempfile::TempDir, Store) {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(Options::file(folder.path().join("althar.sqlite"))).unwrap();
    (folder, store)
}

async fn people(store: &Store, lane: Lane) -> i64 {
    store
        .read(lane, |connection| {
            connection.query_row("SELECT count(*) FROM actors", [], |row| row.get(0))
        })
        .await
        .unwrap()
}

async fn add_person(store: &Store) -> Result<(), StoreError> {
    store
        .write(|transaction| {
            transaction.execute(
                "INSERT INTO actors (id, kind, display_name, agent_id, created_at) VALUES (?1, 'person', 'You', NULL, ?2)",
                [PERSON, AT],
            )?;
            Ok(())
        })
        .await
}

#[tokio::test]
async fn a_write_commits_whole_or_not_at_all() {
    let (_folder, store) = file_store();
    // Refused part way: the row before the refusal goes with it.
    let refused = store
        .write(|transaction| {
            transaction.execute(
                "INSERT INTO actors (id, kind, display_name, agent_id, created_at) VALUES (?1, 'person', 'You', NULL, ?2)",
                [PERSON, AT],
            )?;
            transaction.execute("INSERT INTO actors (id) VALUES ('not an id')", [])?;
            Ok::<_, StoreError>(())
        })
        .await;
    assert!(matches!(refused, Err(StoreError::Sqlite(_))));
    assert_eq!(people(&store, Lane::Interactive).await, 0);

    add_person(&store).await.unwrap();
    assert_eq!(people(&store, Lane::Interactive).await, 1);
    assert_eq!(people(&store, Lane::Background).await, 1);
}

#[tokio::test]
async fn foreign_keys_are_on_for_the_writer() {
    let (_folder, store) = file_store();
    let refused = store
        .write(|transaction| {
            transaction.execute(
                "INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES ('proj_0123456789abcdef0123456789abcdef', 'P', 'p', ?1, ?2)",
                [PERSON, AT],
            )?;
            Ok::<_, StoreError>(())
        })
        .await;
    match refused {
        Err(StoreError::Sqlite(error)) => assert_eq!(
            error.sqlite_error_code(),
            Some(ErrorCode::ConstraintViolation)
        ),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_panic_in_a_transaction_rolls_it_back_and_the_writer_goes_on() {
    let (_folder, store) = file_store();
    let writing = store.clone();
    let panicked = tokio::spawn(async move {
        writing
            .write(|transaction| {
                transaction.execute(
                    "INSERT INTO actors (id, kind, display_name, agent_id, created_at) VALUES (?1, 'person', 'You', NULL, ?2)",
                    [PERSON, AT],
                )?;
                panic!("in the transaction");
                #[allow(unreachable_code)]
                Ok::<_, StoreError>(())
            })
            .await
    })
    .await;
    assert!(panicked.unwrap_err().is_panic());
    assert_eq!(people(&store, Lane::Interactive).await, 0);
    add_person(&store).await.unwrap();
    assert_eq!(people(&store, Lane::Interactive).await, 1);
}

#[tokio::test]
async fn a_reader_cannot_write() {
    let (_folder, store) = file_store();
    let refused = store
        .read(Lane::Background, |connection| {
            connection.execute("DELETE FROM actors", [])
        })
        .await;
    assert!(matches!(refused, Err(StoreError::Sqlite(_))));

    let memory = Store::open(Options::memory()).unwrap();
    let refused = memory
        .read(Lane::Background, |connection| {
            connection.execute("DELETE FROM actors", [])
        })
        .await;
    assert!(matches!(refused, Err(StoreError::Sqlite(_))));
    // query_only is off again for the writer.
    add_person(&memory).await.unwrap();
    assert_eq!(people(&memory, Lane::Interactive).await, 1);
}

#[tokio::test]
async fn the_version_moves_only_with_a_commit() {
    let (_folder, store) = file_store();
    let first = store.version(Lane::Interactive).await.unwrap();
    assert_eq!(store.version(Lane::Interactive).await.unwrap(), first);
    assert!(matches!(
        first,
        Version::Lane {
            lane: Lane::Interactive,
            connection: 1,
            ..
        }
    ));
    assert!(first.to_string().starts_with("interactive 1 "), "{first}");
    add_person(&store).await.unwrap();
    assert_ne!(store.version(Lane::Interactive).await.unwrap(), first);

    let memory = Store::open(Options::memory()).unwrap();
    let before = memory.version(Lane::Interactive).await.unwrap();
    add_person(&memory).await.unwrap();
    assert_ne!(memory.version(Lane::Interactive).await.unwrap(), before);
}

#[tokio::test]
async fn a_reader_reads_while_the_writer_holds_a_transaction() {
    let (_folder, store) = file_store();
    add_person(&store).await.unwrap();
    let inside = Arc::new(Barrier::new(2));
    let done = Arc::new(Barrier::new(2));
    let writing = store.clone();
    let (held, finished) = (Arc::clone(&inside), Arc::clone(&done));
    let writer = tokio::spawn(async move {
        writing
            .write(move |transaction| {
                transaction.execute("DELETE FROM actors", [])?;
                held.wait();
                finished.wait();
                Ok::<_, StoreError>(())
            })
            .await
    });
    let blocking = Arc::clone(&inside);
    tokio::task::spawn_blocking(move || blocking.wait())
        .await
        .unwrap();
    // The writer holds its transaction: the reader reads what was committed, without waiting for it.
    let read = tokio::time::timeout(Duration::from_secs(2), people(&store, Lane::Interactive))
        .await
        .unwrap();
    assert_eq!(read, 1);
    tokio::task::spawn_blocking(move || done.wait())
        .await
        .unwrap();
    writer.await.unwrap().unwrap();
    assert_eq!(people(&store, Lane::Interactive).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_holds_thirty_two_reads_and_one_past_waits() {
    let (_folder, store) = file_store();
    let gate = Arc::new(Barrier::new(2));
    // The first read holds the lane's thread until the gate opens.
    let holding = {
        let (store, gate) = (store.clone(), Arc::clone(&gate));
        tokio::spawn(async move {
            store
                .read(Lane::Background, move |connection| {
                    gate.wait();
                    connection.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
                })
                .await
        })
    };
    let mut reads = Vec::new();
    for n in 0..40_i64 {
        let store = store.clone();
        reads.push(tokio::spawn(async move {
            store
                .read(Lane::Background, move |connection| {
                    connection.query_row("SELECT ?1", [n], |row| row.get::<_, i64>(0))
                })
                .await
        }));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(store.held(Lane::Background), 32);
    // The other lane isn't held up by this one.
    assert_eq!(people(&store, Lane::Interactive).await, 0);
    tokio::task::spawn_blocking(move || gate.wait())
        .await
        .unwrap();
    assert_eq!(holding.await.unwrap().unwrap(), 1);
    for (n, read) in reads.into_iter().enumerate() {
        assert_eq!(read.await.unwrap().unwrap(), i64::try_from(n).unwrap());
    }
    assert_eq!(store.held(Lane::Background), 0);
}

#[tokio::test]
async fn a_read_that_panics_leaves_the_lane_reading() {
    let (_folder, store) = file_store();
    let reading = store.clone();
    let panicked = tokio::spawn(async move {
        reading
            .read(Lane::Interactive, |_| -> rusqlite::Result<()> {
                panic!("in a read")
            })
            .await
    })
    .await;
    assert!(panicked.unwrap_err().is_panic());
    assert_eq!(people(&store, Lane::Interactive).await, 0);
    // Its connection was opened again.
    assert!(matches!(
        store.version(Lane::Interactive).await.unwrap(),
        Version::Lane { connection: 2, .. }
    ));
}
