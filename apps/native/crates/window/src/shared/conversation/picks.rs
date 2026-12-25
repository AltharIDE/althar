//! What a `/` at the start of a word picks in a conversation's composer (DEV-276; the renderer's
//! `shared/conversation/usePicks.ts`): the skills and commands its agent has, as its session said them, or, before it
//! has, the skills in the folders it reads; never one of Althar's own, which are the composer's commands. Read as the
//! composer opens, from what the runtime already holds, and again as a session starts or its agent says them again, so
//! the list is there the moment `/` is typed and never waits on the agent. A pick is written `/name` in the composer, as
//! the person reads it, and said to the agent as it names it: `$name` to Codex.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::LazyLock;

use althar_client::live::Hearing;
use althar_client::reads::{Again, Read, ReadKey, Watch};
use althar_client::{Calls, Workspace};
use althar_contract::{
    AgentCommand, AgentCommands, HeardLiveLaneEvent, Lane, ListAgentCommandsPayload,
    SessionSummary, Status, StatusPayload, calls,
};
use althar_words::words;
use regex::Regex;

use crate::model::Scope;

/// What the sign a pick begins with is.
pub const SIGN: &str = "/";

/// What a `/` lists: a skill or a command of the agent.
#[derive(Clone, Debug, PartialEq)]
pub struct ComposerPick {
    pub name: String,
    pub group: String,
    pub icon: &'static str,
    pub does: Option<String>,
}

/// A list the composer picks from, after a sign.
#[derive(Clone, Debug, PartialEq)]
pub struct PickSource {
    pub sign: &'static str,
    pub picks: Vec<ComposerPick>,
    pub note: Option<String>,
}

/// An agent's skills and commands, as the thread's agent said them (`['agentCommands', threadId, agentId, sessionId]`).
pub fn agent_commands(
    thread_id: &str,
    agent_id: &str,
    session_id: Option<&str>,
) -> Read<AgentCommands> {
    Read::call::<calls::ListAgentCommands>(
        ReadKey::new("agentCommands")
            .and(thread_id)
            .and(agent_id)
            .of(session_id.map(str::to_owned)),
        ListAgentCommandsPayload {
            thread_id: thread_id.to_owned(),
            agent_id: agent_id.to_owned(),
            ..Default::default()
        },
    )
}

/// The agents this workspace knows (`['status']`).
pub fn status() -> Read<Status> {
    Read::call::<calls::Status>(ReadKey::new("status"), StatusPayload::default())
}

/// Each word that is `/` and the name of a pick, whole, as its agent names it.
pub fn said_in(words: &str, said_as: &BTreeMap<String, String>) -> String {
    static NAMED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(^|\s)/(\S+)").expect("a pattern"));
    NAMED
        .replace_all(words, |found: &regex::Captures<'_>| {
            let (before, name) = (&found[1], &found[2]);
            match said_as.get(name) {
                Some(said) => format!("{before}{said}"),
                None => found[0].to_owned(),
            }
        })
        .into_owned()
}

/// An agent on a thread said what it has again: read again, whichever session of the thread's says it.
fn commands_said(workspace: &Workspace, thread_id: &str) {
    let reads = workspace.reads();
    for key in reads.keys("agentCommands", Some(Some(thread_id))) {
        reads.invalidate(&key, Again::Shown, Lane::Immediate);
    }
}

struct About {
    thread_id: Option<String>,
    agent_id: Option<String>,
    session_id: Option<String>,
    name: String,
    commands: Option<Watch<AgentCommands>>,
    agents: Option<Watch<Status>>,
}

/// A conversation's picks: its thread's, for the agent the composer sends to, with the session holding the thread, which
/// says its agent's name where it is that one.
pub struct Picks {
    workspace: Rc<Workspace>,
    /// The view that draws them.
    scope: RefCell<Scope>,
    about: RefCell<Option<About>>,
    _hearing: Hearing,
}

impl Picks {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Picks {
        let weak = Rc::downgrade(&workspace);
        let hearing = workspace.live().listen(move |event| {
            if let HeardLiveLaneEvent::Commands(said) = event
                && let Some(workspace) = weak.upgrade()
            {
                commands_said(&workspace, &said.thread_id);
            }
        });
        Picks {
            _hearing: hearing,
            workspace,
            scope: RefCell::new(scope.clone()),
            about: RefCell::new(None),
        }
    }

    /// Heard by `scope` from now on, the composer's own: they show in it alone, so the conversation isn't drawn again as an
    /// agent's commands are read.
    pub fn heard_by(&self, scope: &Scope) {
        *self.scope.borrow_mut() = scope.clone();
    }

    fn asks(calls: &Calls, thread_id: Option<&str>, agent_id: Option<&str>) -> bool {
        thread_id.is_some()
            && agent_id.is_some()
            && calls.can_call(<calls::ListAgentCommands as althar_contract::Call>::RULES.tag)
    }

    /// The thread, the agent the composer sends to and the session holding the thread, as they stand now: what is read
    /// follows them.
    pub fn set_about(
        &self,
        thread_id: Option<&str>,
        agent_id: Option<&str>,
        session: Option<&SessionSummary>,
    ) {
        let asks = Self::asks(self.workspace.calls(), thread_id, agent_id);
        let session_id = session
            .filter(|session| Some(session.agent_id.as_str()) == agent_id)
            .map(|session| session.id.clone());
        let held = session.filter(|session| Some(session.agent_id.as_str()) == agent_id);
        let mut about = self.about.borrow_mut();
        let same = about.as_ref().is_some_and(|about| {
            about.thread_id.as_deref() == thread_id
                && about.agent_id.as_deref() == agent_id
                && about.session_id == session_id
        });
        if same {
            if let Some(about) = about.as_mut() {
                // The session's own name, once it says it.
                if let Some(held) = held {
                    about.name = held.agent_name.clone();
                }
            }
            return;
        }
        let told = || {
            let told = self.scope.borrow().clone();
            move || told.changed()
        };
        let commands = match (asks, thread_id, agent_id) {
            (true, Some(thread), Some(agent)) => Some(self.workspace.reads().watch(
                &agent_commands(thread, agent, session_id.as_deref()),
                true,
                told(),
            )),
            _ => None,
        };
        let agents = (asks && session_id.is_none())
            .then(|| self.workspace.reads().watch(&status(), true, told()));
        let name = held
            .map(|held| held.agent_name.clone())
            .or_else(|| {
                agents.as_ref().and_then(|agents| {
                    agents.data().and_then(|status| {
                        status
                            .agents
                            .iter()
                            .find(|one| Some(one.id.as_str()) == agent_id)
                            .map(|one| one.name.clone())
                    })
                })
            })
            .or_else(|| agent_id.map(str::to_owned))
            .unwrap_or_default();
        *about = Some(About {
            thread_id: thread_id.map(str::to_owned),
            agent_id: agent_id.map(str::to_owned),
            session_id,
            name,
            commands,
            agents,
        });
    }

    fn known(&self) -> Option<(Rc<AgentCommands>, String)> {
        let about = self.about.borrow();
        let about = about.as_ref()?;
        let commands = about.commands.as_ref()?.data()?;
        // The agents list names the agent where no session does.
        let name = match (&about.agents, about.session_id.is_some()) {
            (Some(agents), false) => agents
                .data()
                .and_then(|status| {
                    status
                        .agents
                        .iter()
                        .find(|one| Some(one.id.as_str()) == about.agent_id.as_deref())
                        .map(|one| one.name.clone())
                })
                .unwrap_or_else(|| about.name.clone()),
            _ => about.name.clone(),
        };
        Some((commands, name))
    }

    /// What the composer's `/` lists: none where the agent has nothing, or the window can't ask its home.
    pub fn sources(&self) -> Vec<PickSource> {
        let Some((known, name)) = self.known() else {
            return Vec::new();
        };
        if known.commands.is_empty() {
            return Vec::new();
        }
        let text = &words().app.conversation.use_picks;
        let pick_of = |command: &AgentCommand| ComposerPick {
            name: command.name.clone(),
            group: if command.skill {
                text.skills.to_owned()
            } else {
                text.commands(&name)
            },
            icon: if command.skill {
                "knowledge"
            } else {
                "terminal"
            },
            does: command.description.clone(),
        };
        let picks = known
            .commands
            .iter()
            .filter(|one| one.skill)
            .chain(known.commands.iter().filter(|one| !one.skill))
            .map(pick_of)
            .collect();
        vec![PickSource {
            sign: SIGN,
            picks,
            note: (!known.started).then(|| text.not_started(&name)),
        }]
    }

    /// The words with each pick in them named as the agent names it.
    pub fn said(&self, body: &str) -> String {
        let Some((known, _)) = self.known() else {
            return body.to_owned();
        };
        if known.commands.is_empty() {
            return body.to_owned();
        }
        let said_as = known
            .commands
            .iter()
            .map(|command| (command.name.clone(), command.said.clone()))
            .collect();
        said_in(body, &said_as)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_each_word_that_is_a_pick_as_its_agent_names_it_and_no_other() {
        let said_as = BTreeMap::from([("review".to_owned(), "$review".to_owned())]);
        assert_eq!(
            said_in("/review it, /reviewer and a/review", &said_as),
            "$review it, /reviewer and a/review"
        );
        assert_eq!(said_in("/review", &said_as), "$review");
    }
}
