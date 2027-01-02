//! What a turn holds of this computer goes as the turn is over, or as another of its task asks for it. What each call says is
//! held by the harness (packages/runtime-conformance/scenarios/appTools.ts).

use serde_json::Value;

use super::super::app::{Answered, PageAnswer, Screenshot};
use super::*;
use crate::settings::tests::home::{Home, PROJECT, SESSION, THREAD};

const FIRST: &str = "turn_00000000000000000000000000000001";
const NEXT: &str = "turn_00000000000000000000000000000002";

/// An app that does nothing, and hears whose turns are over.
#[derive(Default)]
struct Hears(Mutex<Vec<String>>);

impl App for Hears {
    fn screenshot(&self, _: Value) -> Answered<Screenshot> {
        Box::pin(async { Err(String::new()) })
    }

    fn page(&self, _: &str, _: Value) -> Answered<PageAnswer> {
        Box::pin(async { Err(String::new()) })
    }

    fn computer(&self, _: &Owner, _: Value) -> Answered<ComputerAnswer> {
        Box::pin(async { Err(String::new()) })
    }

    fn computer_ended(&self, owner: &Owner) {
        self.0.lock().unwrap().push(owner.turn_id.clone());
    }
}

impl Hears {
    fn over(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

fn turn(home: &Home, id: &str, state: &str) {
    let row = "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at)
        VALUES (?1, ?2, ?3, ?4, 1, ?5, '2026-11-02T09:00:00.000Z')";
    let values = [id, PROJECT, THREAD, SESSION, state];
    home.beside.execute(row, values).unwrap();
}

fn owner(turn: &str) -> Owner {
    Owner {
        task_id: "task_1".to_owned(),
        session_id: SESSION.to_owned(),
        thread_id: THREAD.to_owned(),
        turn_id: turn.to_owned(),
        title: "Round it".to_owned(),
    }
}

#[tokio::test]
async fn a_turn_that_is_over_holds_nothing_more() {
    let home = Home::of(&Kept::Null);
    turn(&home, FIRST, "delivered");
    let app = Arc::new(Hears::default());
    let reads = Reads::new(home.ledger.store().clone());
    let holding = Holding::begin(Some(app.clone()), reads, &home.background, &home.scope);
    let ticks = || home.background.tick("ComputerTools.release");
    holding.asked(&owner(FIRST));
    holding.asked(&owner(FIRST));
    ticks().await.unwrap();
    assert!(app.over().is_empty(), "it goes on");
    // It ends, and the next of its task's asks before anyone looked.
    let ends = "UPDATE turn_deliveries SET state = 'completed'";
    home.beside.execute_batch(ends).unwrap();
    turn(&home, NEXT, "delivered");
    holding.asked(&owner(NEXT));
    assert_eq!(app.over(), [FIRST]);
    ticks().await.unwrap();
    assert!(app.over().is_empty());
    home.beside.execute_batch(ends).unwrap();
    ticks().await.unwrap();
    assert_eq!(app.over(), [NEXT]);
    ticks().await.unwrap();
    assert!(app.over().is_empty(), "it is said once");
    // Let go of by the turn itself, there is nothing left to say.
    holding.asked(&owner(NEXT));
    holding.released(&owner(NEXT));
    ticks().await.unwrap();
    assert!(app.over().is_empty());
}

#[test]
fn with_no_app_what_it_does_is_refused_at_once() {
    let none: Option<Arc<Hears>> = None;
    let Err(Failure::Refused(why)) = there(&none, "Only the app does.") else {
        panic!("nothing was refused");
    };
    assert_eq!(why, "Only the app does.");
    assert!(there(&Some(Arc::new(Hears::default())), "Only the app does.").is_ok());
}
