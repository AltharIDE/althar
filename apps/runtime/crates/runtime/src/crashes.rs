//! What in the runtime panicked, for the app (`watchCrashes`, apps/desktop/src/runtime/crashes.ts; ADR-047): each is said as it
//! comes, what it said and where in Althar it was, and the app sends it as a crash report while the person allows it, masked there.
//! It is watched, not handled. A call that panics is answered as failed, and background work's ends alone; one in what hosts the
//! runtime ends the program, which the app starts again.

use std::panic::PanicHookInfo;

use althar_kit::background::panic_said;
use althar_kit::js::slice_to;
use althar_protocol::pipe::Control;
use serde_json::{Value, json};

/// The program's first thread, where nothing runs but what hosts the runtime.
const HOSTING: &str = "main";

/// How long the app is given to hear of one that ends the program.
const HEARD_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

/// Tells the app each panic from now on, and the log, beside what the program says of it on stderr. Once a process.
pub fn watch(control: Control) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let crash = crash_of(panic);
        tracing::error!(
            said = crash["message"].as_str(),
            thread = std::thread::current().name(),
            "Panicked"
        );
        control.post(&json!({ "type": "crash", "crash": crash }));
        before(panic);
        // The program ends with this one, and the pipe as it unwinds: the app hears it first.
        if std::thread::current().name() == Some(HOSTING) {
            control.held_until_flushed(HEARD_WITHIN);
        }
    }));
}

/// A panic as the app reads a crash of the runtime's. Where it was is Althar's own source, never the person's.
fn crash_of(panic: &PanicHookInfo<'_>) -> Value {
    let said = panic_said(panic.payload());
    let at = panic.location().map_or(String::new(), |at| {
        format!(" ({}:{}:{})", at.file(), at.line(), at.column())
    });
    json!({
        "how": match std::thread::current().name() {
            Some(HOSTING) => "defect",
            _ => "handled",
        },
        "name": "Panic",
        "message": format!("{}{at}", slice_to(&said, 3_500)),
        "stack": "",
    })
}
