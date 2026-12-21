//! `tests/renderer/shared/items/useOutputs.test.tsx`, ported: commands' output as it streams, on a screen left open.
//!
//! Not ported: `itemsTogether.test.tsx`, which reads a task's thread through `useTask` and the query cache (the lead's
//! `conversation`/`useTask`): a burst of changes read in one call and shown in one write is what `NewestReads` and the
//! reads' cache (`althar_client::reads`) do together, and is theirs to test.

mod thread_fixtures;

use althar_contract::ThreadItem;
use althar_window::shared::items::model::id_of;
use althar_window::shared::items::outputs::Outputs;
use serde_json::json;
use thread_fixtures::*;

fn ended(run: &ThreadItem) -> ThreadItem {
    with(
        run,
        json!({ "content": { "status": "completed", "output": { "kept": true, "lines": 1, "bytes": 3, "dropped": 0, "error": null } } }),
    )
}

fn run() -> ThreadItem {
    tool(
        json!({ "title": "npm test", "toolKind": "execute", "command": "npm test", "status": "in_progress" }),
    )
}

#[test]
fn commands_output_lets_go_of_what_streamed_once_the_store_has_the_command_whole() {
    let run = run();
    let mut outputs = Outputs::new();
    outputs.show(Some("th1"), std::slice::from_ref(&run), true);
    outputs.heard("th1", id_of(&run), "ok\n", 0.0);
    assert_eq!(
        outputs
            .hearing()
            .read()
            .get(id_of(&run))
            .map(|so_far| so_far.text.as_str()),
        Some("ok\n")
    );
    outputs.show(Some("th1"), &[ended(&run)], true);
    assert_eq!(outputs.hearing().read().len(), 0);
    // Not kept behind: shown as running again, nothing of it is left.
    outputs.show(Some("th1"), std::slice::from_ref(&run), true);
    assert_eq!(outputs.hearing().read().len(), 0);
}

#[test]
fn commands_output_lets_go_of_a_threads_output_as_another_shows() {
    let run = run();
    let mut outputs = Outputs::new();
    outputs.show(Some("th1"), std::slice::from_ref(&run), true);
    outputs.heard("th1", id_of(&run), "ok\n", 0.0);
    outputs.show(Some("th2"), std::slice::from_ref(&run), true);
    assert_eq!(outputs.hearing().read().len(), 0);
}

#[test]
fn commands_output_reads_a_running_command_as_the_thread_shows_and_never_puts_back_less_than_was_heard()
 {
    // What `handedView.test.tsx` checks of the reads (`reads what a running command printed before the window looked`,
    // `reads ... again whenever the watch starts again`, `keeps what it heard over a read that began before it`): the
    // state of it, which the model's `ReadOutput` calls are made from.
    let run = run();
    let mut outputs = Outputs::new();
    let reads = outputs.show(Some("th1"), std::slice::from_ref(&run), true);
    assert_eq!(reads.len(), 1);
    outputs.read_landed(&reads[0], "before the window looked\n", 0.0);
    assert_eq!(
        outputs
            .hearing()
            .read()
            .get(id_of(&run))
            .map(|so_far| so_far.text.as_str()),
        Some("before the window looked\n")
    );
    // The watch listens again: it is read again, though some was heard.
    outputs.heard("th1", id_of(&run), "before the window looked\nmore\n", 0.0);
    let again = outputs.rewatched();
    assert_eq!(again.len(), 1);
    // A read that began before what was heard never undoes it.
    outputs.read_landed(&reads[0], "stale", 0.0);
    assert_eq!(
        outputs
            .hearing()
            .read()
            .get(id_of(&run))
            .map(|so_far| so_far.text.as_str()),
        Some("before the window looked\nmore\n")
    );
    // Nor does one begun before another word came.
    outputs.heard(
        "th1",
        id_of(&run),
        "before the window looked\nmore\nand more\n",
        0.0,
    );
    outputs.read_landed(&again[0], "older", 0.0);
    assert_eq!(
        outputs
            .hearing()
            .read()
            .get(id_of(&run))
            .map(|so_far| so_far.text.as_str()),
        Some("before the window looked\nmore\nand more\n")
    );
}
