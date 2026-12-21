//! A board's and Home's tasks as the window shows them (`data/boards.ts`).

use althar_contract::{BoardTask, CheckoutWait, CheckoutWaitTaken, Holder, OtherTask, Queued};
use althar_store::screens::HeldPart;
use althar_window::data::boards::{HeldError, Of, held_error, named_in};
use serde_json::json;

fn task(id: &str, title: &str) -> BoardTask {
    serde_json::from_value(json!({
        "taskId": id, "title": title, "threadId": format!("th_{id}"), "createdAt": "2026-01-01",
        "kind": "plain", "phase": "running", "slug": id, "state": "running", "here": [],
    }))
    .unwrap_or_else(|error| panic!("a task: {error}"))
}

fn holder(id: &str, title: &str) -> Holder {
    Holder {
        task_id: id.to_owned(),
        title: title.to_owned(),
        ..Default::default()
    }
}

#[test]
fn fills_in_the_task_a_card_waits_behind_from_that_tasks_own_card() {
    let mut waiting = task("a", "Waits");
    waiting.waits_for_checkout = Some(CheckoutWait::Taken(CheckoutWaitTaken {
        by: OtherTask {
            task_id: "b".into(),
            title: String::new(),
            ..Default::default()
        },
        ..Default::default()
    }));
    let named = named_in(vec![waiting, task("b", "Holds the checkout")]);
    let Some(CheckoutWait::Taken(taken)) = &named[0].waits_for_checkout else {
        panic!("it still waits");
    };
    assert_eq!(taken.by.title, "Holds the checkout");
}

#[test]
fn keeps_a_card_as_it_came_where_the_card_it_names_isnt_held() {
    let mut waiting = task("a", "Waits");
    waiting.waits_for_checkout = Some(CheckoutWait::Taken(CheckoutWaitTaken {
        by: OtherTask {
            task_id: "elsewhere".into(),
            title: String::new(),
            ..Default::default()
        },
        ..Default::default()
    }));
    assert_eq!(named_in(vec![waiting.clone()]), vec![waiting]);
}

#[test]
fn fills_in_each_holder_a_card_queues_behind_from_the_holders_own_line_and_keeps_its_own() {
    let mut queued = task("a", "Queued");
    queued.queued = Some(Queued {
        holders: Some(vec![holder("a", "its own line"), holder("b", "")]),
        ..Default::default()
    });
    let mut holding = task("b", "Holds");
    holding.queued = Some(Queued {
        holders: Some(vec![holder("b", "Holds, in full")]),
        ..Default::default()
    });
    let named = named_in(vec![queued, holding]);
    let holders = named[0].queued.as_ref().unwrap().holders.as_ref().unwrap();
    assert_eq!(holders[0].title, "its own line");
    assert_eq!(holders[1].title, "Holds, in full");
}

#[test]
fn says_why_what_a_screen_holds_doesnt_show_or_nothing_where_it_does() {
    let shows = HeldPart {
        read: true,
        ..Default::default()
    };
    assert!(held_error(&shows, Of::Project, None).is_none());
    let missing = HeldPart {
        missing: true,
        ..Default::default()
    };
    assert!(matches!(
        held_error(&missing, Of::Task, None),
        Some(HeldError::Said(_))
    ));
    let failed = HeldPart {
        failed: true,
        ..Default::default()
    };
    // Answered, but with what the store can't hold, and no why.
    assert!(matches!(
        held_error(&failed, Of::Project, None),
        Some(HeldError::Unreadable)
    ));
    // A read that failed and was then read keeps showing what it read.
    let both = HeldPart {
        failed: true,
        read: true,
        ..Default::default()
    };
    assert!(held_error(&both, Of::Project, None).is_none());
}
