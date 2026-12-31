//! Pictures the app takes for the runtime with its own window for them, by request (apps/desktop/src/runtime/screenshots.ts):
//! each asked over the control channel and answered whole. The app gives up on a page itself well before this does.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_protocol::pipe::Control;
use althar_record::json::Json;
use althar_rt_coordinator::canvases::look::{Draws, Taken};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use tokio::sync::oneshot;

const ANSWERS_WITHIN: Duration = Duration::from_secs(60);

type Answer = Result<Taken, String>;

/// The pictures the app is taking.
pub struct Screenshots {
    control: Control,
    pending: Mutex<HashMap<String, oneshot::Sender<Answer>>>,
    asked: AtomicU64,
}

impl Screenshots {
    pub fn new(control: Control) -> Self {
        Self {
            control,
            pending: Mutex::default(),
            asked: AtomicU64::default(),
        }
    }

    fn pending(&self) -> MutexGuard<'_, HashMap<String, oneshot::Sender<Answer>>> {
        // Each change of the map is one call, so a panic while it was held left it whole.
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes what the app answers (`screenshot-taken`); an answer to nothing asked is passed over.
    pub fn answer(&self, message: &Value) {
        let request = message["requestId"].as_str();
        let Some(asked) = request.and_then(|request| self.pending().remove(request)) else {
            return;
        };
        let taken = &message["value"];
        let answer = match taken["png"].as_str() {
            Some(png) => Ok(Taken {
                png: png.to_owned(),
                width: taken["width"].as_f64().unwrap_or_default(),
                height: taken["height"].as_f64().unwrap_or_default(),
            }),
            None => {
                let why = message["error"].as_str();
                Err(why.unwrap_or("Althar couldn’t draw the page.").to_owned())
            }
        };
        let _ = asked.send(answer);
    }
}

impl Draws for Screenshots {
    fn draw(&self, shot: Json) -> BoxFuture<'_, Answer> {
        Box::pin(async move {
            let request = format!("shot-{}", self.asked.fetch_add(1, Ordering::Relaxed));
            let (answer, answered) = oneshot::channel();
            self.pending().insert(request.clone(), answer);
            let _forgotten = Forgotten(self, request.clone());
            let shot = serde_json::from_str::<Value>(&shot.text()).unwrap_or_default();
            self.control
                .post(&json!({ "type": "screenshot", "requestId": request, "shot": shot }));
            match tokio::time::timeout(ANSWERS_WITHIN, answered).await {
                Ok(Ok(answer)) => answer,
                _ => Err("Althar’s window for screenshots didn’t answer.".to_owned()),
            }
        })
    }
}

/// Lets go of a request as whoever asked stops waiting.
struct Forgotten<'a>(&'a Screenshots, String);

impl Drop for Forgotten<'_> {
    fn drop(&mut self) {
        self.0.pending().remove(&self.1);
    }
}
