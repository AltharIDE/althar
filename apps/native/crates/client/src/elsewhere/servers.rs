//! This computer's own MCP servers, added to the workspace a window is on (Electron's `main/workspaces/servers.ts`): what
//! their settings write out, tokens included, never reaches a window, which is told only each server's name and the
//! variables it reads ([`shown_of`]); the person is asked in a dialog of the system's own ([`ask_dialog`]), and the shell
//! adds those they chose through a connection of its own to the workspace ([`add_to`], [`add_through`]). A workspace that
//! doesn't answer in time, or whose window or connection goes meanwhile, is given up on, and the window says so. The skills
//! the person added here from GitHub reach a window only as the runtime says them ([`own_skills_in`]).
//!
//! Not ported: Electron's `MessagePortMain` and its RPC client. A workspace is reached through the [`Adder`] port, which
//! [`Client`] implements with `AddServer`, and the connection's opening is a closure given to [`add_to`]. An `AbortSignal`
//! is a [`Signal`]: a [`Cancel`] that also says whether it was the person pressing Add again. A connection that opens
//! after it was given up on is closed by being dropped with the abandoned opening, not by a late `close`. A server's
//! variables are read in the order of its maps' keys (sorted), where Electron reads them in the order written.

use std::cell::Cell;
use std::rc::Rc;

use althar_contract::{AddServerPayload, Client, NewServer, SyncedAgent};
use althar_store::sync::Runtime;
use althar_words::words;
use futures_lite::future::{self, BoxedLocal};

use super::cancel::Cancel;
use super::model::{OwnSkill, ServerHere};
use crate::press::command_id;
use crate::workspaces::Workspaces;

/// The variables a server reads from where it runs, in its variables, its headers, its arguments or its address, each once.
pub fn variables_of(server: &NewServer) -> Vec<String> {
    let mut values: Vec<&str> = Vec::new();
    values.extend(
        server
            .env
            .iter()
            .flat_map(|map| map.values().map(String::as_str)),
    );
    values.extend(
        server
            .headers
            .iter()
            .flat_map(|map| map.values().map(String::as_str)),
    );
    values.extend(server.args.iter().flatten().map(String::as_str));
    values.extend(server.url.as_deref());
    let mut names: Vec<String> = Vec::new();
    for value in values {
        for name in variables_in(value) {
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// What `${NAME}` and OpenCode's `{env:NAME}` read in a value, in order.
fn variables_in(value: &str) -> Vec<String> {
    let bytes = value.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let read = [("${", 2), ("{env:", 5)].iter().find_map(|(open, length)| {
            let rest = &value[at..];
            let named = rest.strip_prefix(open)?;
            let end = named.find('}')?;
            let name = &named[..end];
            let mut chars = name.chars();
            let first = chars.next()?;
            (first.is_ascii_alphabetic() || first == '_')
                .then_some(())
                .filter(|_| chars.all(|c| c.is_ascii_alphanumeric() || c == '_'))?;
            Some((name.to_owned(), length + end + 1))
        });
        match read {
            Some((name, length)) => {
                found.push(name);
                at += length;
            }
            None => at += 1,
        }
    }
    found
}

/// What a window is told of each server: its name and the variables it reads.
pub fn shown_of(servers: &[NewServer]) -> Vec<ServerHere> {
    servers
        .iter()
        .map(|server| ServerHere {
            name: server.name.clone(),
            reads: variables_of(server),
        })
        .collect()
}

/// The dialog's words: what goes where, and that what their settings write out goes with them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskText {
    pub message: String,
    pub detail: String,
    pub add: String,
    pub cancel: String,
}

pub fn ask_text(names: &[&str], workspace: &str) -> AskText {
    let said = &words().main.app.servers;
    let one = names.len() == 1;
    AskText {
        message: if one {
            said.add_one(names[0], workspace)
        } else {
            said.add_several(names.len() as f64, workspace)
        },
        detail: if one {
            said.one_goes(workspace)
        } else {
            said.several_go(names, workspace)
        },
        add: said.add.to_owned(),
        cancel: said.cancel.to_owned(),
    }
}

/// The button that adds them, in the dialog's answer.
pub const ADD: usize = 0;

/// The dialog of the system the person is asked in, before their servers' settings go to the workspace: Cancel is its
/// default and what closing it says, so a window that raises it can't have Enter or Space say yes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskDialog {
    pub message: String,
    pub detail: String,
    pub buttons: [String; 2],
    pub default_id: usize,
    pub cancel_id: usize,
}

pub fn ask_dialog(names: &[&str], workspace: &str) -> AskDialog {
    let asked = ask_text(names, workspace);
    AskDialog {
        message: asked.message,
        detail: asked.detail,
        buttons: [asked.add, asked.cancel],
        default_id: 1,
        cancel_id: 1,
    }
}

fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_repo(value: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    };
    value
        .split_once('/')
        .is_some_and(|(a, b)| part(a) && part(b))
}

fn skill_in(said: &serde_json::Value) -> Option<OwnSkill> {
    let text = |key: &str| said.get(key)?.as_str();
    let name = text("name").filter(|name| !name.is_empty() && name.chars().count() <= 200)?;
    let repo = text("repo").filter(|repo| is_repo(repo))?;
    let subpath = text("subpath").filter(|path| path.chars().count() <= 1024)?;
    let sha = text("sha").filter(|sha| is_hex(sha, 40))?;
    let tree_hash = text("treeHash").filter(|hash| is_hex(hash, 64))?;
    Some(OwnSkill {
        name: name.to_owned(),
        repo: repo.to_owned(),
        subpath: subpath.to_owned(),
        sha: sha.to_owned(),
        tree_hash: tree_hash.to_owned(),
    })
}

/// The skills as the runtime said them; `None` where what it said isn't that list, which offers none.
pub fn own_skills_in(said: &serde_json::Value) -> Option<Vec<OwnSkill>> {
    said.as_array()?.iter().map(skill_in).collect()
}

/// What the window is told where the workspace didn't open a connection in time, or its window or connection went
/// meanwhile: nothing was sent.
pub fn workspace_silent() -> String {
    words().main.app.servers.silent.to_owned()
}

/// What the window is told where the workspace took a server but didn't answer in time: it may have been added there all
/// the same; nothing after it was sent.
pub fn workspace_silent_on(name: &str) -> String {
    words().main.app.servers.silent_on(name)
}

/// Why an add is given up: the window's or connection's going, or the person pressing Add again, whose new press says what
/// came of it, the first nothing more (`PRESSED_AGAIN`).
#[derive(Clone, Default)]
pub struct Signal {
    cancel: Cancel,
    pressed_again: Rc<Cell<bool>>,
}

impl Signal {
    pub fn new() -> Signal {
        Signal::default()
    }

    /// Given up: the window or its connection went.
    pub fn abort(&self) {
        self.cancel.cancel();
    }

    /// Given up: the person pressed Add again.
    pub fn abort_pressed_again(&self) {
        self.pressed_again.set(true);
        self.cancel.cancel();
    }

    pub fn pressed_again(&self) -> bool {
        self.pressed_again.get()
    }

    pub fn cancel(&self) -> &Cancel {
        &self.cancel
    }
}

/// Gives `signal` up as the workspace's connection drops: what waits on it won't be answered. It hears the connection
/// until it is let go.
#[must_use = "it hears the connection only while it is held"]
pub struct AbortedAsItDrops {
    workspaces: Rc<Workspaces>,
    heard: u64,
}

impl AbortedAsItDrops {
    pub fn new(workspaces: &Rc<Workspaces>, id: &str, signal: &Signal) -> AbortedAsItDrops {
        let (gone, on, of) = (signal.clone(), Rc::downgrade(workspaces), id.to_owned());
        let heard = workspaces.subscribe(move |id| {
            let open = |on: Rc<Workspaces>| on.connected(id).is_some_and(|link| link.is_open());
            if id == of && !on.upgrade().is_some_and(open) {
                gone.abort();
            }
        });
        AbortedAsItDrops {
            workspaces: workspaces.clone(),
            heard,
        }
    }
}

impl Drop for AbortedAsItDrops {
    fn drop(&mut self) {
        self.workspaces.unsubscribe(self.heard);
    }
}

/// How long a workspace has to open a connection for the servers, and to take each of them, in milliseconds: each of its
/// agents' own commands has a minute (the runtime's `runIn`), and a server goes to as many as three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddWithin {
    pub open: u64,
    pub each: u64,
}

pub const ADD_WITHIN: AddWithin = AddWithin {
    open: 30_000,
    each: 200_000,
};

/// A workspace that takes a server: what went wrong, in its own words.
pub trait Adder {
    fn add_server(
        &self,
        server: NewServer,
        agents: Vec<SyncedAgent>,
    ) -> BoxedLocal<Result<(), String>>;
}

impl Adder for Client {
    fn add_server(
        &self,
        server: NewServer,
        agents: Vec<SyncedAgent>,
    ) -> BoxedLocal<Result<(), String>> {
        let answer = self.add_server(AddServerPayload {
            agents,
            command_id: command_id(),
            server,
            ..Default::default()
        });
        Box::pin(async move {
            answer.await.map_err(|error| {
                if error.message.is_empty() {
                    words().main.app.servers.refused.to_owned()
                } else {
                    error.message
                }
            })
        })
    }
}

/// How an add to one server came out.
enum Came {
    Said(Result<(), String>),
    Silent,
}

/// Adds each server to the workspace in turn, through the adder given, to the agents given: what went wrong with any, in
/// words. One the workspace doesn't answer within `each` milliseconds, or answers after `signal` is aborted, ends it: the
/// rest aren't sent, and it says the workspace didn't answer about that one, which may have been added all the same;
/// unless the person pressed Add again, whose press says what came of it.
pub async fn add_through(
    adder: &dyn Adder,
    runtime: &Runtime,
    servers: &[NewServer],
    agents: &[SyncedAgent],
    signal: &Signal,
    each: u64,
) -> Vec<String> {
    let mut failed = Vec::new();
    for server in servers {
        let adding = async { Came::Said(adder.add_server(server.clone(), agents.to_vec()).await) };
        let silent = async {
            future::or(
                async {
                    runtime.clock.sleep(each).await;
                },
                signal.cancel.cancelled(),
            )
            .await;
            Came::Silent
        };
        match future::or(adding, silent).await {
            Came::Said(Err(said)) => failed.push(said),
            Came::Said(Ok(())) => {}
            Came::Silent => {
                if !signal.pressed_again() {
                    failed.push(workspace_silent_on(&server.name));
                }
                return failed;
            }
        }
    }
    failed
}

/// Opens a connection to the workspace, within `within.open` milliseconds, and adds the servers through it
/// ([`add_through`]): what went wrong, in words, and that the workspace didn't answer where it didn't, or `signal` was
/// aborted meanwhile. Only the opening is given up by its own cancel, given to `open`: the connection, once open, goes as
/// the adding ends.
pub async fn add_to(
    open: impl FnOnce(Cancel) -> BoxedLocal<Result<Rc<dyn Adder>, String>>,
    runtime: &Runtime,
    servers: &[NewServer],
    agents: &[SyncedAgent],
    signal: &Signal,
    within: AddWithin,
) -> Vec<String> {
    let opening = Cancel::new();
    let opened = open(opening.clone());
    let gave_up = async {
        future::or(runtime.clock.sleep(within.open), signal.cancel.cancelled()).await;
        None
    };
    match future::or(async { Some(opened.await) }, gave_up).await {
        Some(Ok(adder)) => {
            add_through(&*adder, runtime, servers, agents, signal, within.each).await
        }
        Some(Err(said)) => vec![if said.is_empty() {
            words().main.app.servers.refused.to_owned()
        } else {
            said
        }],
        None => {
            opening.cancel();
            if signal.pressed_again() {
                Vec::new()
            } else {
                vec![workspace_silent()]
            }
        }
    }
}
