//! What the kit's tests share: work run beside what a test looks at, and the log a test reads.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};

use althar_kit::background::{Background, Scope, Work};
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, SubscriberExt};

/// Runs what a test does beside its work: on the process's registry, in a scope that lasts the whole run, so the
/// registry under test never waits for it.
pub fn aside<F, T>(work: F) -> Work<T>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    static ASIDE: OnceLock<Scope> = OnceLock::new();
    Background::process().fork("test: aside", ASIDE.get_or_init(Scope::new), work)
}

/// A line of the log: its words, its level, and what it was annotated with, each value as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub message: String,
    pub level: tracing::Level,
    pub fields: BTreeMap<String, String>,
}

/// What was logged on this thread while the guard is held.
#[derive(Clone, Default)]
pub struct Logged(Arc<Mutex<Vec<Line>>>);

impl Logged {
    pub fn lines(&self) -> Vec<Line> {
        self.0.lock().unwrap().clone()
    }

    /// Each line as its words and its fields, as the TypeScript tests read them.
    pub fn said(&self) -> Vec<(String, Vec<(String, String)>)> {
        self.lines()
            .into_iter()
            .map(|line| (line.message, line.fields.into_iter().collect()))
            .collect()
    }
}

struct Fields<'a> {
    message: &'a mut String,
    fields: &'a mut BTreeMap<String, String>,
}

impl Visit for Fields<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            *self.message = value.to_owned();
        } else {
            self.fields
                .insert(field.name().to_owned(), value.to_owned());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let written = format!("{value:?}");
        if field.name() == "message" {
            *self.message = written;
        } else {
            self.fields.insert(field.name().to_owned(), written);
        }
    }
}

struct Capture(Logged);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let mut message = String::new();
        let mut fields = BTreeMap::new();
        event.record(&mut Fields {
            message: &mut message,
            fields: &mut fields,
        });
        self.0.0.lock().unwrap().push(Line {
            message,
            level: *event.metadata().level(),
            fields,
        });
    }
}

/// Captures what is logged on this thread (a current-thread runtime's tasks included) until the guard drops.
pub fn logged() -> (Logged, tracing::subscriber::DefaultGuard) {
    let logged = Logged::default();
    let subscriber = tracing_subscriber::registry().with(Capture(logged.clone()));
    (logged, tracing::subscriber::set_default(subscriber))
}

/// A field as `logged` writes it.
pub fn field(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}
