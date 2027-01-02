//! The writer and the readers, as the TypeScript store's (`tests/database/readLane.test.ts`): a transaction commits
//! whole or not at all, a reader reads what was committed and never waits for the writer, and a lane holds thirty-two
//! reads, eight of them at its thread at once.

// A test may start a bare task: the rule is the runtime's, whose work a test waits for by name.
#![allow(clippy::disallowed_methods)]

use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use althar_record::rusqlite::{self, ErrorCode};
use althar_record::{Lane, Options, Store, StoreError, Version};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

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

/// A gate a job waits at until the test opens it, or drops it, as a test that fails does: a job held at one never
/// outlives its test, so a failure is reported rather than left waiting for a thread that never ends.
fn gate() -> (mpsc::Sender<()>, impl FnOnce() + Send) {
    let (open, gate) = mpsc::channel::<()>();
    (open, move || {
        let _ = gate.recv();
    })
}

/// How long a test waits for a job it started to say it has.
const STARTS: Duration = Duration::from_secs(10);

#[tokio::test]
async fn a_reader_reads_while_the_writer_holds_a_transaction() {
    let (_folder, store) = file_store();
    add_person(&store).await.unwrap();
    let (started, has_started) = oneshot::channel::<()>();
    let (open, wait) = gate();
    let writing = store.clone();
    let writer = tokio::spawn(async move {
        writing
            .write(move |transaction| {
                transaction.execute("DELETE FROM actors", [])?;
                let _ = started.send(());
                wait();
                Ok::<_, StoreError>(())
            })
            .await
    });
    tokio::time::timeout(STARTS, has_started)
        .await
        .unwrap()
        .unwrap();
    // The writer holds its transaction: the reader reads what was committed, without waiting for it.
    let read = tokio::time::timeout(Duration::from_secs(2), people(&store, Lane::Interactive))
        .await
        .unwrap();
    assert_eq!(read, 1);
    drop(open);
    writer.await.unwrap().unwrap();
    assert_eq!(people(&store, Lane::Interactive).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lane_holds_thirty_two_reads_and_one_past_waits() {
    let (_folder, store) = file_store();
    let (open, wait) = gate();
    // The first read holds the lane's thread until the gate opens: the others come once it does.
    let (started, has_started) = oneshot::channel::<()>();
    let holding = {
        let store = store.clone();
        tokio::spawn(async move {
            store
                .read(Lane::Background, move |connection| {
                    let _ = started.send(());
                    wait();
                    connection.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
                })
                .await
        })
    };
    tokio::time::timeout(STARTS, has_started)
        .await
        .unwrap()
        .unwrap();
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
    let deadline = Instant::now() + STARTS;
    while store.held(Lane::Background) < 32 {
        assert!(
            Instant::now() < deadline,
            "the lane holds {}",
            store.held(Lane::Background)
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The nine past those wait for room: the lane holds no more.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(store.held(Lane::Background), 32);
    // The other lane isn't held up by this one.
    assert_eq!(people(&store, Lane::Interactive).await, 0);
    drop(open);
    assert_eq!(holding.await.unwrap().unwrap(), 1);
    for (n, read) in reads.into_iter().enumerate() {
        assert_eq!(read.await.unwrap().unwrap(), i64::try_from(n).unwrap());
    }
    assert_eq!(store.held(Lane::Background), 0);
}

/// A read of `n`, which notes that it ran.
fn noted(store: &Store, n: i64, ran: &Arc<Mutex<Vec<i64>>>) -> JoinHandle<Result<i64, StoreError>> {
    let (store, ran) = (store.clone(), ran.clone());
    tokio::spawn(async move {
        let read = store.read(Lane::Background, move |connection| {
            ran.lock().unwrap().push(n);
            connection.query_row("SELECT ?1", [n], |row| row.get::<_, i64>(0))
        });
        read.await
    })
}

#[tokio::test]
async fn a_read_given_up_as_it_runs_or_waits_leaves_the_lane_to_the_rest() {
    let (_folder, store) = file_store();
    let (open, wait) = gate();
    let (started, has_started) = oneshot::channel::<()>();
    let slow = {
        let store = store.clone();
        tokio::spawn(async move {
            let read = store.read(Lane::Background, move |connection| {
                let _ = started.send(());
                wait();
                connection.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            });
            read.await
        })
    };
    let begun = tokio::time::timeout(STARTS, has_started);
    begun.await.unwrap().unwrap();
    // Seven are at the lane's thread behind the slow one, and the two after wait in the lane.
    let ran = Arc::new(Mutex::new(Vec::new()));
    let mut reads = Vec::new();
    for n in 2..=10 {
        reads.push(noted(&store, n, &ran));
        let deadline = Instant::now() + STARTS;
        while store.held(Lane::Background) < usize::try_from(n).unwrap() {
            assert!(Instant::now() < deadline, "the lane never held {n}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
    // Given up: the slow one while it runs, the second at the thread, and the ninth still in the lane.
    slow.abort();
    assert!(slow.await.unwrap_err().is_cancelled());
    for at in [7, 0] {
        let given_up = reads.remove(at);
        given_up.abort();
        assert!(given_up.await.unwrap_err().is_cancelled());
    }
    drop(open);
    let mut answers = Vec::new();
    for read in reads {
        answers.push(read.await.unwrap().unwrap());
    }
    assert_eq!(answers, [3, 4, 5, 6, 7, 8, 10]);
    // Neither given up before its turn was ever read, and the lane has its whole room again.
    assert_eq!(*ran.lock().unwrap(), answers);
    assert_eq!(noted(&store, 11, &ran).await.unwrap().unwrap(), 11);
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

#[tokio::test]
async fn a_store_whose_last_handle_a_transaction_drops_closes_and_lets_the_profile_go() {
    let folder = tempfile::tempdir().unwrap();
    let database = folder.path().join("althar.sqlite");
    let store = Store::open(Options::file(&database)).unwrap();
    let inside = store.clone();
    let (started, has_started) = oneshot::channel::<()>();
    let (dropped, has_dropped) = oneshot::channel::<()>();
    let (go, wait_to_drop) = gate();
    let (finish, wait_to_finish) = gate();
    let caller = store.clone();
    let writing = tokio::spawn(async move {
        caller
            .write(move |_| {
                let _ = started.send(());
                wait_to_drop();
                // Every other handle has gone: this is the last, dropped on the writer's own thread.
                drop(inside);
                let _ = dropped.send(());
                wait_to_finish();
                Ok::<_, StoreError>(())
            })
            .await
    });
    tokio::time::timeout(STARTS, has_started)
        .await
        .unwrap()
        .unwrap();
    writing.abort();
    assert!(writing.await.unwrap_err().is_cancelled());
    drop(store);
    drop(go);
    tokio::time::timeout(STARTS, has_dropped)
        .await
        .unwrap()
        .unwrap();
    // The transaction hasn't ended, so the writer's connection is open: the profile is still held.
    assert!(matches!(
        Store::open(Options::file(&database)),
        Err(althar_record::OpenError::DatabaseInUse { .. })
    ));
    drop(finish);
    // Once the writer's thread has let go of it, the profile opens again.
    let deadline = Instant::now() + STARTS;
    loop {
        match Store::open(Options::file(&database)) {
            Ok(_) => break,
            Err(althar_record::OpenError::DatabaseInUse { .. }) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(other) => panic!("{other}"),
        }
    }
}
