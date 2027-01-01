//! The private worker ledger (packages/runtime/tests/api/workerWorkspace/workerStore.test.ts).

#[cfg(unix)]
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::clock::SteppedClock;
use althar_rt_workers::ledger::{Command, Ended, LEASE, Ledger, LedgerError, Run, RunEnd, Seen};
use rusqlite::Connection;

const KEY: &str = "key:a";
const OTHER_KEY: &str = "key:b";

fn id(prefix: &str, digit: char) -> String {
    format!("{prefix}_{}", digit.to_string().repeat(32))
}

struct Home {
    profile: tempfile::TempDir,
    clock: SteppedClock,
}

impl Home {
    fn new() -> Self {
        let profile = tempfile::tempdir().unwrap();
        Self {
            profile,
            clock: SteppedClock::at(10_000),
        }
    }

    fn open(&self) -> Ledger {
        Ledger::open(self.profile.path(), &id("home", '1'), self.clock.shared()).unwrap()
    }

    /// The ledger's file, as another program has it open.
    fn beside(&self) -> Connection {
        let connection =
            Connection::open(self.profile.path().join("workers/ledger.sqlite")).unwrap();
        connection.busy_timeout(Duration::ZERO).unwrap();
        connection
    }

    async fn goes_by(&self, millis: u64) {
        self.clock.advance(Duration::from_millis(millis)).await;
    }
}

fn run(digit: char) -> Run {
    Run {
        run_id: id("war", digit),
        project_id: id("proj", '4'),
        provider_id: "codex".to_owned(),
        folder_id: id("ws", '5'),
    }
}

fn said<T: std::fmt::Debug>(refused: Result<T, LedgerError>) -> String {
    refused.unwrap_err().to_string()
}

#[test]
fn a_run_is_its_workers_across_restarts_until_that_worker_says_it_ended() {
    let home = Home::new();
    let (run, journal) = (run('3'), id("wjn", '6'));
    let ledger = home.open();
    let worker = ledger.enroll(KEY, None).unwrap();
    let other = ledger.enroll(OTHER_KEY, None).unwrap();
    // Neither before it has a journal, nor for a project it may not work on.
    assert!(!ledger.begin(&worker, &run).unwrap());
    assert!(
        ledger.bind(&worker, &journal).unwrap() && ledger.bind(&other, &id("wjn", '7')).unwrap()
    );
    assert!(!ledger.begin(&worker, &run).unwrap());
    for (key, its) in [(KEY, &worker), (OTHER_KEY, &other)] {
        assert_eq!(ledger.enroll(key, Some(&run.project_id)).unwrap(), *its);
    }
    assert!(ledger.permits(&worker, &run.project_id).unwrap());
    assert!(ledger.begin(&worker, &run).unwrap());
    assert!(ledger.permits_run(&worker, &run.run_id).unwrap());
    assert!(!ledger.permits_run(&other, &run.run_id).unwrap());
    assert!(said(ledger.enqueue(&worker, None)).contains("no outstanding"));
    // Taken from it, and given back: the run it had then isn't.
    ledger.unassign(&worker, &run.project_id).unwrap();
    assert!(!ledger.permits(&worker, &run.project_id).unwrap());
    ledger.enroll(KEY, Some(&run.project_id)).unwrap();
    drop(ledger);

    let ledger = home.open();
    assert_eq!(
        ledger.outstanding(&worker).unwrap(),
        std::slice::from_ref(&run)
    );
    assert!(ledger.keep_folder(&run.run_id, "{}").unwrap());
    assert_eq!(
        ledger.folder_of(&worker, &run.run_id).unwrap().as_deref(),
        Some("{}")
    );
    assert_eq!(ledger.folder_of(&other, &run.run_id).unwrap(), None);
    assert!(ledger.permits(&worker, &run.project_id).unwrap());
    assert!(!ledger.permits_run(&worker, &run.run_id).unwrap());
    assert!(
        !ledger.bind(&worker, &id("wjn", '8')).unwrap() && ledger.bind(&worker, &journal).unwrap()
    );
    let replaced = Run {
        run_id: id("war", '9'),
        ..run.clone()
    };
    assert!(!ledger.begin(&other, &replaced).unwrap());
    assert!(
        !ledger
            .finish(&other, &run.run_id, RunEnd::Stopped, None)
            .unwrap()
    );
    // One its worker stopped keeping is said so past its end, until its task opens again.
    ledger.lose_folder(&run.run_id).unwrap();
    assert!(
        ledger
            .finish(&worker, &run.run_id, RunEnd::Stopped, None)
            .unwrap()
    );
    assert!(ledger.outstanding(&worker).unwrap().is_empty());
    assert!(ledger.ran_here(&worker, &run.folder_id).unwrap());
    assert!(!ledger.ran_here(&other, &run.folder_id).unwrap());
    let lost = ledger.lost_folders().unwrap();
    assert_eq!((lost.len(), &lost[0].worker_id), (1, &worker));
    ledger.drop_folder(&run.run_id).unwrap();
    assert!(ledger.lost_folders().unwrap().is_empty());
    assert!(ledger.begin(&other, &replaced).unwrap());
}

#[tokio::test]
async fn one_grant_is_made_of_an_attempt_however_many_ask_and_only_to_its_worker() {
    let home = Home::new();
    let (first, other) = (home.open(), home.open());
    let worker = first.enroll(KEY, None).unwrap();
    assert_eq!(other.enroll(KEY, None).unwrap(), worker);
    assert_eq!(
        other.worker_for(KEY).unwrap().as_deref(),
        Some(worker.as_str())
    );
    let stranger = other.enroll(OTHER_KEY, None).unwrap();
    assert!(first.next(&stranger, false).unwrap().is_none());
    assert!(said(first.enqueue("missing", None)).contains("no outstanding"));
    let attempt = first.enqueue(&worker, None).unwrap();
    assert!(said(other.enqueue(&worker, None)).contains("no outstanding"));
    let offer = first.next(&worker, false).unwrap().unwrap();
    assert_eq!(
        (offer.attempt_id.as_str(), offer.claimable_for),
        (attempt.as_str(), LEASE)
    );
    home.goes_by(200).await;
    assert_eq!(
        other.next(&worker, false).unwrap().unwrap().claimable_for,
        14_800
    );
    let fence = offer.fence.as_str();
    assert_eq!(first.claim(&stranger, &attempt, fence, LEASE).unwrap(), 0);
    assert_eq!(first.claim(&worker, &attempt, "wrong", LEASE).unwrap(), 0);
    let ends = |ledger: &Ledger, worker: &str, fence: &str| {
        ledger
            .complete(worker, &attempt, fence, Ended::Succeeded, b"Linux\n")
            .unwrap()
    };
    assert!(!ends(&first, &worker, fence));
    assert_eq!(
        other.claim(&worker, &attempt, fence, LEASE).unwrap(),
        14_800
    );
    assert_eq!(first.claim(&worker, &attempt, fence, LEASE).unwrap(), 0);
    assert_eq!(
        first.next(&worker, false).unwrap().unwrap().claimable_for,
        0
    );
    assert!(!ends(&first, &stranger, fence) && !ends(&first, &worker, "wrong"));
    assert!(ends(&other, &worker, fence) && !ends(&first, &worker, fence));
    let result = first.result(&attempt).unwrap();
    assert_eq!(
        (result.state.as_str(), result.output.as_deref()),
        ("succeeded", Some("Linux\n"))
    );
    assert!(said(first.result("missing")).contains("No worker run"));
    let clock = Arc::new(home.clock.clone());
    let elsewhere = Ledger::open(home.profile.path(), &id("home", '2'), clock);
    assert!(said(elsewhere.map(drop)).contains("another workspace"));
}

#[test]
fn a_projects_command_goes_only_to_a_worker_that_takes_them_and_is_cancelled_once() {
    let home = Home::new();
    let (ledger, operator) = (home.open(), home.open());
    let worker = ledger.enroll(KEY, None).unwrap();
    let command = Command {
        project_id: id("proj", '1'),
        name: "check".to_owned(),
    };
    assert!(said(operator.cancel(&id("wpr", 'f'))).contains("No project run"));
    let queued = operator.enqueue(&worker, Some(&command)).unwrap();
    assert!(ledger.next(&worker, false).unwrap().is_none());
    assert_eq!(
        operator.cancel(&queued).unwrap(),
        ("cancelled".to_owned(), false)
    );
    assert!(ledger.next(&worker, true).unwrap().is_none());

    let attempt = operator.enqueue(&worker, Some(&command)).unwrap();
    let offer = ledger.next(&worker, true).unwrap().unwrap();
    assert_eq!(offer.command, Some(command.clone()));
    let fence = offer.fence.as_str();
    assert!(ledger.claim(&worker, &attempt, fence, 2000).unwrap() > 0);
    let cancels = || {
        ledger
            .complete(&worker, &attempt, fence, Ended::Cancelled, b"")
            .unwrap()
    };
    assert!(!cancels());
    assert_eq!(
        operator.cancel(&attempt).unwrap(),
        ("claimed".to_owned(), true)
    );
    assert!(
        !ledger
            .cancellation_requested(&worker, &attempt, "other")
            .unwrap()
    );
    assert!(
        ledger
            .cancellation_requested(&worker, &attempt, fence)
            .unwrap()
    );
    assert_eq!(ledger.renew(&worker, &attempt, fence, 2000).unwrap(), 0);
    assert!(cancels());
    assert_eq!(ledger.result(&attempt).unwrap().state, "cancelled");
}

#[test]
fn a_write_another_connection_holds_up_says_so_and_wrote_nothing() {
    let home = Home::new();
    let ledger = home.open();
    let run = run('3');
    let worker = ledger.enroll(KEY, Some(&run.project_id)).unwrap();
    let reader = home.beside();
    // As an operator's command holds the ledger while it reads it: the workspace's write can't commit meanwhile.
    let held = |write: &dyn Fn() -> Result<bool, LedgerError>| {
        reader
            .execute_batch("BEGIN; SELECT count(*) FROM worker_enrollment;")
            .unwrap();
        let mut read = reader.prepare("SELECT id FROM worker_enrollment").unwrap();
        let mut rows = read.query([]).unwrap();
        assert!(rows.next().unwrap().is_some());
        let refused = write().unwrap_err();
        drop(rows);
        drop(read);
        reader.execute_batch("COMMIT").unwrap();
        assert!(refused.is_busy(), "{refused}");
    };
    let journal = id("wjn", '6');
    held(&|| ledger.bind(&worker, &journal));
    assert!(!ledger.begin(&worker, &run).unwrap());
    assert!(ledger.bind(&worker, &journal).unwrap());
    held(&|| ledger.begin(&worker, &run));
    assert!(ledger.outstanding(&worker).unwrap().is_empty());
    assert!(ledger.begin(&worker, &run).unwrap());
    assert!(
        ledger
            .finish(&worker, &run.run_id, RunEnd::Exited, Some(0))
            .unwrap()
    );
    held(&|| ledger.enqueue(&worker, None).map(|_| true));
    assert!(ledger.next(&worker, true).unwrap().is_none());
    let attempt = ledger.enqueue(&worker, None).unwrap();
    held(&|| ledger.next(&worker, true).map(|_| true));
    assert_eq!(ledger.result(&attempt).unwrap().state, "queued");
    let fence = ledger.next(&worker, true).unwrap().unwrap().fence;
    held(&|| ledger.claim(&worker, &attempt, &fence, 2000).map(|_| true));
    assert_eq!(ledger.result(&attempt).unwrap().state, "offered");
    assert!(ledger.claim(&worker, &attempt, &fence, 2000).unwrap() > 0);
}

#[test]
fn a_runs_end_and_the_folder_it_kept_are_recorded_together_or_neither() {
    let home = Home::new();
    let ledger = home.open();
    let run = run('3');
    let worker = ledger.enroll(KEY, Some(&run.project_id)).unwrap();
    assert!(ledger.bind(&worker, &id("wjn", '6')).unwrap() && ledger.begin(&worker, &run).unwrap());
    assert!(ledger.keep_folder(&run.run_id, "{}").unwrap());
    let other = home.beside();
    let held = "CREATE TRIGGER held BEFORE DELETE ON agent_worker_folder BEGIN SELECT RAISE(ABORT, 'The folder is held.'); END";
    other.execute_batch(held).unwrap();
    let finish = || ledger.finish(&worker, &run.run_id, RunEnd::Exited, Some(0));
    assert!(said(finish()).contains("The folder is held."));
    assert_eq!(ledger.outstanding(&worker).unwrap().len(), 1);
    assert!(ledger.folder_of(&worker, &run.run_id).unwrap().is_some());
    other.execute_batch("DROP TRIGGER held").unwrap();
    assert!(finish().unwrap());
    assert!(ledger.outstanding(&worker).unwrap().is_empty());
}

#[tokio::test]
async fn a_lease_ends_in_its_time_and_a_worker_removed_loses_what_it_was_at() {
    let home = Home::new();
    let ledger = home.open();
    let worker = ledger.enroll(KEY, None).unwrap();
    let stranger = ledger.enroll(OTHER_KEY, None).unwrap();
    let attempt = ledger.enqueue(&worker, None).unwrap();
    let fence = ledger.next(&worker, false).unwrap().unwrap().fence;
    let renews =
        |worker: &str, fence: &str, most| ledger.renew(worker, &attempt, fence, most).unwrap();
    assert_eq!(renews(&worker, &fence, 2000), 0);
    assert_eq!(ledger.claim(&worker, &attempt, &fence, 2000).unwrap(), 2000);
    home.goes_by(1000).await;
    assert_eq!(
        (
            renews(&stranger, &fence, 2000),
            renews(&worker, "wrong", 2000)
        ),
        (0, 0)
    );
    assert_eq!(renews(&worker, &fence, 3000), 2000);
    home.goes_by(1000).await;
    assert_eq!(renews(&worker, &fence, 300), 300);
    home.goes_by(300).await;
    assert_eq!(renews(&worker, &fence, 2000), 0);
    assert!(
        ledger
            .complete(&worker, &attempt, &fence, Ended::Unknown, b"")
            .unwrap()
    );

    // An offer nobody claimed in its time.
    let attempt = ledger.enqueue(&worker, None).unwrap();
    let fence = ledger.next(&worker, false).unwrap().unwrap().fence;
    home.goes_by(LEASE as u64).await;
    assert_eq!(ledger.claim(&worker, &attempt, &fence, LEASE).unwrap(), 0);
    assert_eq!(
        ledger.next(&worker, false).unwrap().unwrap().claimable_for,
        0
    );
    assert!(
        ledger
            .complete(&worker, &attempt, &fence, Ended::Unknown, b"")
            .unwrap()
    );

    let attempt = ledger.enqueue(&worker, None).unwrap();
    let fence = ledger.next(&worker, false).unwrap().unwrap().fence;
    assert_eq!(
        ledger.claim(&worker, &attempt, &fence, LEASE).unwrap(),
        LEASE
    );
    assert!(said(ledger.revoke("missing")).contains("No worker"));
    ledger.revoke(&worker).unwrap();
    assert!(ledger.worker_for(KEY).unwrap().is_none() && ledger.is_removed(KEY).unwrap());
    assert_eq!(ledger.renew(&worker, &attempt, &fence, 2000).unwrap(), 0);
    assert!(said(ledger.enroll(KEY, None)).contains("revoked"));
    assert!(
        !ledger
            .complete(&worker, &attempt, &fence, Ended::Succeeded, b"")
            .unwrap()
    );
    assert_eq!(ledger.result(&attempt).unwrap().state, "unknown");
    // Added again by the person, it is a new worker for the same key.
    assert_ne!(
        ledger.enroll_named(KEY, "hermes-box", None).unwrap(),
        worker
    );
}

#[tokio::test]
async fn an_attempts_output_is_kept_byte_for_byte_where_it_goes_on_from_what_is_kept() {
    let home = Home::new();
    let ledger = home.open();
    let worker = ledger.enroll(KEY, None).unwrap();
    let stranger = ledger.enroll(OTHER_KEY, None).unwrap();
    let attempt = ledger.enqueue(&worker, None).unwrap();
    let fence = ledger.next(&worker, false).unwrap().unwrap().fence;
    let append = |worker: &str, fence: &str, offset, output: &[u8]| {
        ledger
            .append_log(worker, &attempt, fence, offset, output)
            .unwrap()
    };
    assert!(!append(&worker, &fence, 0, &[0xe2, 0]));
    ledger.claim(&worker, &attempt, &fence, 2000).unwrap();
    assert!(!append(&stranger, &fence, 0, &[1]) && !append(&worker, "wrong", 0, &[1]));
    assert!(!append(&worker, &fence, 1, &[1]) && !append(&worker, &fence, 1024, &[1]));
    assert!(!append(&worker, &fence, 0, &[0; 257]) && !append(&worker, &fence, 0, &[]));
    assert!(append(&worker, &fence, 0, &[0xe2, 0]) && !append(&worker, &fence, 0, &[0xe2, 0]));
    assert!(append(&worker, &fence, 2, &[0x80, 0xff]));
    let log = ledger.log(&attempt, 1).unwrap();
    assert_eq!((log.next_offset, log.bytes), (4, vec![0, 0x80, 0xff]));
    assert!(said(ledger.log(&attempt, 5)).contains("outside"));
    home.goes_by(2000).await;
    assert!(!append(&worker, &fence, 4, &[1]));
    ledger.revoke(&worker).unwrap();
    drop(ledger);
    let log = home.open().log(&attempt, 4).unwrap();
    assert_eq!((log.state.as_str(), log.bytes.len()), ("unknown", 0));
}

#[tokio::test]
async fn workers_are_listed_as_enrolled_with_when_each_was_last_seen() {
    let home = Home::new();
    let ledger = home.open();
    let by_command = ledger.enroll(KEY, Some(&id("proj", '4'))).unwrap();
    ledger.enroll(KEY, Some(&id("proj", '3'))).unwrap();
    let named = ledger
        .enroll_named(OTHER_KEY, "hermes-box", Some("me@hermes"))
        .unwrap();
    let seen = |ledger: &Ledger| {
        ledger
            .workers()
            .unwrap()
            .into_iter()
            .map(|one| one.seen)
            .collect::<Vec<_>>()
    };
    let workers = ledger.workers().unwrap();
    assert_eq!(workers[0].worker_id, by_command);
    assert_eq!(workers[0].project_ids, [id("proj", '3'), id("proj", '4')]);
    assert_eq!(
        (workers[1].name.as_deref(), workers[1].ssh.as_deref()),
        (Some("hermes-box"), Some("me@hermes"))
    );
    // Nothing is known of one enrolled by command; one the person added has never connected.
    assert_eq!(seen(&ledger), [None, Some(None)]);
    home.goes_by(1000).await;
    ledger.connected(&named).unwrap();
    home.goes_by(4000).await;
    // Leaving again keeps when it first left; connecting again starts over.
    ledger.left(&named).unwrap();
    home.goes_by(1000).await;
    ledger.left(&named).unwrap();
    let left = Seen {
        connected_at: 11_000,
        left_at: Some(15_000),
    };
    assert_eq!(seen(&ledger)[1], Some(Some(left)));
    ledger.connected(&named).unwrap();
    let back = Seen {
        connected_at: 16_000,
        left_at: None,
    };
    assert_eq!(seen(&ledger)[1], Some(Some(back)));
    // Renamed as it is added again, its address kept where none is said.
    assert_eq!(ledger.enroll_named(OTHER_KEY, "", None).unwrap(), named);
    let again = &ledger.workers().unwrap()[1];
    assert_eq!(
        (again.name.as_deref(), again.ssh.as_deref()),
        (Some("Worker"), Some("me@hermes"))
    );
    ledger.assign(&by_command, &[id("proj", '7')]).unwrap();
    assert_eq!(ledger.workers().unwrap()[0].project_ids, [id("proj", '7')]);
    assert!(said(ledger.assign(&by_command, &["proj_x".to_owned()])).contains("Choose projects"));
    ledger.revoke(&named).unwrap();
    ledger.connected(&named).unwrap();
    assert_eq!(ledger.workers().unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn a_ledger_others_may_read_or_by_another_name_too_is_refused() {
    use std::os::unix::fs::PermissionsExt as _;

    let home = Home::new();
    drop(home.open());
    let kept = home.profile.path().join("workers/ledger.sqlite");
    let mode =
        |mode| std::fs::set_permissions(&kept, std::fs::Permissions::from_mode(mode)).unwrap();
    let opens =
        |profile: &Path| Ledger::open(profile, &id("home", '1'), home.clock.shared()).map(drop);
    mode(0o644);
    assert!(said(opens(home.profile.path())).contains("private file"));
    mode(0o600);
    let other = Home::new();
    std::fs::create_dir(other.profile.path().join("workers")).unwrap();
    std::fs::hard_link(&kept, other.profile.path().join("workers/ledger.sqlite")).unwrap();
    assert!(said(opens(other.profile.path())).contains("private file"));
    let invalid = Ledger::open(home.profile.path(), "invalid", home.clock.shared());
    assert!(said(invalid.map(drop)).contains("initialized workspace"));
}

/// The tables the TypeScript makes (`apps/runtime/compare/workerLedger.test.ts`): either runtime opens a ledger the other made.
#[test]
fn its_tables_are_the_typescripts() {
    let home = Home::new();
    drop(home.open());
    let vectors = include_str!("vectors/ledger.json");
    let vectors: Vec<serde_json::Value> = serde_json::from_str(vectors).unwrap();
    let theirs: Vec<(&str, &str)> = (vectors.iter())
        .map(|one| {
            (
                one["name"].as_str().unwrap(),
                one["output"].as_str().unwrap(),
            )
        })
        .collect();
    let made = home.beside();
    let sql = "SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name";
    let mut read = made.prepare(sql).unwrap();
    let ours = read
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    let ours: Vec<(String, String)> = ours.map(Result::unwrap).collect();
    let plain = |sql: &str| sql.split_whitespace().collect::<Vec<_>>().join(" ");
    let ours: Vec<(&str, String)> = ours
        .iter()
        .map(|(name, sql)| (name.as_str(), plain(sql)))
        .collect();
    assert_eq!(ours.len(), theirs.len());
    for ((name, sql), (their_name, their_sql)) in ours.iter().zip(theirs) {
        assert_eq!((*name, sql.as_str()), (their_name, their_sql));
    }
}
