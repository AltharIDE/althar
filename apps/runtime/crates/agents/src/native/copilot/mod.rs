//! GitHub Copilot as the model behind Althar's own loop: which models an account has, a request in the form its model
//! takes (Chat Completions, Responses or Messages), and its answer read as it streams. What signs a request in is the
//! sender's alone (`CopilotSend`): nothing here sees a token.

mod events;
mod http;
mod models;
mod reply;
mod request;

use std::sync::Arc;
use std::time::Duration;

use althar_kit::js::patterns;
use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use hyper::body::Bytes;
use serde_json::Value;

pub use http::{Credential, HttpCopilot, KeepsCredential, copilot_api};
pub use models::copilot_models;
pub use reply::copilot_reply;
pub use request::copilot_request;

use super::{Content, Failed, Initiator, NativeContent, NativeModel, NativeProvider, NativeReply};
use super::{NativeRequest, Purpose};
use crate::json::parse;
use crate::web::NoReply;

patterns! {
    /// The codes a conversation too long for its model is refused by.
    FULL = new(r"context|token_limit|prompt_too_long");
}

/// What a request carries beside its path.
#[derive(Clone, Default)]
pub struct CopilotInput {
    /// Its body, as JSON; none for a request that only reads.
    pub body: Option<String>,
    /// Who it is made for.
    pub initiator: Option<Initiator>,
    /// The session it is of.
    pub session_id: Option<String>,
    /// Whether it carries an image.
    pub vision: bool,
    /// Whether it sums up a conversation.
    pub compaction: bool,
}

/// What it says isn't said: a body is the person's conversation.
impl std::fmt::Debug for CopilotInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CopilotInput")
    }
}

/// An answer, once its head has come.
pub struct CopilotResponse {
    /// Its status.
    pub status: u16,
    /// What its body says it is.
    pub content_type: Option<String>,
    /// Its body, as it comes: none where the status has none.
    pub body: Option<BoxStream<'static, Result<Bytes, NoReply>>>,
}

impl CopilotResponse {
    fn well(&self) -> bool {
        (200..=299).contains(&self.status)
    }

    /// Its body as JSON.
    async fn json(self) -> Result<Value, Failed> {
        let mut whole = Vec::new();
        if let Some(mut body) = self.body {
            while let Some(chunk) = body.next().await {
                whole.extend_from_slice(&chunk.map_err(|_| Failed::new(CUT_OFF))?);
            }
        }
        let text = String::from_utf8_lossy(&whole);
        parse(text.strip_prefix('\u{feff}').unwrap_or(&text)).map_err(|_| Failed::new(UNREADABLE))
    }
}

/// An answer that stopped coming, as Node's `fetch` says it.
const CUT_OFF: &str = "terminated";

/// An answer that isn't JSON. What it was isn't said, as it may be anything.
const UNREADABLE: &str = "GitHub Copilot’s answer couldn’t be read. Try again.";

/// An answer that took too long.
const TOO_LATE: &str = "GitHub Copilot did not answer in time. Try again.";

/// How long the models have to be listed, and one to answer whole.
const LISTED_WITHIN: Duration = Duration::from_secs(45);
const DONE_WITHIN: Duration = Duration::from_secs(3 * 60);

/// Work with a time limit.
async fn within<T>(
    limit: Duration,
    work: impl Future<Output = Result<T, Failed>>,
) -> Result<T, Failed> {
    let done = tokio::time::timeout(limit, work).await;
    done.unwrap_or_else(|_| Err(Failed::new(TOO_LATE)))
}

/// Sends a request signed in, and gives its answer once its head has come. Only the runtime supplies one: a token never
/// enters the agent's environment or its tools' arguments. Let go of, a request is dropped.
pub trait CopilotSend: Send + Sync {
    /// Sends one to a path of Copilot's.
    fn send(
        &self,
        path: &'static str,
        input: CopilotInput,
    ) -> BoxFuture<'static, Result<CopilotResponse, Failed>>;
}

/// Why Copilot refused a request, in words that never repeat what it answered.
pub async fn copilot_failure(response: CopilotResponse) -> Failed {
    let status = response.status;
    let said = match status {
        401 => "GitHub Copilot authentication required. Sign in again.",
        403 => {
            "GitHub Copilot access forbidden. Your organization may need to approve Althar or enable this model."
        }
        402 | 429 => {
            "GitHub Copilot usage limit reached. Check your Copilot plan and try again later."
        }
        500.. => {
            let said = format!("GitHub Copilot service unavailable (HTTP {status}). Try again.");
            return Failed(said);
        }
        _ => {
            // An error's body need not be JSON.
            let body = response.json().await.unwrap_or_default();
            let code = body.get("error").and_then(|error| error.get("code"));
            if !FULL.test(code.and_then(Value::as_str).unwrap_or_default()) {
                return Failed(format!(
                    "GitHub Copilot rejected this request (HTTP {status}). Check the selected model and account access."
                ));
            }
            "GitHub Copilot context window is full. Compact the conversation or start a new one."
        }
    };
    Failed::new(said)
}

/// Copilot, by what sends its requests.
pub struct Copilot(Arc<dyn CopilotSend>);

impl Copilot {
    /// Copilot, its requests sent by this.
    pub fn new(send: Arc<dyn CopilotSend>) -> Self {
        Self(send)
    }
}

impl NativeProvider for Copilot {
    fn models(&self) -> BoxFuture<'static, Result<Vec<NativeModel>, Failed>> {
        let asked = self.0.send("/models", CopilotInput::default());
        Box::pin(within(LISTED_WITHIN, async move {
            let response = asked.await?;
            if !response.well() {
                return Err(copilot_failure(response).await);
            }
            let models = copilot_models(&response.json().await?);
            if models.is_empty() {
                return Err(Failed::new(
                    "GitHub Copilot offers no coding models for this account and application. Check your plan and enterprise policy.",
                ));
            }
            Ok(models)
        }))
    }

    fn complete(&self, request: NativeRequest) -> BoxFuture<'static, Result<NativeReply, Failed>> {
        let send = Arc::clone(&self.0);
        Box::pin(within(DONE_WITHIN, async move {
            let (path, body) = copilot_request(&request);
            let image = |part: &NativeContent| matches!(part, NativeContent::Image { .. });
            let vision = request.messages.iter().any(|message| {
                matches!(&message.content, Content::Parts(parts) if parts.iter().any(image))
            });
            let input = CopilotInput {
                body: Some(crate::json::stringify(&body)),
                initiator: Some(request.initiator),
                session_id: Some(request.session_id.clone()),
                vision,
                compaction: request.purpose == Some(Purpose::Compaction),
            };
            drop(body);
            let response = send.send(path, input).await?;
            if !response.well() {
                return Err(copilot_failure(response).await);
            }
            copilot_reply(response, &request).await
        }))
    }
}
