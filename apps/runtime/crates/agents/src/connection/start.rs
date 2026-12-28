//! Starting a session: in the mode it is told, never the one the agent defaults to, with what it is held to
//! (docs/architecture/03, ADR-007).

use std::fmt;
use std::sync::Arc;

use agent_client_protocol_schema::v1::SessionConfigOption;
use serde::Deserialize as _;
use serde_json::{Map, Value, json};
use tokio::sync::oneshot;

use super::client::Client;
use super::events::{ConfigOption, OptionKind};
use super::normalize_options;
use super::session::{Kept, Session, SessionState};
use super::turn;
use crate::failures::{AgentError, OptionUnavailable};
use crate::json::{Fields, Texts};

/// An MCP server a session may use. Althar gives every session its own tools this way.
#[derive(Clone, PartialEq, Eq)]
pub enum McpServer {
    /// One that runs as a program.
    Stdio {
        /// Its name.
        name: String,
        /// What it is started by.
        command: String,
        /// With these.
        args: Vec<String>,
        /// And these variables.
        env: Texts,
    },
    /// One at an address.
    Http {
        /// Its name.
        name: String,
        /// Where it is.
        url: String,
        /// What each request to it carries.
        headers: Texts,
    },
}

/// Its variables and headers hold secrets: only its name is said.
impl fmt::Debug for McpServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Stdio { name, .. } | Self::Http { name, .. }) = self;
        write!(f, "McpServer({name})")
    }
}

impl McpServer {
    fn asked(&self) -> Value {
        let named = |texts: &Texts| {
            let each = texts.iter();
            let each = each.map(|(name, value)| json!({ "name": name, "value": value }));
            Value::from_iter(each)
        };
        match self {
            Self::Stdio {
                name,
                command,
                args,
                env,
            } => json!({ "name": name, "command": command, "args": args, "env": named(env) }),
            Self::Http { name, url, headers } => {
                json!({ "type": "http", "name": name, "url": url, "headers": named(headers) })
            }
        }
    }
}

/// How a refusal is explained (ADR-019).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Refusals {
    /// At the turn's end, as a turn of its own, which the agent answers.
    #[default]
    Resume,
    /// Never by starting a turn for it, for an agent that talks with the person, whose every turn is a reply they read:
    /// a refusal that stopped the turn goes before the next prompt's text, and one the agent carried on past is dropped,
    /// as it has worked around it.
    WithNext,
}

/// What a session is started with.
#[derive(Clone, Default)]
pub struct NewSessionOptions {
    /// The folder it works in.
    pub cwd: String,
    /// The mode to start in: a session never runs in the mode the agent defaults to (ADR-007). None only for an agent
    /// that has no modes and asks by what `meta` holds it to (the registry's entry says so): one that offers modes after
    /// all is refused, as its entry no longer says what it is.
    pub mode: Option<String>,
    /// The id of the agent's mode option (the registry's `options.mode`). Without it, the option in the `mode` category
    /// is used.
    pub mode_option_id: Option<String>,
    /// The servers it may use.
    pub mcp_servers: Vec<McpServer>,
    /// Folders it works in beside `cwd`.
    pub additional_directories: Option<Vec<String>>,
    /// Extra `_meta` for `session/new`: the registry's `sessionMeta`.
    pub meta: Option<Fields>,
    /// Config options held at a value for the session's whole life, such as one that approves every request while on
    /// (Copilot's `allow_all`): set as it starts, where the agent offers them, and set back whenever the agent says one
    /// moved. Where it can't be set back, the turn is stopped as failed, and the session takes no more prompts.
    pub held: Texts,
    /// How a refusal is explained.
    pub refusals: Refusals,
}

/// What `_meta` holds isn't said: a launch may put anything in it.
impl fmt::Debug for NewSessionOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewSessionOptions")
            .field("cwd", &self.cwd)
            .field("mode", &self.mode)
            .field("mcp_servers", &self.mcp_servers)
            .field("refusals", &self.refusals)
            .finish_non_exhaustive()
    }
}

/// What the client needs of the agent's own word to run its sessions.
#[derive(Clone, Copy)]
pub(super) struct Abilities {
    pub(super) takes: super::Takes,
    pub(super) steering: bool,
    pub(super) closes: bool,
}

/// The options an agent answers with, those that can't be read left out.
pub(super) fn options_in(answer: &Value) -> Vec<ConfigOption> {
    let options = answer.get("configOptions").and_then(Value::as_array);
    let read = |option: &Value| SessionConfigOption::deserialize(option).ok();
    let options: Vec<_> = options.into_iter().flatten().filter_map(read).collect();
    normalize_options(&options)
}

fn unavailable(id: &str, value: &str, available: Vec<String>) -> AgentError {
    AgentError::OptionUnavailable(OptionUnavailable {
        config_id: id.to_owned(),
        value: value.to_owned(),
        available,
    })
}

/// Asks the agent for a session, known by its id the moment its answer is read.
async fn asked(
    client: &Arc<Client>,
    options: &NewSessionOptions,
    state: &Arc<SessionState>,
) -> Result<(String, Value), AgentError> {
    let mut params = Map::new();
    params.insert("cwd".to_owned(), options.cwd.as_str().into());
    let servers = options.mcp_servers.iter().map(McpServer::asked);
    params.insert("mcpServers".to_owned(), servers.collect());
    if let Some(directories) = &options.additional_directories {
        params.insert("additionalDirectories".to_owned(), json!(directories));
    }
    if let Some(meta) = &options.meta {
        params.insert("_meta".to_owned(), meta.clone().into());
    }
    let _starting = client.starting();
    let (told, answer) = oneshot::channel();
    let (here, state) = (client.clone(), state.clone());
    let heard = move |answer: super::rpc::Answer| {
        // Cut off meanwhile, by a startup's own limit, no one is left to have it.
        if told.is_closed() {
            return;
        }
        let answer = answer.and_then(|answer| {
            let session = answer.get("sessionId").and_then(Value::as_str);
            let session = session.map(str::to_owned).ok_or_else(
                || json!({ "message": "The agent started a session and didn't say which." }),
            )?;
            here.started(&session, &state);
            Ok((session, answer))
        });
        let _ = told.send(answer);
    };
    client.rpc.request("session/new", params.into(), heard);
    match answer.await {
        Ok(Ok(started)) => Ok(started),
        Ok(Err(cause)) => Err(client.failure("session/new", cause).await),
        Err(_) => Err(client
            .failure("session/new", super::rpc::closed_error())
            .await),
    }
}

/// Starts a session. One that can't be put where it is told to be is closed at once.
pub(super) async fn start(
    client: &Arc<Client>,
    abilities: Abilities,
    options: NewSessionOptions,
) -> Result<Session, AgentError> {
    let state = SessionState::new();
    let (id, answer) = asked(client, &options, &state).await?;
    let offered = options_in(&answer);
    let modes = answer.get("modes").filter(|modes| !modes.is_null());
    let said = |mode: &Value, key: &str| Some(mode.get(key)?.as_str()?.to_owned());
    let mode = modes.and_then(|modes| said(modes, "currentModeId"));
    let legacy: Vec<String> = modes
        .and_then(|modes| modes.get("availableModes")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|mode| said(mode, "id"))
        .collect();
    state.set(offered, mode.unwrap_or_default());

    let mode_option = state.mode_option(options.mode_option_id.as_deref());
    let mode_key = options.mode_option_id.as_deref().unwrap_or("mode");
    // A mode held where the agent offers only its legacy modes, no option to hold it by: set back by `session/set_mode`.
    let held_mode = (mode_option.is_none() && !legacy.is_empty())
        .then(|| options.held.iter().find(|(id, _)| *id == mode_key))
        .flatten();
    let kept = Arc::new(Kept {
        id,
        mode_option_id: options.mode_option_id.clone(),
        mode_key: mode_key.to_owned(),
        held_mode: held_mode.map(|(_, mode)| mode.to_owned()),
        held: options.held.clone(),
        refusals: options.refusals,
        abilities,
    });
    // Its own from here on: let go of before it is given to the caller, it is closed.
    let session = Session::new(client.clone(), state, kept);
    let put = put(&session, &options, mode_option, modes.is_some(), legacy).await;
    if let Err(error) = put {
        session.close().await;
        return Err(error);
    }
    turn::read(&session);
    Ok(session)
}

/// The mode is set before anything else, and checked. Agents expose it as a config option, or as legacy session modes;
/// an agent with neither can't be made to ask, so the session is refused, unless it is one that asks by its `_meta` and
/// is started with no mode.
async fn put(
    session: &Session,
    options: &NewSessionOptions,
    option: Option<ConfigOption>,
    has_modes: bool,
    legacy: Vec<String>,
) -> Result<(), AgentError> {
    match (&options.mode, option) {
        (None, Some(option)) => return Err(unavailable(&option.id, "", option.values)),
        (None, None) if !legacy.is_empty() => return Err(unavailable("mode", "", legacy)),
        (None, None) => {}
        (Some(mode), Some(option)) => {
            session.set_option(&option.id, mode).await?;
            if session.mode() != *mode {
                return Err(unavailable(&option.id, mode, option.values));
            }
        }
        (Some(mode), None) if has_modes && legacy.contains(mode) => session.set_mode(mode).await?,
        (Some(mode), None) => return Err(unavailable("mode", mode, legacy)),
    }
    // Where the agent can't be held there, the session is refused, as for a mode it can't be put in: an agent that
    // answers yes and leaves the option where it was is held no more than one that answers no.
    for (id, value) in session.kept.loose(&session.options()) {
        session.set_option(&id, &value).await?;
    }
    let now = session.options();
    if let Some((id, value)) = session.kept.loose(&now).into_iter().next() {
        let option = now.into_iter().find(|option| option.id == id);
        let selects = option.filter(|option| option.kind == OptionKind::Select);
        let available = selects.map(|option| option.values).unwrap_or_default();
        return Err(unavailable(&id, &value, available));
    }
    Ok(())
}
