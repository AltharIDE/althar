//! The runtime's log: a line of logfmt for each thing said, to stdout, which the app keeps in runtime.log, putting the
//! time to each itself (apps/desktop/src/runtime/logging.ts).

use std::fmt::{Debug, Write as _};
use std::io::Write as _;

use althar_kit::clock::{Clock as _, SystemClock, iso_of_millis};
use serde_json::{Map, Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

/// Says each line from `INFO` up on stdout, from now on. Said once a process: a second time, the first goes on.
pub fn to_stdout() {
    let _ = tracing_subscriber::registry().with(Lines).try_init();
}

/// Says each on stderr as a line of JSON, as a workspace's service has its journal keep them (Effect's `formatJson`): its
/// stdout is for what its commands answer.
pub fn to_journal() {
    let _ = tracing_subscriber::registry().with(Journal).try_init();
}

struct Journal;

impl<S: Subscriber> Layer<S> for Journal {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = *event.metadata().level();
        if level > Level::INFO {
            return;
        }
        let mut said = Said::default();
        event.record(&mut said);
        let line = json!({
            "message": said.message,
            "level": level.as_str(),
            "timestamp": iso_of_millis(SystemClock.now_millis()),
            "annotations": said.fields,
        });
        let _ = writeln!(std::io::stderr(), "{line}");
    }
}

/// What an event says, as JSON.
#[derive(Default)]
struct Said {
    message: String,
    fields: Map<String, Value>,
}

impl Said {
    fn put(&mut self, field: &Field, value: Value) {
        self.fields.insert(field.name().to_owned(), value);
    }
}

impl Visit for Said {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.put(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.put(field, value.into());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.put(field, value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.put(field, value.into());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.put(field, format!("{value:?}").into());
        }
    }
}

struct Lines;

impl<S: Subscriber> Layer<S> for Lines {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        if *event.metadata().level() > Level::INFO {
            return;
        }
        let mut line = Line::default();
        event.record(&mut line);
        // The app gone, there is nobody to say it to.
        let _ = writeln!(
            std::io::stdout(),
            "{}",
            line.said(event.metadata().level().as_str())
        );
    }
}

/// What an event says: its message, then what it says it with.
#[derive(Default)]
struct Line {
    message: String,
    fields: String,
}

impl Line {
    fn said(&self, level: &str) -> String {
        format!(
            "level={level} message={}{}",
            quoted(&self.message),
            self.fields
        )
    }

    fn put(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            value.clone_into(&mut self.message);
        } else {
            let _ = write!(self.fields, " {}={}", field.name(), quoted(value));
        }
    }
}

impl Visit for Line {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.put(field, value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.put(field, &format!("{value:?}"));
    }
}

/// A value as logfmt has it: bare where it is one word, else in quotes, its lines on one.
fn quoted(value: &str) -> String {
    let bare = !value.is_empty()
        && !value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '=');
    if bare {
        value.to_owned()
    } else {
        serde_json::Value::from(value).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn quotes_what_isnt_one_word() {
        assert_eq!(quoted("ready"), "ready");
        assert_eq!(quoted("Runtime ready"), "\"Runtime ready\"");
        assert_eq!(quoted("a\n\"b\""), "\"a\\n\\\"b\\\"\"");
        assert_eq!(quoted(""), "\"\"");
    }
}
