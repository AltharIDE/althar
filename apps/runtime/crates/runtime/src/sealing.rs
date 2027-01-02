//! Secrets the app seals or opens for the runtime, which alone never holds their key (apps/desktop/src/runtime/
//! sealing.ts): each asked by a number of its own and answered whole, so a refusal keeps the marks that say why.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_protocol::pipe::Control;
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// Long enough for a person to be asked for their keychain's password, and to type it.
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);

/// What is asked of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seal {
    Seal,
    Open,
}

/// Why a secret is neither sealed nor opened (`SecretsUnavailable`).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct SecretsUnavailable {
    pub reason: String,
    /// The keychain itself is away.
    pub keyring: bool,
    /// Its key is lost: asked again, it would fail again.
    pub unreadable: bool,
}

/// The secrets the app is sealing or opening, by request.
#[derive(Default)]
pub struct Sealing {
    pending: Mutex<HashMap<String, oneshot::Sender<Result<String, SecretsUnavailable>>>>,
    asked: AtomicU64,
    /// The app is gone: nothing asked of it is answered.
    gone: AtomicBool,
}

impl Sealing {
    fn pending(
        &self,
    ) -> MutexGuard<'_, HashMap<String, oneshot::Sender<Result<String, SecretsUnavailable>>>> {
        // Each change of the map is one call, so a panic while it was held left it whole.
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks the app to seal a secret, or open one.
    pub async fn ask(
        &self,
        app: &Control,
        what: Seal,
        value: &str,
    ) -> Result<String, SecretsUnavailable> {
        let request = format!("seal-{}", self.asked.fetch_add(1, Ordering::Relaxed));
        let (answer, answered) = oneshot::channel();
        {
            let mut pending = self.pending();
            if !self.gone.load(Ordering::Relaxed) {
                pending.insert(request.clone(), answer);
            }
        }
        let forgotten = Forgotten(self, request.clone());
        let kind = match what {
            Seal::Seal => "seal",
            Seal::Open => "open",
        };
        app.post(&json!({ "type": kind, "requestId": request, "value": value }));
        let answer = tokio::time::timeout(ANSWERS_WITHIN, answered).await;
        drop(forgotten);
        match answer {
            Ok(Ok(answer)) => answer,
            _ => Err(SecretsUnavailable {
                reason: "Althar’s keychain didn’t answer.".into(),
                keyring: false,
                unreadable: false,
            }),
        }
    }

    /// The app is gone: what waits for its answer, and whatever is asked from now on, goes without.
    pub fn gone(&self) {
        let mut pending = self.pending();
        self.gone.store(true, Ordering::Relaxed);
        pending.clear();
    }

    /// Takes what the app answers (`sealed`); an answer to nothing asked is passed over.
    pub fn answer(&self, message: &Value) {
        let Some(asked) = message["requestId"]
            .as_str()
            .and_then(|request| self.pending().remove(request))
        else {
            return;
        };
        let answer = match message["value"].as_str() {
            Some(value) => Ok(value.to_owned()),
            None => Err(SecretsUnavailable {
                reason: message["error"]
                    .as_str()
                    .unwrap_or("Althar couldn’t open its keychain.")
                    .to_owned(),
                keyring: message["keyring"] == true,
                unreadable: message["unreadable"] == true,
            }),
        };
        let _ = asked.send(answer);
    }
}

/// Lets go of a request as whoever asked stops waiting.
struct Forgotten<'a>(&'a Sealing, String);

impl Drop for Forgotten<'_> {
    fn drop(&mut self) {
        self.0.pending().remove(&self.1);
    }
}

#[cfg(test)]
mod tests {
    use althar_protocol::pipe::pipe;
    use althar_wire::wire;
    use tokio::io::AsyncReadExt;

    use super::*;

    #[tokio::test]
    async fn asks_the_app_and_keeps_why_it_refused() {
        let (mut app, end) = tokio::io::duplex(4096);
        let (reader, writer) = tokio::io::split(end);
        let (pipe, moving) = pipe(reader, writer);
        let sealing = Sealing::default();
        let answering = async {
            for answer in [
                json!({ "value": "sealed!" }),
                json!({ "error": "Locked.", "keyring": true }),
                json!({}),
            ] {
                assert_eq!(app.read_u32().await.unwrap(), 0);
                let mut body = vec![0; app.read_u32().await.unwrap() as usize];
                app.read_exact(&mut body).await.unwrap();
                let asked = wire::decode_json(&body).unwrap();
                assert_eq!(asked["value"], "secret");
                let mut said = answer;
                said["type"] = "sealed".into();
                said["requestId"] = asked["requestId"].clone();
                sealing.answer(&said);
            }
        };
        let asking = async {
            let ask = |what| sealing.ask(&pipe.control, what, "secret");
            assert_eq!(ask(Seal::Seal).await, Ok("sealed!".to_owned()));
            let refused = ask(Seal::Open).await.unwrap_err();
            assert_eq!(
                (refused.reason.as_str(), refused.keyring),
                ("Locked.", true)
            );
            let refused = ask(Seal::Open).await.unwrap_err();
            assert_eq!(refused.reason, "Althar couldn’t open its keychain.");
        };
        tokio::select! {
            () = moving => panic!("the pipe ended"),
            _ = async { tokio::join!(answering, asking) } => {}
        }
        assert!(sealing.pending().is_empty());
    }
}
