//! What a tool's failure leaves in the log: the words the agent was told, with what looks like a credential taken out,
//! never the error itself (packages/runtime/tests/store/tools/toolDefinition.test.ts).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use althar_tools::catalog::{Catalog, Tool};
use althar_tools::failure::{Failure, Fault};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

const SECRET: &str = "password=made-up-for-a-test";

/// A line: its level, and its words and what it was annotated with by name.
type Line = (Level, BTreeMap<String, String>);

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<Line>>>);

struct Fields<'a>(&'a mut BTreeMap<String, String>);

impl Visit for Fields<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_owned(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

impl<S: Subscriber> Layer<S> for Lines {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut fields = BTreeMap::new();
        event.record(&mut Fields(&mut fields));
        self.0
            .lock()
            .unwrap()
            .push((*event.metadata().level(), fields));
    }
}

fn tool() -> &'static Tool {
    Catalog::althar().unwrap().tool("read_turn").unwrap()
}

/// What telling an agent of a failure leaves in the log, and what the agent is told.
fn logged(failure: &Failure) -> (String, Vec<Line>) {
    let lines = Lines::default();
    let subscriber = tracing_subscriber::registry().with(lines.clone());
    let told = tracing::subscriber::with_default(subscriber, || failure.told(tool()));
    let lines = lines.0.lock().unwrap().clone();
    (told, lines)
}

/// The one line a failure leaves, which has no secret in it.
fn line(failure: &Failure) -> Line {
    let (_, mut lines) = logged(failure);
    assert_eq!(lines.len(), 1);
    assert!(!format!("{lines:?}").contains("made-up"), "{lines:?}");
    lines.remove(0)
}

#[test]
fn a_service_s_answer_is_kept_at_info_without_the_secret_in_it() {
    let (level, said) = line(&Failure::Failed(Fault {
        words: Some(format!("No such issue for {SECRET} here.")),
        answered: true,
        ..Fault::of("ConnectorFailed", "not said")
    }));
    assert_eq!(level, Level::INFO);
    assert_eq!(said["tool"], "read_turn");
    assert_eq!(said["error"], "ConnectorFailed");
    assert_eq!(
        said["message"],
        "Althar's tool read_turn did not succeed: No such issue for password=[REDACTED] here."
    );
}

#[test]
fn what_failed_by_itself_is_a_warning() {
    let broke = format!("The store broke with {SECRET}");
    let (level, said) = line(&Failure::Failed(Fault::of("Error", &broke)));
    assert_eq!(level, Level::WARN);
    assert_eq!(said["error"], "Error");
    // What nothing expected is told the agent as in the log, and is there.
    let died = Failure::Died(format!("Broke on {SECRET}"));
    let (level, said) = line(&died);
    assert_eq!(level, Level::WARN);
    assert!(said["message"].contains("Broke on"), "{said:?}");
    assert!(!logged(&died).0.contains("Broke on"));
}

#[test]
fn a_refusal_is_the_agent_s_to_act_on_and_leaves_nothing() {
    let (told, lines) = logged(&Failure::Refused("Say which issue.".to_owned()));
    assert_eq!(told, "Say which issue.");
    assert_eq!(lines, []);
}
