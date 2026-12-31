//! A card kept is no older than its task (packages/runtime/tests/read/queries/keptCards.test.ts, `is no older than its
//! task where that settles between the watcher's read of the task and of its card`): here a task's row and its card are read
//! in one transaction, so none is made of two rows, and one written for an older row stands for the task no more.
//!
//! And what a read showed of one between two looks of the watcher's is made good (`cardSeen`, read/queries/cards.ts).

use std::sync::Arc;

use althar_domain::{AggregateType, MovePolicy, SeededRandom, TaskState};
use althar_git::environment::Environment;
use althar_git::{Git, Parts};
use althar_kit::background::{AfterOpen, Background, Queue, Scope};
use althar_kit::clock::SystemClock;
use althar_kit::machine::size::Size;
use althar_kit::machine::spawner::Lanes;
use althar_record::ledger::Statement;
use althar_record::states::Move;
use althar_record::states::tasks::{move_task, new_task};
use althar_record::{Change, Ledger, Making, Options, Store, WriteError, set, sql};
use althar_rt_read::board::board;
use althar_rt_read::card_watcher::watch_cards;
use althar_rt_read::looked::Looked;
use althar_rt_read::{Queries, Reading};
use althar_rt_store::{Artifacts, Config, Instance, Lane, Reads};
use serde_json::{Value, json};

struct Home {
    ledger: Ledger,
    queries: Queries,
    looked: Arc<Looked>,
    _held: tempfile::TempDir,
}

fn one(kind: &str) -> String {
    format!("{kind}_{:032}", 1)
}

impl Home {
    async fn new() -> Self {
        let held = tempfile::tempdir().unwrap();
        let store = Store::open(Options::memory()).unwrap();
        let making = Making::random_by(
            Arc::new(|| 1_796_126_400_000),
            MovePolicy::refusing(),
            SeededRandom::new(1),
        );
        let ledger = Ledger::new(store.clone(), making, || {});
        let instance = Instance {
            workspace_id: one("ws"),
            device_id: one("dev"),
            person_id: one("act"),
            system_id: one("act"),
            coordinator_id: one("act"),
        };
        let config = Config {
            worktree_root: held.path().to_owned().into(),
            artifacts: Artifacts::new(held.path().to_owned()),
            app_version: String::new(),
            machine: Size::here(),
        };
        let git = Git::new(Parts {
            spawner: Arc::new(Lanes::new()),
            clock: SystemClock::shared(),
            opened: AfterOpen::immediate(),
            environment: Environment::of_this_process(),
        });
        let reading = Reading::new(instance, config, SystemClock::shared());
        let home = Self {
            ledger,
            looked: reading.looked.clone(),
            queries: Queries::new(reading, Reads::new(store), git),
            _held: held,
        };
        home.ran(sql!("INSERT INTO actors (id, kind, display_name, created_at) VALUES ('act_' || printf('%032d', 1), 'person', 'You', '2026-12-01T09:00:00.000Z')")).await;
        home.ran(sql!("INSERT INTO projects (id, name, slug, ink, created_by_actor_id, created_at)
            VALUES ('proj_' || printf('%032d', 1), 'Meridian', 'meridian', 'rose', 'act_' || printf('%032d', 1), '2026-12-01T09:00:00.000Z')")).await;
        let task = home.ledger.write(None, |writing| {
            let columns = set!("tasks";
                "id" => one("task"),
                "project_id" => one("proj"),
                "slug" => "add-a-retry".to_owned(),
                "title" => "Add a retry".to_owned(),
                "created_by_actor_id" => one("act"),
                "created_at" => writing.timestamp()?,
            );
            new_task(writing, TaskState::Open, columns, "tests")?;
            writing.insert(&set!("threads";
                "id" => one("thr"),
                "project_id" => one("proj"),
                "task_id" => one("task"),
                "kind" => "task".to_owned(),
                "created_at" => writing.timestamp()?,
            ))?;
            Ok::<_, WriteError>(())
        });
        task.await.unwrap();
        home
    }

    async fn ran(&self, statement: Statement) {
        let ran = self.ledger.write(None, move |writing| {
            writing.run(statement, [])?;
            Ok::<_, WriteError>(())
        });
        ran.await.unwrap();
    }

    /// Writes a card as the watcher does, every change read.
    async fn keeps(&self, card: &Value) {
        let view = json!([card]).to_string();
        let kept = self.ledger.write(None, move |writing| {
            writing.run(
                sql!("INSERT OR REPLACE INTO board_card_views (task_id, view) VALUES (?1, ?2)"),
                (one("task"), view),
            )?;
            writing.run(
                sql!("INSERT OR REPLACE INTO board_cards_as_of (one, cursor) SELECT 1, coalesce(max(cursor), 0) FROM change_log"),
                [],
            )?;
            Ok::<_, WriteError>(())
        });
        kept.await.unwrap();
    }

    async fn settles(&self) {
        let settled = self.ledger.write(None, |writing| {
            let done = Move {
                to: TaskState::Done,
                set: set!("tasks"; "settled_at" => "2026-12-01T09:02:00.000Z".to_owned()),
                by: "tests",
            };
            move_task(writing, &one("task"), done)
        });
        settled.await.unwrap();
    }

    /// The task is called so from now on, and the feed says it changed, here.
    async fn titled(&self, title: &'static str) -> i64 {
        let titled = self.ledger.write(None, move |writing| {
            writing.run(sql!("UPDATE tasks SET title = ?1"), [title])?;
            let (project, task) = (one("proj"), one("task"));
            writing.notify(&Change {
                project_id: Some(&project),
                aggregate_type: AggregateType::Task,
                aggregate_id: &task,
                revision: 2,
            })
        });
        titled.await.unwrap()
    }

    /// How many times the feed said its card changed.
    async fn said(&self) -> i64 {
        let read = (self.queries).read_cards(Lane::Interactive, |connection, _| {
            let said = "SELECT count(*) FROM change_log WHERE aggregate_type = 'card'";
            Ok(connection.query_row(said, [], |row| row.get(0))?)
        });
        read.await.unwrap()
    }

    async fn card(&self) -> Value {
        let read = (self.queries).read_cards(Lane::Interactive, |connection, reading| {
            board(connection, reading, &one("proj"))
        });
        serde_json::to_value(&read.await.unwrap().tasks[0]).unwrap()
    }
}

#[tokio::test]
async fn stands_for_its_task_only_while_its_row_is_the_one_it_was_made_of() {
    let home = Home::new().await;
    let mut open = home.card().await;
    assert_eq!(
        (&open["state"], &open["settledAt"]),
        (&json!("open"), &Value::Null)
    );
    // Told from one worked out afresh by its title.
    open["title"] = "As kept".into();
    home.keeps(&open).await;
    assert_eq!(home.card().await["title"], "As kept");
    // Its row moves with nothing recorded, and its older card is written once more, late.
    home.settles().await;
    for _ in 0..2 {
        let card = home.card().await;
        assert_eq!(
            [
                &card["phase"],
                &card["state"],
                &card["settledAt"],
                &card["title"]
            ],
            ["settled", "done", "2026-12-01T09:02:00.000Z", "Add a retry"]
        );
        home.keeps(&open).await;
    }
}

#[tokio::test]
async fn is_said_again_where_a_read_showed_it_otherwise_than_the_watcher_last_said() {
    let home = Home::new().await;
    let (background, scope) = (Background::new(SystemClock::shared()), Scope::new());
    let grown = Queue::sliding(1);
    let (queries, ledger) = (home.queries.clone(), home.ledger.clone());
    watch_cards(&background, &scope, queries, ledger, grown.clone(), 0);
    background.settled().await;
    home.titled("Add a retry").await;
    grown.offer(());
    background.settled().await;
    let before = home.said().await;
    // It moves, a window reads it so, and it is as it was again before the watcher looks.
    home.titled("Retry twice").await;
    assert_eq!(home.card().await["title"], "Retry twice");
    home.titled("Add a retry").await;
    grown.offer(());
    background.settled().await;
    assert!(
        home.said().await > before,
        "the window that read it otherwise hears of it again"
    );
    assert_eq!(home.card().await["title"], "Add a retry");
    // Nothing read it otherwise since: moved and back again, it is no news.
    let before = home.said().await;
    home.titled("Retry twice").await;
    home.titled("Add a retry").await;
    grown.offer(());
    background.settled().await;
    assert_eq!(home.said().await, before);
    scope.close().await;
}

#[tokio::test]
async fn is_said_where_a_read_showed_it_otherwise_though_it_moved_before_this_runtime_opened() {
    let home = Home::new().await;
    let mut kept = home.card().await;
    kept["title"] = "As kept".into();
    home.keeps(&kept).await;
    // It moved, and Althar closed before its card was written again.
    home.titled("Retry twice").await;
    let last = home.titled("Add a retry").await;
    let (background, scope) = (Background::new(SystemClock::shared()), Scope::new());
    let grown = Queue::sliding(1);
    let (queries, ledger) = (home.queries.clone(), home.ledger.clone());
    watch_cards(&background, &scope, queries, ledger, grown.clone(), last);
    // A window reads it before it is looked at, as it was in between, with more cards than a round looks at.
    for other in 0..8 {
        home.looked
            .shown(&format!("earlier_{other}"), "[]", (last, 0));
    }
    let shown = json!([kept]).to_string();
    home.looked.shown(&one("task"), &shown, (last, 0));
    background.settled().await;
    assert_eq!(home.said().await, 1);
    scope.close().await;
}
