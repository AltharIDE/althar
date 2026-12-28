//! The agent's end of a connection: what Althar asks of it over ACP, answered as any agent answers it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::{Queue, Work};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::instructions::instructions;
use super::options::{options_of, set_option};
use super::session::Session;
use super::tools::{Bench, Kind, Reach, native_tools, random_id, start_servers};
use super::turn::Turn;
use super::{Content, Failed, NativeMessage, NativeOptions, NativeProvider, Role, Shared};
use crate::connection::rpc::{Answer, Peer, Reply, Rpc, method_not_found};
use crate::connection::wire::{self, Tap};
use crate::connection::{Input, Output};
use crate::json::text;

/// How much of what crosses waits to be read, each way.
const HELD: usize = 64 * 1024;

fn internal(failed: &Failed) -> Value {
    json!({ "code": -32603, "message": format!("Internal error: {failed}") })
}

fn invalid(params: Value, why: &str) -> Value {
    json!({ "code": -32602, "message": format!("Invalid params: {why}"), "data": params })
}

struct Agent {
    shared: Arc<Shared>,
    provider: Arc<dyn NativeProvider>,
    options: NativeOptions,
    rpc: Rpc,
    /// Over once the connection is.
    over: CancellationToken,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    works: Mutex<Vec<Work<()>>>,
}

/// An agent, by the end Althar writes to and reads from, and what serves it until that is let go of.
pub(super) fn serve(
    shared: &Arc<Shared>,
    provider: Arc<dyn NativeProvider>,
    options: NativeOptions,
) -> (Input, Output, impl Future<Output = ()> + Send + 'static) {
    let (input, hears) = tokio::io::duplex(HELD);
    let (says, output) = tokio::io::duplex(HELD);
    let out = Queue::unbounded();
    let rpc = Rpc::new(out.clone());
    let agent = Arc::new(Agent {
        shared: Arc::clone(shared),
        provider,
        options,
        rpc: rpc.clone(),
        over: CancellationToken::new(),
        sessions: Mutex::default(),
        works: Mutex::default(),
    });
    let serving = async move {
        let writes = {
            let (rpc, out) = (rpc.clone(), out.clone());
            let write = |looping| async move {
                let _ = wire::write(looping, Box::new(says), Tap::new(None), rpc, out).await;
            };
            let shared = &agent.shared;
            let name = "writing for Althar's own agent";
            shared.background.run(name, &shared.scope, write)
        };
        let peer = Arc::new(Hears(Arc::clone(&agent)));
        wire::read(Box::new(hears), Tap::new(None), rpc, out.clone(), peer).await;
        agent.over.cancel();
        // Whatever it had begun is stopped, and recorded as such, before it is gone.
        loop {
            let works = std::mem::take(&mut *agent.works());
            if works.is_empty() {
                break;
            }
            for work in works {
                work.join().await;
            }
        }
        let sessions: Vec<_> = agent.sessions().drain().collect();
        for (_, session) in sessions {
            session.close().await;
        }
        out.close();
        writes.join().await;
    };
    (Box::new(input), Box::new(output), serving)
}

impl Agent {
    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn works(&self) -> MutexGuard<'_, Vec<Work<()>>> {
        self.works.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Works an answer out aside from what is read next.
    fn answers(&self, reply: Reply, work: impl Future<Output = Answer> + Send + 'static) {
        let shared = &self.shared;
        let work = async move { reply.send(work.await) };
        let name = "answering for Althar's own agent";
        let work = shared.background.fork(name, &shared.scope, work);
        let mut works = self.works();
        works.retain(|work| !work.is_finished());
        works.push(work);
    }

    fn session(&self, params: &Value) -> Result<Arc<Session>, Value> {
        let id = text(params.as_object(), "sessionId").unwrap_or_default();
        let session = self.sessions().get(id).cloned();
        session.ok_or_else(|| invalid(json!({ "sessionId": id }), "The session has ended."))
    }

    async fn start(&self, params: &Value) -> Result<Value, Failed> {
        let over = self.over.child_token();
        let started = self.started(params, over.clone()).await;
        if started.is_err() {
            over.cancel();
        }
        started
    }

    async fn started(&self, params: &Value, over: CancellationToken) -> Result<Value, Failed> {
        let models = tokio::select! {
            biased;
            () = over.cancelled() => return Err(Failed::new("This operation was aborted")),
            models = self.provider.models() => models?,
        };
        if models.is_empty() {
            return Err(Failed::new(
                "GitHub Copilot offers no usable models for this account.",
            ));
        }
        let cwd = text(params.as_object(), "cwd").unwrap_or_default();
        let shared = &self.shared;
        let bench = Bench {
            cwd: cwd.to_owned(),
            env: self.options.env.clone(),
            processes: shared.processes.clone(),
            keeper: self.options.processes.clone(),
        };
        let reach = Reach {
            bench: &bench,
            web: &shared.web,
            background: &shared.background,
            scope: &shared.scope,
        };
        let given = params.get("mcpServers").unwrap_or(&Value::Null);
        let (offered, servers) = start_servers(reach, given, &over).await?;
        let told = {
            let (cwd, options) = (cwd.to_owned(), self.options.clone());
            tokio::task::spawn_blocking(move || instructions(&cwd, &options)).await
        };
        let told = told.unwrap_or_else(|stopped| Err(Failed(stopped.to_string())));
        let begun = told.and_then(|told| Ok((told, random_id()?)));
        let (told, id) = match begun {
            Ok(begun) => begun,
            Err(failed) => {
                servers.close().await;
                return Err(failed);
            }
        };
        let offline = self.options.offline;
        let own = native_tools().into_iter();
        let own = own.filter(|tool| !offline || tool.kind != Kind::Execute);
        let tools = own.chain(offered).collect();
        let told = NativeMessage::new(Role::System, Content::Text(told));
        let session = Session::new(id.clone(), (models, tools, servers), bench, over, told);
        let options = options_of(&session.models, &session.settings());
        self.sessions().insert(id.clone(), Arc::new(session));
        Ok(json!({ "sessionId": id, "configOptions": options }))
    }

    fn set(&self, params: Value) -> Answer {
        let session = self.session(&params)?;
        if session.is_working() {
            let why = "Stop the turn before changing its model or mode.";
            return Err(invalid(params, why));
        }
        let asked = params.as_object();
        let value = match params.get("value") {
            Some(Value::String(value)) => value.clone(),
            Some(value) => value.to_string(),
            None => "undefined".to_owned(),
        };
        let id = text(asked, "configId").unwrap_or_default();
        match set_option(&session, id, &value) {
            Some(options) => Ok(json!({ "configOptions": options })),
            None => Err(invalid(params, "This option is not available.")),
        }
    }
}

/// Hears what Althar asks.
struct Hears(Arc<Agent>);

impl Peer for Hears {
    fn notified(&self, method: &str, params: Option<Value>) {
        if method == "session/cancel"
            && let Ok(session) = self.0.session(&params.unwrap_or_default())
        {
            session.cancel();
        }
    }

    fn asked(&self, method: &str, params: Option<Value>, reply: Reply) {
        let params = params.unwrap_or_default();
        let agent = Arc::clone(&self.0);
        match method {
            "initialize" => reply.send(Ok(json!({
                "protocolVersion": 1,
                "agentInfo": { "name": "Althar · GitHub Copilot", "version": "1" },
                "agentCapabilities": {
                    "loadSession": false,
                    "mcpCapabilities": { "http": true, "sse": false },
                    "sessionCapabilities": { "close": {} },
                    "promptCapabilities": { "image": true, "embeddedContext": true },
                },
                "authMethods": [],
            }))),
            "session/new" => self.0.answers(reply, async move {
                agent
                    .start(&params)
                    .await
                    .map_err(|failed| internal(&failed))
            }),
            "session/set_config_option" => reply.send(agent.set(params)),
            "session/close" => match agent.session(&params) {
                Ok(session) => self.0.answers(reply, async move {
                    session.close().await;
                    agent.sessions().remove(&session.id);
                    Ok(json!({}))
                }),
                Err(error) => reply.send(Err(error)),
            },
            "session/prompt" => {
                let session = match agent.session(&params) {
                    Ok(session) => session,
                    Err(error) => return reply.send(Err(error)),
                };
                // Begun as it is heard, so a stop that comes right after stops it.
                let Some(signal) = session.begin() else {
                    let why = "A turn is already running.";
                    return reply.send(Err(invalid(params, why)));
                };
                let turn = Turn {
                    session,
                    provider: Arc::clone(&agent.provider),
                    rpc: agent.rpc.clone(),
                    signal,
                };
                self.0.answers(reply, async move {
                    let ended = turn.run(params.get("prompt")).await;
                    ended.map_err(|failed| internal(&failed))
                });
            }
            method => reply.send(Err(method_not_found(method))),
        }
    }
}
