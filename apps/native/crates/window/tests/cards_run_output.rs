//! A run's open console as it ends (`shared/cards/runOutput.test.tsx`): the final snapshot is read on exit, then polling
//! stops; nothing is read while the console is closed; and an older poll that arrives late never replaces the final one.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_contract::RunItemContent;
use althar_window::shared::cards::run_of::{RunOutput, RunOutputModel, name_of};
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

/// A run's card: its console, over what it printed.
struct Card {
    printed: RunOutputModel,
    open: bool,
    running: bool,
}

impl Card {
    fn set_open(&mut self, open: bool) {
        self.open = open;
        self.printed.show(open, self.running);
    }

    fn end(&mut self) {
        self.running = false;
        self.printed.show(self.open, false);
    }

    fn output(&self) -> RunOutput {
        self.printed.output()
    }
}

fn mount(opened: &Opened) -> Card {
    Card {
        printed: RunOutputModel::new(opened.workspace.clone(), &opened.scope, "proc_1"),
        open: false,
        running: true,
    }
}

fn reads(opened: &Opened) -> usize {
    opened.calls.made_of("ReadLaunchOutput").len()
}

#[test]
fn reads_the_final_snapshot_on_exit_then_stops_polling() {
    for last in ["Error: final failure", "Final result", "Final shutdown"] {
        let opened = opened();
        let text = Rc::new(RefCell::new("Server ready\n".to_owned()));
        let reading = text.clone();
        opened.calls.answer("ReadLaunchOutput", move |_| {
            Ok(json!({ "text": reading.borrow().clone(), "dropped": 0 }))
        });
        let mut card = mount(&opened);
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
        card.end();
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
    let mut card = mount(&opened);
    card.set_open(true);
    opened.runtime.run();
    assert_eq!(card.output(), RunOutput::Text("Server ready\n".into()));
    card.set_open(false);
    text.borrow_mut().push_str("Final result\n");
    card.end();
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
    let mut card = mount(&opened);
    card.set_open(true);
    opened.runtime.run();
    assert_eq!(card.output(), RunOutput::Text("Server ready\n".into()));
    // From here the reads are held: the poll, and then the final one.
    opened.calls.hold("ReadLaunchOutput");
    opened.runtime.adjust(1_000);
    assert_eq!(reads(&opened), 2);
    card.end();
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
