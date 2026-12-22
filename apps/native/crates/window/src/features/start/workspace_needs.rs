//! What a workspace's welcome reads of it (the renderer's `features/start/useWorkspaceWelcome.ts`): what work there needs,
//! as it stands there, and a repository's address pasted on it.
//!
//! Not ported yet: the welcome in the window. Every way in opens a new project on that workspace, which the new project's
//! page doesn't make yet (`features/new_project/view.rs`).

use std::collections::BTreeSet;

use althar_contract::{AgentStatus, ConnectionList, Machine, SignIn, Status};
use althar_words::words;

use crate::features::connections::ways::{hosts_code, service_id, service_name};
use crate::shared::repositories::host_repositories::{ready_hosts, service_of_product};
use crate::shared::repositories::remotes::{RemoteRef, remote_of};

/// Where git is had, where a workspace has none.
const GIT_GUIDE: &str = "https://git-scm.com/downloads";

/// How it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    Unchecked { why: String },
    SignedOut { command: String },
    Missing { guide: Option<String> },
    Connect,
    Ready { note: Option<String> },
}

impl Stands {
    /// Its place among the others: what isn't ready first, then a code host to connect, then what is.
    fn urgency(&self) -> u8 {
        match self {
            Stands::Unchecked { .. } => 0,
            Stands::SignedOut { .. } => 1,
            Stands::Missing { .. } => 2,
            Stands::Connect => 3,
            Stands::Ready { .. } => 4,
        }
    }
}

/// What a need is, for its mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Agent,
    Git,
    /// A code host, by its connection where it is connected, else by its service.
    Host(althar_contract::Service),
}

/// Something work on the workspace needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub stands: Stands,
}

fn stands_of(agent: &AgentStatus) -> Stands {
    if let Some(why) = &agent.problem {
        return Stands::Unchecked { why: why.clone() };
    }
    if !agent.installed {
        return Stands::Missing {
            guide: agent.guide.clone(),
        };
    }
    match agent.sign_in {
        SignIn::SignedOut => Stands::SignedOut {
            command: agent.login.clone(),
        },
        SignIn::Unknown => Stands::Unchecked {
            why: (words().app.projects.workspace_welcome.sign_in_unchecked).to_owned(),
        },
        _ => Stands::Ready {
            note: agent.version.clone(),
        },
    }
}

/// What work on the workspace needs, as it stands there: its agents (those installed, or, where none is, those Althar can
/// say how to install), git, and the code hosts it's connected to, or, where it's connected to none and the window can
/// connect one (`connects`), GitHub and GitLab to connect. None until its agents are read. `off`, the agents turned off.
pub fn needs_of(
    status: Option<&Status>,
    machine: Option<&Machine>,
    list: Option<&ConnectionList>,
    connects: bool,
    off: &BTreeSet<String>,
) -> Option<Vec<Need>> {
    let agents: Vec<&AgentStatus> = (status?.agents.iter())
        .filter(|agent| agent.id != "copilot-direct" && !off.contains(&agent.id))
        .collect();
    let installed: Vec<_> = agents.iter().filter(|agent| agent.installed).collect();
    let shown = if installed.is_empty() {
        (agents.iter())
            .filter(|agent| agent.guide.is_some())
            .take(2)
            .collect()
    } else {
        installed
    };
    let mut needs: Vec<Need> = shown
        .into_iter()
        .map(|agent| Need {
            id: agent.id.clone(),
            name: agent.name.clone(),
            kind: Kind::Agent,
            stands: stands_of(agent),
        })
        .collect();
    needs.extend(machine.map(|machine| Need {
        id: "git".to_owned(),
        name: "git".to_owned(),
        kind: Kind::Git,
        stands: match &machine.git {
            None => Stands::Missing {
                guide: Some(GIT_GUIDE.to_owned()),
            },
            Some(git) => Stands::Ready {
                note: Some(git.clone()),
            },
        },
    }));
    let hosts: Vec<_> = ready_hosts(list)
        .into_iter()
        .filter(|connection| hosts_code(service_of_product(connection.product)))
        .collect();
    let connect = connects && list.is_some() && hosts.is_empty();
    needs.extend(hosts.into_iter().map(|connection| Need {
        id: connection.id.clone(),
        name: connection.name.clone(),
        kind: Kind::Host(service_of_product(connection.product)),
        stands: Stands::Ready {
            note: Some(
                (words().app.projects.workspace_welcome).signed_in_as(&connection.account.login),
            ),
        },
    }));
    // Those most code is on.
    let offered = [
        althar_contract::Service::Github,
        althar_contract::Service::Gitlab,
    ];
    needs.extend(offered.into_iter().filter(|_| connect).map(|service| Need {
        id: service_id(service).to_owned(),
        name: service_name(service).to_owned(),
        kind: Kind::Host(service),
        stands: Stands::Connect,
    }));
    needs.sort_by_key(|need| need.stands.urgency());
    Some(needs)
}

/// A repository's address, as it's pasted: a web or SSH address with an owner and a name. Anything else isn't taken.
pub fn pasted_repository(text: &str) -> Option<RemoteRef> {
    let text = text.trim();
    let address = ["https://", "http://", "ssh://", "git@"]
        .iter()
        .any(|start| {
            text.strip_prefix(start)
                .is_some_and(|rest| !rest.is_empty())
        });
    (address && !text.contains(char::is_whitespace))
        .then(|| remote_of(text))
        .flatten()
}
