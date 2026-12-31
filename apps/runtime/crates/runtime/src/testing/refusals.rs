//! The calls an end-to-end spec has the runtime refuse (apps/desktop/src/runtime/refusals.ts; e2e/driver/refusals.ts), by
//! their names in the file `ALTHAR_REFUSES` names, read as each call comes: answered as the workspace answers what it can't
//! do, and never handled.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_protocol::frames::{Incoming, Outgoing};
use althar_wire::wire;
use serde_json::{Value, json};
use tokio::sync::Mutex;

/// What each refused call says.
const REFUSED: &str = "The test’s workspace refused it.";

/// A connection's frames in, but for the calls refused.
pub struct Allowed<I, O> {
    incoming: I,
    outgoing: Arc<Mutex<O>>,
    file: Option<PathBuf>,
}

/// The way its frames go out, which the refusals go by too.
pub struct Answers<O>(Arc<Mutex<O>>);

/// A connection's two ways, its calls named in `file` as they come refused; without one, none.
pub fn refusing<I: Incoming, O: Outgoing>(
    (incoming, outgoing): (I, O),
    file: Option<PathBuf>,
) -> (Allowed<I, O>, Answers<O>) {
    let outgoing = Arc::new(Mutex::new(outgoing));
    let allowed = Allowed {
        incoming,
        outgoing: outgoing.clone(),
        file,
    };
    (allowed, Answers(outgoing))
}

/// None written yet, or one being written, refuses nothing.
fn refused_in(file: &Path) -> Vec<Value> {
    let named = std::fs::read(file).ok();
    named
        .and_then(|named| serde_json::from_slice(&named).ok())
        .unwrap_or_default()
}

/// The id of the call a frame asks, where it is one `file` names.
fn refused_call(frame: &[u8], file: &Path) -> Option<Value> {
    // In the contract's own encoding, `[0, message]`.
    let sent = wire::decode_json(frame).ok()?;
    let message = &sent[1];
    let asks = sent[0].as_f64() == Some(0.0) && message["_tag"] == "Request";
    (asks && refused_in(file).contains(&message["tag"])).then(|| message["id"].clone())
}

impl<I: Incoming, O: Outgoing> Incoming for Allowed<I, O> {
    async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        loop {
            let Some(frame) = self.incoming.next().await? else {
                return Ok(None);
            };
            let refused = (self.file.as_deref()).and_then(|file| refused_call(&frame, file));
            let Some(id) = refused else {
                return Ok(Some(frame));
            };
            let error =
                json!({ "_tag": "ApiError", "reason": "RequestFailed", "message": REFUSED });
            let cause = json!([{ "_tag": "Fail", "error": error }]);
            let exit = json!({ "_tag": "Failure", "cause": cause });
            let answer = json!([1, { "_tag": "Exit", "requestId": id, "exit": exit }]);
            let answer = wire::encode_json(&answer).map_err(io::Error::other)?;
            self.outgoing.lock().await.send(answer).await?;
        }
    }
}

impl<O: Outgoing> Outgoing for Answers<O> {
    async fn send(&mut self, body: Vec<u8>) -> io::Result<()> {
        self.0.lock().await.send(body).await
    }

    async fn close(&mut self) {
        self.0.lock().await.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Said(Vec<Vec<u8>>);

    impl Incoming for Said {
        async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
            Ok((!self.0.is_empty()).then(|| self.0.remove(0)))
        }
    }

    #[derive(Clone, Default)]
    struct Heard(Arc<std::sync::Mutex<Vec<Value>>>);

    impl Outgoing for Heard {
        async fn send(&mut self, body: Vec<u8>) -> io::Result<()> {
            let said = wire::decode_json(&body).unwrap();
            self.0.lock().unwrap().push(said);
            Ok(())
        }

        async fn close(&mut self) {}
    }

    #[tokio::test]
    async fn answers_a_call_named_itself_and_hands_on_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("refused.json");
        let call = |id: &str, tag: &str| {
            let request = json!([0, { "_tag": "Request", "id": id, "tag": tag, "payload": {} }]);
            wire::encode_json(&request).unwrap()
        };
        let asked = vec![
            call("1", "Send"),
            call("2", "StopTask"),
            wire::encode_json(&json!([1])).unwrap(),
        ];
        let handed_on = |refused: Option<PathBuf>, heard: Heard| {
            let ways = (Said(asked.clone()), heard);
            let (mut allowed, _answers) = refusing(ways, refused);
            async move {
                let mut frames = Vec::new();
                while let Some(frame) = allowed.next().await.unwrap() {
                    frames.push(frame);
                }
                frames
            }
        };
        // Nothing written yet refuses nothing, as no file named does.
        assert_eq!(handed_on(None, Heard::default()).await, asked);
        assert_eq!(handed_on(Some(file.clone()), Heard::default()).await, asked);
        std::fs::write(&file, r#"["Send"]"#).unwrap();
        let heard = Heard::default();
        assert_eq!(handed_on(Some(file), heard.clone()).await, asked[1..]);
        let heard = heard.0.lock().unwrap().clone();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0][1]["requestId"], "1");
        let error = &heard[0][1]["exit"]["cause"][0]["error"];
        assert_eq!(error["message"], REFUSED);
    }
}
