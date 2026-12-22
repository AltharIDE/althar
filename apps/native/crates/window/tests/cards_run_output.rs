//! A run's open console as it ends (`shared/cards/runOutput.test.tsx`): the final snapshot is read on exit, then polling
//! stops; nothing is read while the console is closed; and an older poll that arrives late never replaces the final one.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_contract::RunItemContent;
use althar_window::shared::cards::run_of::{RunActions, RunOf, RunOutput, RunRef, name_of};
use futures_lite::future::BoxedLocal;
use serde_json::{Value, json};

use support::{Opened, opened};

const NOW: &str = "2026-05-12T09:00:00.000Z";

fn run(ended: Value) -> RunItemContent {
    serde_json::from_value(json!({
        "launchId": "proc_1", "taskId": null, "where": "main", "command": "npm run dev",
        "url": "http://localhost:4173/", "startedAt": NOW, "ended": ended,
    }))
    .unwrap()
}

#[derive(Default)]
struct Pressed(RefCell<Vec<String>>);

impl RunActions for Pressed {
    fn on_stop(&self, launch_id: &str) {
        self.0.borrow_mut().push(format!("stop {launch_id}"));
    }

    fn on_run_again(
        &self,
        task_id: Option<&str>,
        runnable_id: Option<&str>,
        run_ref: Option<RunRef>,
    ) {
        self.0
            .borrow_mut()
            .push(format!("again {task_id:?} {runnable_id:?} {run_ref:?}"));
    }

    fn on_help(&self, _run: &RunItemContent, _output: BoxedLocal<Option<String>>) {
        self.0.borrow_mut().push("help".into());
    }
}

fn mount(opened: &Opened) -> (RunOf, Rc<Pressed>) {
    let pressed = Rc::new(Pressed::default());
    (
        RunOf::new(
            opened.workspace.clone(),
            &opened.scope,
            run(json!(null)),
            pressed.clone(),
        ),
        pressed,
    )
}

fn reads(opened: &Opened) -> usize {
    opened.calls.made_of("ReadLaunchOutput").len()
}

#[test]
fn reads_the_final_snapshot_on_exit_then_stops_polling() {
    let cases = [
        (json!(1), false, "Error: final failure"),
        (json!(0), false, "Final result"),
        (json!(null), true, "Final shutdown"),
    ];
    for (code, stopped, last) in cases {
        let opened = opened();
        let text = Rc::new(RefCell::new("Server ready\n".to_owned()));
        let reading = text.clone();
        opened.calls.answer("ReadLaunchOutput", move |_| {
            Ok(json!({ "text": reading.borrow().clone(), "dropped": 0 }))
        });
        let (mut card, _) = mount(&opened);
        assert_eq!(
            reads(&opened),
            0,
            "nothing is read while the console is closed"
        );
        card.set_open(true);
        opened.runtime.run();
        assert_eq!(card.output(), RunOutput::Text("Server ready\n".into()));
        assert_eq!(reads(&opened), 1);

        // It prints and ends between polls, with the console still open.
        text.borrow_mut().push_str(&format!("{last}\n"));
        card.follow(run(
            json!({ "at": NOW, "code": code, "stopped": stopped, "last": last }),
        ));
        opened.runtime.run();
        assert_eq!(
            card.output(),
            RunOutput::Text(format!("Server ready\n{last}\n"))
        );
        assert_eq!(reads(&opened), 2);
        opened.runtime.adjust(3_000);
        assert_eq!(reads(&opened), 2, "{last}: polling stopped");
    }
}

#[test]
fn does_not_read_on_exit_with_the_console_closed_and_reads_the_final_snapshot_when_reopened() {
    let opened = opened();
    let text = Rc::new(RefCell::new("Server ready\n".to_owned()));
    let reading = text.clone();
    opened.calls.answer("ReadLaunchOutput", move |_| {
        Ok(json!({ "text": reading.borrow().clone(), "dropped": 0 }))
    });
    let (mut card, _) = mount(&opened);
    card.set_open(true);
    opened.runtime.run();
    assert_eq!(card.output(), RunOutput::Text("Server ready\n".into()));
    card.set_open(false);
    text.borrow_mut().push_str("Final result\n");
    card.follow(run(
        json!({ "at": NOW, "code": 0, "stopped": false, "last": "Final result" }),
    ));
    opened.runtime.adjust(3_000);
    assert_eq!(reads(&opened), 1);
    card.set_open(true);
    opened.runtime.run();
    assert_eq!(
        card.output(),
        RunOutput::Text("Server ready\nFinal result\n".into())
    );
    assert_eq!(reads(&opened), 2);
}

#[test]
fn reads_the_final_snapshot_even_with_a_running_poll_in_flight_and_keeps_it_when_that_older_poll_arrives()
 {
    let opened = opened();
    // What each answer says, by the order they are given: the call the first, then whichever arrives next, then the last.
    let given = Rc::new(Cell::new(0));
    let counting = given.clone();
    opened.calls.answer("ReadLaunchOutput", move |_| {
        counting.set(counting.get() + 1);
        Ok(json!({ "text": match counting.get() {
            1 => "Server ready\n",
            2 => "Server ready\nFinal result\n",
            _ => "Server ready\nOld poll\n",
        }, "dropped": 0 }))
    });
    let (mut card, _) = mount(&opened);
    card.set_open(true);
    opened.runtime.run();
    assert_eq!(card.output(), RunOutput::Text("Server ready\n".into()));
    // From here the reads are held: the poll, and then the final one.
    opened.calls.hold("ReadLaunchOutput");
    opened.runtime.adjust(1_000);
    assert_eq!(reads(&opened), 2);
    card.follow(run(
        json!({ "at": NOW, "code": 0, "stopped": false, "last": "Final result" }),
    ));
    opened.runtime.run();
    assert_eq!(reads(&opened), 3);
    // What the run printed is shown as it was while the final snapshot is read.
    assert_eq!(card.output(), RunOutput::Text("Server ready\n".into()));
    // The final one arrives first, then the older poll.
    assert!(opened.calls.let_go_last("ReadLaunchOutput"));
    opened.runtime.run();
    assert_eq!(
        card.output(),
        RunOutput::Text("Server ready\nFinal result\n".into())
    );
    assert!(opened.calls.let_go("ReadLaunchOutput"));
    opened.runtime.run();
    assert_eq!(
        card.output(),
        RunOutput::Text("Server ready\nFinal result\n".into()),
        "the old poll is not shown"
    );
    opened.runtime.adjust(3_000);
    assert_eq!(reads(&opened), 3);
}

#[test]
fn stops_while_it_runs_and_runs_again_once_it_ended_where_it_ran() {
    let opened = opened();
    let (mut card, pressed) = mount(&opened);
    card.run_again();
    assert!(pressed.0.borrow().is_empty());
    card.stop();
    assert_eq!(*pressed.0.borrow(), ["stop proc_1"]);
    assert!(!card.offers_help());
    let mut ended = run(json!({ "at": NOW, "code": 1, "stopped": false, "last": null }));
    ended.r#ref = serde_json::from_value(json!({ "kind": "pull_request", "which": "12" })).unwrap();
    card.follow(ended);
    card.stop();
    card.run_again();
    assert_eq!(
        pressed.0.borrow().last().unwrap(),
        "again None None Some(PullRequest(\"12\"))"
    );
    assert!(card.offers_help(), "it ended by itself, not well");
    assert_eq!(
        card.open_page()
            .map(|(url, open)| (url.to_owned(), open.id)),
        Some(("http://localhost:4173/".to_owned(), "proc_1".to_owned()))
    );
}

/// `runCardOf`: a name that only says the command again is none, so the card shows the command as code.
#[test]
fn a_run_is_named_only_by_more_than_its_command() {
    let mut run = run(Value::Null);
    assert_eq!(name_of(&run), None);
    run.name = Some("npm run dev".to_owned());
    assert_eq!(name_of(&run), None);
    run.name = Some("Storybook".to_owned());
    assert_eq!(name_of(&run).as_deref(), Some("Storybook"));
}
