//! The runtime's log: a line of logfmt for each thing said, to stdout, which the app keeps in runtime.log, putting the
//! time to each itself (apps/desktop/src/runtime/logging.ts).

use std::fmt::{Debug, Write as _};
use std::io::Write as _;

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

/// Says each line from `INFO` up on stdout, from now on. Said once a process: a second time, the first goes on.
pub fn to_stdout() {
    let _ = tracing_subscriber::registry().with(Lines).try_init();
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
