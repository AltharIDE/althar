//! Althar's own agent (`provider-adapters/src/native`): the loop Althar runs itself where the person's account gives only
//! a model, as GitHub Copilot's does. It asks the model, does what it asks for with Althar's permission, and answers it,
//! turn after turn. It stands at the other end of a connection like any agent (`Transport::InProcess`), so the runtime
//! drives it as it drives the others, and no program but its tools' runs.

mod agent;
mod compact;
mod copilot;
mod decoder;
mod instructions;
mod options;
mod session;
mod tools;
mod turn;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_kit::background::{Background, Scope, Work};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

pub use copilot::{
    Copilot, CopilotInput, CopilotResponse, CopilotSend, Credential, HttpCopilot, KeepsCredential,
    copilot_api, copilot_failure, copilot_models, copilot_reply, copilot_request,
};
pub use tools::{NativeProcess, NativeProcesses};

use crate::connection::Transport;
use crate::json::{Fields, number_value};
use crate::processes::Processes;
use crate::system::Variables;
use althar_web::Web;

/// Why something of this agent's failed, in words to show.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Failed(pub String);

impl Failed {
    /// It failed for this.
    pub fn new(why: impl Into<String>) -> Self {
        Self(why.into())
    }
}

/// A count, as JSON writes it: a whole one with no point.
fn count<S: Serializer>(count: &f64, to: S) -> Result<S::Ok, S::Error> {
    number_value(*count).serialize(to)
}

/// How a model is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    /// Chat Completions.
    Chat,
    /// Responses.
    Responses,
    /// Messages.
    Messages,
}

/// A model the account has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeModel {
    /// Its id.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// How many tokens it holds.
    #[serde(serialize_with = "count")]
    pub context: f64,
    /// How many it answers with at most.
    #[serde(serialize_with = "count")]
    pub output: f64,
    /// Whether it reads images.
    pub images: bool,
    /// How it is asked: Chat Completions where it doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<Protocol>,
    /// The efforts it can be asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub efforts: Option<Vec<String>>,
    /// Whether it decides itself how long it thinks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adaptive_thinking: bool,
}

/// A part of a message.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum NativeContent {
    /// Words.
    Text {
        /// What they are.
        text: String,
    },
    /// An image.
    Image {
        /// It, in base64.
        data: String,
        /// Its kind.
        #[serde(rename = "mimeType")]
        mime_type: String,
    },
}

impl NativeContent {
    /// Its words, where it is words.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            Self::Image { .. } => None,
        }
    }
}

/// What a message says.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Content {
    /// Words alone.
    Text(String),
    /// Several parts.
    Parts(Vec<NativeContent>),
}

/// Whose a message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Althar's instructions.
    System,
    /// The person's.
    User,
    /// The model's.
    Assistant,
    /// What a tool answered.
    Tool,
}

/// A tool the model asks for.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeCall {
    /// Its id.
    pub id: String,
    /// The tool.
    pub name: String,
    /// What it is given.
    pub input: Fields,
}

/// What a model said in its own form, its reasoning among it, kept only for the model that said it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Continuation {
    /// The model.
    pub model: String,
    /// How it was asked.
    pub protocol: Protocol,
    /// What it said.
    pub items: Vec<Value>,
}

/// One message of a conversation.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMessage {
    /// Whose it is.
    pub role: Role,
    /// What it says.
    pub content: Content,
    /// What it asks for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<NativeCall>>,
    /// The call it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// What the model said in its own form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<Continuation>,
}

impl NativeMessage {
    /// One that only says something.
    pub fn new(role: Role, content: Content) -> Self {
        Self {
            role,
            content,
            tools: None,
            tool_call_id: None,
            continuation: None,
        }
    }
}

/// How many tokens an answer took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NativeUsage {
    /// What was read.
    #[serde(serialize_with = "count")]
    pub input: f64,
    /// What was written.
    #[serde(serialize_with = "count")]
    pub output: f64,
}

/// Why a model stopped before it was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// It wrote as much as it may.
    MaxTokens,
    /// It declined.
    Refusal,
}

/// What a model answered.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct NativeReply {
    /// What it said.
    pub text: String,
    /// What it asks for.
    pub tools: Vec<NativeCall>,
    /// What it said in its own form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<Continuation>,
    /// What it took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<NativeUsage>,
    /// Why it stopped early, where it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<StopReason>,
}

/// A tool as a model is offered it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferedTool {
    /// What the model calls it by.
    pub name: String,
    /// What it does.
    pub description: String,
    /// What it takes, as a JSON schema.
    pub input_schema: Value,
}

/// Who a request is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Initiator {
    /// The person, who asked.
    User,
    /// The agent, going on with its work.
    Agent,
}

/// What a request is for, where it isn't the conversation itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    /// Summing the conversation up.
    Compaction,
}

/// Hears an answer's words as they come.
pub type OnText = Arc<dyn Fn(&str) + Send + Sync>;

/// What a model is asked.
#[derive(Clone)]
pub struct NativeRequest {
    /// The model.
    pub model: NativeModel,
    /// The conversation.
    pub messages: Vec<Arc<NativeMessage>>,
    /// The tools it may ask for.
    pub tools: Vec<OfferedTool>,
    /// Who it is asked for.
    pub initiator: Initiator,
    /// The session it is of.
    pub session_id: String,
    /// How hard it is to try.
    pub effort: Option<String>,
    /// What it is for.
    pub purpose: Option<Purpose>,
    /// Hears its words as they come.
    pub on_text: OnText,
}

/// The model behind the loop. Work of either let go of is dropped, its request with it.
pub trait NativeProvider: Send + Sync {
    /// The models the account has.
    fn models(&self) -> BoxFuture<'static, Result<Vec<NativeModel>, Failed>>;
    /// Asks one.
    fn complete(&self, request: NativeRequest) -> BoxFuture<'static, Result<NativeReply, Failed>>;
}

/// How one agent works.
#[derive(Clone, Default)]
pub struct NativeOptions {
    /// What records the processes it starts.
    pub processes: Option<Arc<dyn NativeProcesses>>,
    /// What its commands' environment is given.
    pub env: Variables,
    /// The folder of the skills it is told of.
    pub skills: Option<String>,
    /// Whether the project isn't trusted: its own instructions aren't read.
    pub untrusted: bool,
    /// Whether it runs no commands.
    pub offline: bool,
}

/// How long the agents still at work are waited for as the runtime stops.
const LEFT_WITHIN: Duration = Duration::from_secs(5);

/// Althar's own agents, each at the other end of a connection.
#[derive(Clone)]
pub struct Natives(Arc<Shared>);

struct Shared {
    processes: Processes,
    web: Web,
    background: Background,
    scope: Arc<Scope>,
    works: Mutex<Vec<Work<()>>>,
}

impl Natives {
    /// Agents whose tools' processes `processes` starts, and whose servers are asked over `web`.
    pub fn new(processes: &Processes, web: &Web) -> Self {
        Self(Arc::new(Shared {
            processes: processes.clone(),
            web: web.clone(),
            background: processes.background().clone(),
            scope: Arc::new(Scope::new()),
            works: Mutex::default(),
        }))
    }

    /// One, by the end Althar connects to. It goes, with all it started, once that end is let go of.
    pub fn agent(&self, provider: Arc<dyn NativeProvider>, options: NativeOptions) -> Transport {
        let (input, output, serving) = agent::serve(&self.0, provider, options);
        let shared = &self.0;
        let work = shared
            .background
            .run("Althar's own agent", &shared.scope, |_| serving);
        let mut works = shared.works.lock().unwrap_or_else(PoisonError::into_inner);
        works.retain(|work| !work.is_finished());
        works.push(work);
        drop(works);
        Transport::InProcess { input, output }
    }

    /// Waits, for a time, for the agents whose connection has closed to have stopped all they started, then lets go of
    /// everything: the runtime stops.
    pub async fn close(&self) {
        let works =
            std::mem::take(&mut *self.0.works.lock().unwrap_or_else(PoisonError::into_inner));
        let over = async {
            for work in works {
                work.join().await;
            }
        };
        tokio::select! {
            () = over => {}
            () = self.0.background.clock().sleep(LEFT_WITHIN) => {}
        }
        self.0.scope.close().await;
    }
}
