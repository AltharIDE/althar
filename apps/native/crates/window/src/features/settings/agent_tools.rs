//! The person's MCP servers and skills, as Settings shows them (`features/settings/agents/useAgentTools.ts`, ADR-097): the
//! roles each gets and the projects it is on in, adding and removing a server, and the two sync switches. Each change goes
//! to the runtime and the view is read again from what it kept, as sync writes into the person's own files and only it
//! knows what went through; what didn't is said in its words. As the servers open, each agent is asked through its own
//! command how its servers stand; as the skills or the agents open, what of the person's own setup is loaded is read again.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{AgentTools, Call, Lane, ToolRow, calls};
use futures_lite::future::{BoxedLocal, FutureExt};
use jiff::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::model::{Scope, State};

/// The agents are asked how their servers stand at most this often as the person opens the servers, in milliseconds.
const CHECK_EVERY: i64 = 5 * 60_000;

/// A server, or a skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Server,
    Skill,
}

impl Tool {
    pub fn as_str(self) -> &'static str {
        match self {
            Tool::Server => "server",
            Tool::Skill => "skill",
        }
    }

    fn rows(self, tools: &mut AgentTools) -> &mut Vec<ToolRow> {
        match self {
            Tool::Server => &mut tools.servers,
            Tool::Skill => &mut tools.skills,
        }
    }
}

/// Asks the workspace a command by its payload as the wire has it, its id made here.
pub(super) fn command<C: Call>(
    workspace: &Workspace,
    mut payload: Value,
) -> BoxedLocal<Result<C::Success, Failed>>
where
    C::Payload: DeserializeOwned,
{
    payload["commandId"] = json!(command_id());
    let payload =
        serde_json::from_value::<C::Payload>(payload).expect("a payload as the contract has it");
    workspace.calls().call::<C>(payload)
}

pub struct AgentToolsModel {
    workspace: Rc<Workspace>,
    watch: Watch<AgentTools>,
    error: State<Option<String>>,
    /// A command the person waits on is under way: adding or removing a server.
    busy: State<bool>,
    /// Asked once as the section opens.
    checked: Cell<bool>,
    /// How the servers stand is what it opens for; else what of the person's own setup is loaded.
    servers: bool,
}

impl AgentToolsModel {
    pub fn new(workspace: Rc<Workspace>, servers: bool, scope: &Scope) -> Rc<AgentToolsModel> {
        let told = scope.clone();
        Rc::new(AgentToolsModel {
            watch: workspace
                .reads()
                .watch(&keys::agent_tools(), true, move || told.changed()),
            workspace,
            error: State::new(None, scope),
            busy: State::new(false, scope),
            checked: Cell::new(false),
            servers,
        })
    }

    /// None until they are read.
    pub fn tools(&self) -> Option<Rc<AgentTools>> {
        self.watch.data()
    }

    /// Why they couldn't be read, in the runtime's words.
    pub fn unread(&self) -> Option<String> {
        self.watch.failed().map(|failed| failed.words())
    }

    pub fn error(&self) -> Option<String> {
        self.error.cloned()
    }

    pub fn busy(&self) -> bool {
        *self.busy.get()
    }

    pub fn can<C: Call>(&self) -> bool {
        self.workspace.calls().can_call(C::RULES.tag)
    }

    pub fn reload(&self) {
        read_again(&self.workspace);
    }

    /// Asks the agents what only they know, once they are read as on: the section draws.
    pub fn look(&self) {
        let Some(tools) = self.tools().filter(|tools| tools.enabled) else {
            return;
        };
        if self.checked.replace(true) {
            return;
        }
        let asking = if self.servers {
            let fresh = tools
                .checked_at
                .as_ref()
                .and_then(|at| at.parse::<Timestamp>().ok())
                .is_some_and(|at| {
                    althar_words::clock::now().as_millisecond() - at.as_millisecond() < CHECK_EVERY
                });
            if fresh {
                return;
            }
            command::<calls::CheckServers>(&self.workspace, json!({}))
        } else if self.can::<calls::CheckSetup>() {
            command::<calls::CheckSetup>(&self.workspace, json!({}))
        } else {
            return;
        };
        let workspace = self.workspace.clone();
        self.error.scope().detach(async move {
            if asking.await.is_ok() {
                read_again(&workspace);
            }
        });
    }

    /// Sends a change, and reads them again from what was kept; what didn't go through is said.
    fn after(&self, sent: BoxedLocal<Result<(), Failed>>) {
        self.error.update_if(|error| error.take().is_some());
        let (workspace, error) = (self.workspace.clone(), self.error.clone());
        // A change of the same row counts from what this one shows, which no read begun before it takes back.
        let hold = workspace.reads().hold(&keys::agent_tools().key);
        self.error.scope().detach(async move {
            if let Err(failed) = sent.await {
                error.set(Some(failed.words()));
            }
            drop(hold);
            read_again(&workspace);
        });
    }

    fn shown(&self, change: impl FnOnce(&mut AgentTools)) {
        self.workspace
            .reads()
            .set::<AgentTools>(&keys::agent_tools().key, |was| {
                was.map(|was| {
                    let mut now = was.clone();
                    change(&mut now);
                    now
                })
            });
    }

    fn row(
        &self,
        kind: Tool,
        name: &str,
        repository: Option<&str>,
        change: impl FnOnce(&mut ToolRow),
    ) {
        self.shown(|tools| {
            let row = kind
                .rows(tools)
                .iter_mut()
                .find(|row| row.name == name && row.repository.as_deref() == repository);
            if let Some(row) = row {
                change(row);
            }
        });
    }

    /// Gives a server or skill to these roles, by their names.
    pub fn set_roles(&self, kind: Tool, name: &str, repository: Option<&str>, roles: &[&str]) {
        let given = json!(roles);
        let sent = command::<calls::SetToolRoles>(
            &self.workspace,
            json!({
                "kind": kind.as_str(), "name": name, "roles": given, "projectId": null, "repository": repository,
            }),
        );
        self.row(kind, name, repository, |row| {
            row.roles = serde_json::from_value(given).unwrap_or_default();
        });
        self.after(sent);
    }

    pub fn set_in_project(&self, kind: Tool, name: &str, project_id: &str, on: bool) {
        let sent = command::<calls::SetToolInProject>(
            &self.workspace,
            json!({ "kind": kind.as_str(), "name": name, "projectId": project_id, "on": on }),
        );
        self.row(kind, name, None, |row| {
            row.off_in.retain(|id| id != project_id);
            if !on {
                row.off_in.push(project_id.to_owned());
            }
        });
        self.after(sent);
    }

    /// Turns sync at once; what it copied or took back shows once the runtime has it.
    pub fn set_sync(&self, kind: Tool, on: bool, take_back: bool) {
        let sent = command::<calls::SetToolSync>(
            &self.workspace,
            json!({ "kind": kind.as_str(), "on": on, "takeBack": take_back }),
        );
        self.shown(|tools| match kind {
            Tool::Server => tools.server_sync.on = on,
            Tool::Skill => tools.skill_sync.on = on,
        });
        self.after(sent);
    }

    /// Keeps a server out of an agent, or lets it back: shown once the runtime has it, as the web's.
    pub fn keep_out(&self, name: &str, agent: &str, out: bool) {
        self.after(command::<calls::SetToolKeptOut>(
            &self.workspace,
            json!({ "kind": "server", "agent": agent, "name": name, "out": out }),
        ));
    }

    /// Has every agent run a server as this one does.
    pub fn pick_way(&self, name: &str, agent: &str) {
        self.after(command::<calls::PickToolWay>(
            &self.workspace,
            json!({ "kind": "server", "name": name, "way": agent }),
        ));
    }

    pub fn undo(&self, id: &str) {
        self.after(command::<calls::UndoToolSync>(
            &self.workspace,
            json!({ "id": id }),
        ));
    }

    pub fn sign_in(&self, name: &str, agent: &str) {
        self.after(command::<calls::SignInToolServer>(
            &self.workspace,
            json!({ "agent": agent, "name": name }),
        ));
    }

    /// Does what the person waits on, busy until it has: why it couldn't be, in words, else none.
    fn changing(&self, sent: BoxedLocal<Result<(), Failed>>) -> BoxedLocal<Option<String>> {
        self.busy.set(true);
        self.error.set(None);
        let (workspace, busy) = (self.workspace.clone(), self.busy.clone());
        async move {
            let done = sent.await;
            busy.set(false);
            read_again(&workspace);
            done.err().map(|failed| failed.words())
        }
        .boxed_local()
    }

    /// Adds a server to each agent given, in its own file.
    pub fn add(&self, server: &impl Serialize, agents: &[String]) -> BoxedLocal<Option<String>> {
        self.changing(command::<calls::AddServer>(
            &self.workspace,
            json!({ "server": server, "agents": agents }),
        ))
    }

    /// Takes a server out of every agent's file that has it.
    pub fn remove(&self, name: &str) -> BoxedLocal<Option<String>> {
        self.changing(command::<calls::RemoveServer>(
            &self.workspace,
            json!({ "name": name }),
        ))
    }
}

fn read_again(workspace: &Workspace) {
    workspace
        .reads()
        .invalidate(&keys::agent_tools().key, Again::Shown, Lane::Immediate);
}
