//! A Ship a lead asks for in its own turn: kept until nothing of its task is at work, by the route asked last, and let go of as
//! the person stops the task (packages/runtime/tests/workflow/runs/ship.test.ts and stoppedShip.test.ts).

use std::time::Duration;

use althar_kit::errors::{ErrorCode, ShipRefusal};
use althar_rt_read::thread::ship::Route;
use althar_rt_workflow::failed::Failed;

use crate::merging::code;
use crate::opening::Ready;
use crate::shipping::{OVER, RUNS, route};
use crate::stage::{TASK, person};

const LINES: &str =
    "SELECT content ->> '$.title' FROM thread_items WHERE kind = 'notice' ORDER BY sequence";
const ROUTE: &str =
    "SELECT parameters ->> '$.ships.route.far' FROM runs ORDER BY rowid DESC LIMIT 1";

impl Ready {
    async fn asks(&self, change: Option<&str>, route: Option<Route>) -> Result<(), Failed> {
        let changes = &self.stage.changes;
        let change = change.map(str::to_owned);
        let asked = changes
            .ship_after_turn(person(), TASK.to_owned(), change, route)
            .await;
        self.stage.home.background.settled().await;
        asked
    }

    /// Its last run goes on, or ended.
    fn works(&self, state: &str) {
        self.stage
            .run(&format!("UPDATE runs SET state = '{state}'"));
    }

    async fn lets_go_by(&self, long: Duration) {
        self.stage.home.clock.advance(long).await;
        self.stage.home.background.settled().await;
    }

    fn notices(&self) -> Vec<String> {
        self.stage.column(LINES)
    }
}

#[tokio::test]
async fn it_ships_by_the_route_asked_last_once_nothing_of_its_task_is_at_work() {
    let on = Ready::planned().await;
    on.works("running");
    on.asks(None, route("push")).await.unwrap();
    on.asks(None, route("ready")).await.unwrap();
    on.lets_go_by(Duration::from_secs(60)).await;
    assert_eq!(on.opened().len(), 1, "kept while its run goes on");
    on.works("succeeded");
    on.lets_go_by(Duration::from_secs(5)).await;
    assert_eq!(on.stage.column::<String>(RUNS), OVER);
    assert_eq!(on.stage.one::<String>(ROUTE), "ready");
    assert_eq!(on.opened().len(), 2, "the two asks are one Ship");
    // Nothing is kept of it: the next is another.
    on.asks(None, route("push")).await.unwrap();
    assert_eq!(on.notices().last().unwrap(), "Nothing was waiting to ship.");
}

#[tokio::test]
async fn let_go_of_as_its_task_is_stopped_it_never_ships() {
    let on = Ready::planned().await;
    on.works("running");
    on.asks(None, route("push")).await.unwrap();
    assert!(!on.stage.kept.let_go("task_another"));
    assert!(on.stage.kept.let_go(TASK));
    assert!(!on.stage.kept.let_go(TASK), "once");
    on.works("succeeded");
    on.lets_go_by(Duration::from_secs(60)).await;
    assert_eq!(on.opened().len(), 1);
    assert_eq!(on.stage.column::<String>(RUNS), ["succeeded"]);
    // One asked for since ships.
    on.asks(None, route("push")).await.unwrap();
    assert_eq!(on.opened().len(), 2);
}

#[tokio::test]
async fn it_is_not_tried_past_a_stop_or_for_longer_than_one_is_kept() {
    let at_work =
        "Shipping could not start. The task is still at work. Ship again once its turn ends.";
    let on = Ready::planned().await;
    on.stage
        .run("UPDATE runs SET state = 'suspended'; UPDATE runs SET state = 'suspended'");
    on.asks(None, route("push")).await.unwrap();
    assert_eq!(on.notices().last().unwrap(), at_work);

    let on = Ready::planned().await;
    on.works("running");
    on.asks(None, route("push")).await.unwrap();
    on.lets_go_by(Duration::from_secs(12 * 60 * 60 - 60)).await;
    assert!(!on.notices().iter().any(|line| line == at_work));
    on.lets_go_by(Duration::from_secs(2 * 60)).await;
    assert_eq!(on.notices().last().unwrap(), at_work);
    assert_eq!(on.opened().len(), 1);
}

#[tokio::test]
async fn what_could_never_ship_is_refused_at_once() {
    let on = Ready::planned().await;
    let Err(Failed::Refused(why)) = on.asks(Some("Docs"), None).await else {
        panic!("a change it hasn’t");
    };
    assert_eq!(why, "The task has no change “Docs” here.");
    on.stage.run("UPDATE tasks SET state = 'abandoned'");
    let nothing = code(on.asks(None, None).await.unwrap_err());
    let why = ShipRefusal::Nothing;
    assert_eq!(nothing, ErrorCode::ShipRefused { why });
}
