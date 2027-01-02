//! What a client does with an agent, as data, and what it hears of it: played by the TypeScript client
//! (`packages/provider-adapters/tests/vectors/heardCases.ts`) and by this one.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use althar_agents::connection::{
    AgentInfo, Asks, Checkpoint, ConnectOptions, Connection, Connector, FieldAnswer, McpServer,
    NewSessionOptions, PermissionDecision, PermissionRequest, PromptPart, Question, QuestionAnswer,
    Refusals, Session, SessionEvent, Transport, Turn, question_content,
};
use althar_agents::failures::{AgentError, AgentRequestFailed, Failure};
use althar_agents::json::{Fields, Texts};
use althar_agents::registry::PermissionMeanings;
use althar_kit::background::Listening;
use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::Notify;

type Reads<'a> = std::sync::MutexGuard<'a, Vec<Value>>;

/// What is done once a turn has said something: a message of these words, any, or that it asked something.
#[derive(Clone, Deserialize)]
struct When {
    heard: String,
    #[serde(default)]
    says: Option<String>,
    next: Next,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Next {
    Interrupt,
    Cancel,
    Steer(String),
}

#[derive(Clone, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
enum Step {
    Prompt {
        text: String,
        #[serde(default)]
        parts: Vec<PromptPart>,
        #[serde(default)]
        when: Option<When>,
        #[serde(default)]
        between: usize,
    },
    Steer {
        text: String,
    },
    Interrupt,
    SetOption {
        id: String,
        value: String,
    },
    StopBackground {
        id: String,
        #[serde(default)]
        between: usize,
    },
    NewSession {
        session: SessionCase,
    },
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Server {
    Stdio {
        name: String,
        command: String,
        args: Vec<String>,
        env: Texts,
    },
    Http {
        name: String,
        url: String,
        headers: Texts,
    },
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SessionCase {
    cwd: String,
    mode: Option<String>,
    #[serde(default)]
    mode_option_id: Option<String>,
    #[serde(default)]
    mcp_servers: Vec<Server>,
    #[serde(default)]
    additional_directories: Option<Vec<String>>,
    #[serde(default)]
    meta: Option<Fields>,
    #[serde(default)]
    held: Texts,
    #[serde(default)]
    refusals: Option<String>,
}

impl SessionCase {
    fn options(self) -> NewSessionOptions {
        let server = |server| match server {
            Server::Stdio {
                name,
                command,
                args,
                env,
            } => McpServer::Stdio {
                name,
                command,
                args,
                env,
            },
            Server::Http { name, url, headers } => McpServer::Http { name, url, headers },
        };
        NewSessionOptions {
            cwd: self.cwd,
            mode: self.mode,
            mode_option_id: self.mode_option_id,
            mcp_servers: self.mcp_servers.into_iter().map(server).collect(),
            additional_directories: self.additional_directories,
            meta: self.meta,
            held: self.held,
            refusals: match self.refusals.as_deref() {
                Some("withNext") => Refusals::WithNext,
                _ => Refusals::Resume,
            },
        }
    }
}

/// What the rules say of everything: a decision, that they fail, or never anything.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Decide {
    Said(String),
    As(PermissionDecision),
}

/// What the person answers.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Answer {
    Said(String),
    Picks {
        picks: BTreeMap<String, FieldAnswer>,
    },
    Declines {
        #[serde(rename = "action")]
        _action: String,
    },
}

/// A case.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Case {
    #[serde(default)]
    permissions: PermissionMeanings,
    #[serde(default)]
    fails_in_text: Option<String>,
    #[serde(default)]
    pub expected_version: Option<String>,
    session: SessionCase,
    decide: Decide,
    #[serde(default)]
    answer: Option<Answer>,
    #[serde(default)]
    unsent: Option<String>,
    steps: Vec<Step>,
}

/// What was asked, and whoever waits for it.
#[derive(Default)]
struct Asked {
    said: Mutex<Vec<Value>>,
    told: Notify,
}

impl Asked {
    fn hears(&self, question: Value) {
        self.said().push(question);
        self.told.notify_one();
    }

    fn said(&self) -> Reads<'_> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The error as the comparison has it: what a client is told, and not what the agent wrote to its stderr.
fn said_of(error: &AgentError) -> Value {
    match error {
        AgentError::RequestFailed(failed) => json!({
            "_tag": "AgentRequestFailed",
            "method": failed.method,
            "failure": failed.failure,
            "message": failed.message,
            "resetsAt": failed.resets_at,
            "raw": failed.raw,
        }),
        AgentError::Exited(exited) => {
            json!({ "_tag": "AgentExited", "code": exited.code, "signal": exited.signal })
        }
        AgentError::OptionUnavailable(option) => json!({
            "_tag": "OptionUnavailable",
            "configId": option.config_id,
            "value": option.value,
            "available": option.available,
        }),
        AgentError::TurnInProgress(turn) => {
            json!({ "_tag": "TurnInProgress", "sessionId": turn.session_id })
        }
        AgentError::StartFailed(failed) => {
            json!({ "_tag": "AgentStartFailed", "reason": failed.reason })
        }
    }
}

/// Neither client is held to what the other makes of an update ACP's schema refuses.
fn known(event: &SessionEvent) -> bool {
    !matches!(event, SessionEvent::Other { .. })
}

fn json_of(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).expect("it is JSON")
}

struct Player {
    connection: Connection,
    asked: Arc<Asked>,
    session: Session,
    between: Between,
    /// Sessions moved on from, open until the connection closes.
    before: Vec<Session>,
}

/// What each session said between its turns, as it says it.
#[derive(Default)]
struct Between {
    heard: Vec<Listening<SessionEvent>>,
    said: Vec<Value>,
}

impl Between {
    async fn until(&mut self, count: usize) {
        while self.said.len() < count {
            let listening = self.heard.last().expect("a session is listened to");
            let event = listening.take().await;
            self.take(&event.expect("its session is listened to"));
        }
    }

    fn take(&mut self, event: &SessionEvent) {
        if known(event) {
            self.said.push(json_of(event));
        }
    }
}

impl Player {
    async fn play(&mut self, step: Step) -> Result<Value, AgentError> {
        let session = &self.session;
        Ok(match step {
            Step::Steer { text } => json!({ "steered": session.steer(&text, &[]).await? }),
            Step::Interrupt => {
                session.interrupt().await?;
                json!({})
            }
            Step::SetOption { id, value } => {
                json!({ "options": session.set_option(&id, &value).await? })
            }
            Step::StopBackground { id, .. } => {
                json!({ "stopped": session.stop_background(&id).await? })
            }
            Step::NewSession { session } => {
                let next = self.connection.new_session(session.options()).await?;
                let id = next.id().to_owned();
                self.between.heard.push(next.events());
                self.before.push(std::mem::replace(&mut self.session, next));
                json!({ "sessionId": id })
            }
            Step::Prompt {
                text, parts, when, ..
            } => {
                let mut heard = Map::new();
                let mut events = Vec::new();
                let mut steered = None;
                let failed = match session.prompt(&text, &parts) {
                    Err(error) => Some(error),
                    Ok(mut turn) => {
                        self.turn(&mut turn, when, &mut events, &mut steered)
                            .await?
                    }
                };
                heard.insert("events".to_owned(), events.into());
                if let Some(steered) = steered {
                    heard.insert("steered".to_owned(), steered.into());
                }
                if let Some(error) = failed {
                    heard.insert("failed".to_owned(), said_of(&error));
                }
                heard.insert("options".to_owned(), json_of(&session.options()));
                heard.insert("mode".to_owned(), session.mode().into());
                heard.into()
            }
        })
    }

    /// Reads a turn to its end, doing what is to be done once it has said what it waits for; how it failed.
    async fn turn(
        &self,
        turn: &mut Turn,
        mut when: Option<When>,
        events: &mut Vec<Value>,
        steered: &mut Option<bool>,
    ) -> Result<Option<AgentError>, AgentError> {
        loop {
            let asks = matches!(&when, Some(when) if when.heard == "asked");
            let event = tokio::select! {
                () = self.asked.told.notified(), if asks => {
                    let next = when.take().expect("it waits").next;
                    self.act(next, steered).await?;
                    continue;
                }
                event = turn.next() => event,
            };
            let event = match event {
                None => return Ok(None),
                Some(Err(error)) => return Ok(Some(error)),
                Some(Ok(event)) => event,
            };
            if known(&event) {
                events.push(json_of(&event));
            }
            let says = |when: &&mut When| match &event {
                SessionEvent::AgentMessage { text, .. } => {
                    when.heard == "message" && when.says.as_ref().is_none_or(|says| says == text)
                }
                _ => false,
            };
            if when.as_mut().filter(says).is_some()
                && let Some(when) = when.take()
            {
                self.act(when.next, steered).await?;
            }
        }
    }

    async fn act(&self, next: Next, steered: &mut Option<bool>) -> Result<(), AgentError> {
        match next {
            Next::Interrupt => self.session.interrupt().await,
            Next::Cancel => self.session.cancel().await,
            Next::Steer(text) => {
                let took = self.session.steer(&text, &[]).await?;
                *steered = Some(took);
                // Words it didn't take leave its turn as it was.
                if !took {
                    self.session.interrupt().await?;
                }
                Ok(())
            }
        }
    }
}

fn info_of(info: &AgentInfo) -> Value {
    json_of(info)
}

/// A worker that says this rather than send its work back.
fn unsent(message: String) -> Checkpoint {
    Arc::new(move || {
        let failed = AgentRequestFailed {
            method: "workspace/checkpoint".to_owned(),
            failure: Failure::Transient,
            message: message.clone(),
            resets_at: None,
            raw: None,
        };
        Box::pin(async { Err(failed) })
    })
}

/// What this client hears of a case, from the agent at the other end of `transport`; all of it closed before it returns.
pub async fn heard(case: Case, connector: &Connector, transport: Transport) -> Value {
    let asked = Arc::new(Asked::default());
    let mut heard = Map::new();
    let hears = asked.clone();
    let decide = case.decide.clone();
    let on_permission =
        move |request: PermissionRequest| -> BoxFuture<'static, PermissionDecision> {
            hears.hears(json_of(&request));
            let decide = decide.clone();
            Box::pin(async move {
                match decide {
                    Decide::As(decision) => decision,
                    Decide::Said(said) if said == "never" => std::future::pending().await,
                    Decide::Said(_) => panic!("no rules"),
                }
            })
        };
    let hears = asked.clone();
    let on_question = case.answer.clone().map(|answer| -> Asks {
        Arc::new(move |question: Question| {
            hears.hears(json_of(&question));
            let answer = answer.clone();
            Box::pin(async move {
                match answer {
                    Answer::Picks { picks } => {
                        let content = question_content(&question, &picks);
                        QuestionAnswer::Accept { content }
                    }
                    Answer::Declines { .. } => QuestionAnswer::Decline,
                    Answer::Said(said) if said == "never" => std::future::pending().await,
                    Answer::Said(_) => panic!("no one is there"),
                }
            })
        })
    });
    let connecting = connector.connect(ConnectOptions {
        transport,
        checkpoint: case.unsent.map(unsent),
        on_permission: Arc::new(on_permission),
        permissions: case.permissions,
        fails_in_text: case.fails_in_text,
        on_question,
        on_spawn: None,
    });
    let mut steps = Vec::new();
    let mut between = Between::default();
    let connection = match connecting.await {
        Ok(connection) => Some(connection),
        Err(error) => {
            heard.insert("failed".to_owned(), said_of(&error));
            None
        }
    };
    if let Some(connection) = connection {
        heard.insert("info".to_owned(), info_of(connection.info()));
        match connection.new_session(case.session.options()).await {
            Err(error) => {
                heard.insert("failed".to_owned(), said_of(&error));
                connection.close().await;
            }
            Ok(session) => {
                between.heard.push(session.events());
                let mut player = Player {
                    connection,
                    asked: asked.clone(),
                    session,
                    between,
                    before: Vec::new(),
                };
                for step in case.steps {
                    let waits = match &step {
                        Step::Prompt { between, .. } | Step::StopBackground { between, .. } => {
                            *between
                        }
                        _ => 0,
                    };
                    let done = player.play(step).await;
                    let failed = |error| json!({ "failed": said_of(&error) });
                    steps.push(done.unwrap_or_else(failed));
                    player.between.until(waits).await;
                }
                between = player.between;
                player.session.close().await;
                for session in player.before.into_iter().rev() {
                    session.close().await;
                }
                player.connection.close().await;
            }
        }
    }
    for event in std::mem::take(&mut between.heard)
        .iter()
        .flat_map(|one| one.clear())
    {
        between.take(&event);
    }
    heard.insert("steps".to_owned(), steps.into());
    heard.insert("asked".to_owned(), asked.said().clone().into());
    heard.insert("between".to_owned(), between.said.into());
    heard.into()
}
