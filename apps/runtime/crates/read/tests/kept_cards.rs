//! A card kept is no older than its task (packages/runtime/tests/read/queries/keptCards.test.ts, `is no older than its
//! task where that settles between the watcher's read of the task and of its card`): here a task's row and its card are read
//! in one transaction, so none is made of two rows, and one written for an older row stands for the task no more.

use std::sync::Arc;

use althar_domain::{MovePolicy, SeededRandom, TaskState};
use althar_git::environment::Environment;
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::SystemClock;
use althar_kit::machine::size::Size;
use althar_kit::machine::spawner::Lanes;
use althar_record::ledger::Statement;
use althar_record::states::Move;
use althar_record::states::tasks::{move_task, new_task};
use althar_record::{Ledger, Making, Options, Store, WriteError, set, sql};
use althar_rt_read::board::board;
use althar_rt_read::{Queries, Reading};
use althar_rt_store::{Artifacts, Config, Instance, Lane, Reads};
use serde_json::{Value, json};

struct Home {
    ledger: Ledger,
    queries: Queries,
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
            worktree_root: held.path().to_owned(),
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
