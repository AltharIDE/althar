//! What background work kept to the part that failed, told to the app (`contained`, packages/runtime/src/store/instance/
//! failures.ts; ADR-047): a line of the log that says its `place` is one, and the rest went on without it. The app sends each
//! as a crash report while the person allows it, masked there. A panic is told by its own hook ([`crate::crashes`]).

use std::fmt::Debug;
use std::sync::{Mutex, PoisonError};

use althar_rt_store::failures::{Failure, Failures};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// Who tells them: the one runtime the app's program hosts, once it is up.
static TOLD: Mutex<Option<Failures>> = Mutex::new(None);

/// Has them told through `failures` from now on.
pub fn tells(failures: Failures) {
    *TOLD.lock().unwrap_or_else(PoisonError::into_inner) = Some(failures);
}

/// Hears them among what the log is said.
pub struct Kept;

impl<S: Subscriber> Layer<S> for Kept {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let Some(failure) = failure_of(event) else {
            return;
        };
        let told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(failures) = told.as_ref() {
            failures.report(failure);
        }
    }
}

/// The failure a line says; none for one that says no place.
fn failure_of(event: &Event<'_>) -> Option<Failure> {
    let meta = event.metadata();
    if *meta.level() > Level::WARN {
        return None;
    }
    meta.fields().field("place")?;
    let mut said = Said::default();
    event.record(&mut said);
    Some(Failure {
        place: said.place?.into(),
        agent: said.agent,
        name: "Error".into(),
        message: said.error.unwrap_or(said.message),
    })
}

#[derive(Default)]
struct Said {
    place: Option<String>,
    agent: Option<String>,
    error: Option<String>,
    message: String,
}

impl Visit for Said {
    fn record_str(&mut self, field: &Field, value: &str) {
        let value = value.to_owned();
        match field.name() {
            "place" => self.place = Some(value),
            "agent" => self.agent = Some(value),
            "error" => self.error = Some(value),
            "message" => self.message = value,
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.record_str(field, &format!("{value:?}"));
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use tracing_subscriber::layer::SubscriberExt as _;

    use super::*;

    #[tokio::test]
    async fn what_a_round_went_on_without_is_told_by_its_place_and_nothing_else_is() {
        let failures = Failures::default();
        tells(failures.clone());
        let error = "database disk image is malformed";
        tracing::subscriber::with_default(tracing_subscriber::registry().with(Kept), || {
            tracing::warn!(%error, "A sign-in ran out");
            tracing::info!(place = "Changes.listen", "Looked");
            tracing::warn!(place = "Changes.listen", %error, "Could not listen");
            tracing::warn!(
                place = "Sessions.deliver",
                agent = "codex",
                "Could not deliver a turn"
            );
        });
        let listened = failures.told().take().await.unwrap();
        assert_eq!(
            listened,
            Failure {
                place: Cow::from("Changes.listen"),
                agent: None,
                name: Cow::from("Error"),
                message: error.to_owned(),
            }
        );
        let delivered = failures.told().take().await.unwrap();
        assert_eq!(delivered.place, "Sessions.deliver");
        assert_eq!(delivered.agent.as_deref(), Some("codex"));
        assert_eq!(delivered.message, "Could not deliver a turn");
    }
}
