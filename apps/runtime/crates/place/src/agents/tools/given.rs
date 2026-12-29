//! What a session is given of the person's own servers and skills (ADR-097; packages/runtime/src/agents/tools/agentTools.ts,
//! `serversFor`, `heldSkillsFor`): what the port the sessions ask, `Outfit`, needs answered.

use std::collections::BTreeSet;
use std::path::PathBuf;

use althar_agents::connection::McpServer;
use althar_agents::json::Texts;
use althar_agents::registry::{Agent, HeldSkill};
use althar_agents::servers::{
    ServerSpec, ServerStatus, ServerTransport, SyncedAgent, agent_servers, reference_of,
};
use althar_agents::system::Variables;
use althar_kit::js::patterns;
use althar_skills::{SkillError, StoreFailed};
use althar_wire::generated::ToolRole;

use super::repositories::{self, Kept};
use super::skills::{RunSkills, run_skills};
use super::worker::program_of;
use super::{AgentTools, health};
use crate::agents::off_thread;
use crate::tool_roles::{self, EVERY};

patterns! {
    BEARER = any_case(r"^Bearer\s+(.*)$");
}

/// A value with the variable it names filled in from the environment Althar runs in; none where that isn't set.
fn expand(value: &str, env: &Variables) -> Option<String> {
    let bearer = BEARER.exec::<2>(value).and_then(|[_, token]| token);
    let Some(name) = reference_of(bearer.unwrap_or(value)) else {
        return Some(value.to_owned());
    };
    let found = env.get(name)?;
    Some(match bearer {
        Some(_) => format!("Bearer {found}"),
        None => found.to_owned(),
    })
}

/// Values with their references filled in: one that names a variable that isn't set is left out.
fn expanded(values: Option<&Texts>, env: &Variables) -> Texts {
    let filled = values.into_iter().flat_map(Texts::iter);
    let filled = filled.filter_map(|(name, value)| Some((name.to_owned(), expand(value, env)?)));
    filled.collect()
}

/// A server's headers, filled in, the token its variable names among them.
fn headers_of(spec: &ServerSpec, env: &Variables) -> Texts {
    let mut headers = expanded(spec.headers.as_ref(), env);
    let token = spec
        .token_variable
        .as_deref()
        .and_then(|name| env.get(name));
    if let Some(token) = token {
        headers.set("Authorization", format!("Bearer {token}"));
    }
    headers
}

/// A server with the variables its references name filled in, as Althar's own check starts it.
pub fn expanded_spec(spec: &ServerSpec, env: &Variables) -> ServerSpec {
    let headers = Some(headers_of(spec, env));
    ServerSpec {
        env: spec.env.as_ref().map(|own| expanded(Some(own), env)),
        headers: headers.filter(|headers| !headers.is_empty()),
        token_variable: None,
        ..spec.clone()
    }
}

/// A server as a session takes it; none for one it can't call (an SSE server, which ACP gives no way to).
fn session_server(spec: &ServerSpec, env: &Variables) -> Option<McpServer> {
    let name = spec.name.clone();
    match spec.transport {
        ServerTransport::Stdio => Some(McpServer::Stdio {
            name,
            command: spec.command.clone().unwrap_or_default(),
            args: spec.args.clone().unwrap_or_default(),
            env: expanded(spec.env.as_ref(), env),
        }),
        ServerTransport::Http => Some(McpServer::Http {
            name,
            url: spec.url.clone().unwrap_or_default(),
            headers: headers_of(spec, env),
        }),
        ServerTransport::Sse => None,
    }
}

/// The person's servers a session is given.
#[derive(Clone, Debug, Default)]
pub struct GivenServers {
    pub servers: Vec<McpServer>,
    /// The programs of every server this project's sessions get, whatever the role, as they start them: what its workers
    /// look for ahead of a start.
    pub programs: Vec<String>,
}

/// The person's skills a session of a role in a project isn't given: by name, and as its agent holds each back.
#[derive(Clone, Debug, Default)]
pub struct HeldSkills {
    /// Every one held: Althar's own selection leaves these out.
    pub names: BTreeSet<String>,
    /// Those its agent loads from its own folders, its plugins or the repository, to hold back there.
    pub agent: Vec<HeldSkill>,
}

impl AgentTools {
    /// The person's servers a session of this role, in this project, is given (ADR-097): each found in one of their agents'
    /// settings, whichever, on there, and ticked for the role. Codex and OpenCode have their own switched off by name as
    /// they start, and Claude Code loads only what it is given, so a session gets exactly these, beside Althar's own,
    /// whichever agent it runs. Then the project's repositories' own, those the person turned on for the role, read from
    /// the project's own checkouts; `own_repository` false gives none of them, for a review of a pull request from outside
    /// the project. None where what the person chose can't be read: a session is never kept from starting for it.
    pub async fn servers_for(
        &self,
        role: ToolRole,
        project_id: &str,
        http: bool,
        own_repository: bool,
    ) -> GivenServers {
        // A session starting is when its agent reads its settings: the person's agents are brought in step meanwhile, not
        // waited on.
        self.refresh_soon();
        let of = project_id.to_owned();
        let kept = self.reads(move |connection| Kept::read(connection, Some(&of)));
        let kept = match kept.await {
            Ok(kept) => kept,
            Err(error) => {
                tracing::warn!(%error, "The person's servers couldn't be read for a session");
                return GivenServers::default();
            }
        };
        let (theirs, project_id) = (self.theirs().clone(), project_id.to_owned());
        let env = self.env().clone();
        off_thread(move || {
            let mut seen: BTreeSet<String> = BTreeSet::new();
            let mut given = GivenServers::default();
            let mut give = |spec: &ServerSpec, its: Vec<ToolRole>| {
                let server = Some(its.as_slice()).filter(|its| !its.is_empty());
                let Some(server) = server.and_then(|_| session_server(spec, &env)) else {
                    return;
                };
                let runs = match &server {
                    McpServer::Stdio { command, .. } => {
                        given.programs.extend(program_of(command));
                        true
                    }
                    McpServer::Http { .. } => http,
                };
                if runs && its.contains(&role) {
                    given.servers.push(server);
                }
            };
            for agent in SyncedAgent::ALL {
                for spec in agent_servers(agent, &theirs).servers {
                    if spec.name == "althar" || !seen.insert(spec.name.clone()) {
                        continue;
                    }
                    if spec.off != Some(true) {
                        let roles = &kept.roles;
                        give(
                            &spec,
                            roles.of("server", &spec.name, Some(&project_id), EVERY),
                        );
                    }
                }
            }
            let roots = kept.projects.iter().flat_map(|(_, roots)| roots.clone());
            let roots: Vec<String> = roots.filter(|_| own_repository).collect();
            for spec in repositories::servers(&roots) {
                // One of the person's own of the same name is theirs: a session gets one server by a name.
                if seen.insert(spec.name.clone()) {
                    let key = tool_roles::key(&spec.name, Some(&project_id));
                    give(&spec, kept.roles.of("server", &key, Some(&project_id), &[]));
                }
            }
            given
        })
        .await
    }

    /// The skills a session of this role, in this project, isn't given (ADR-097): each whose roles here leave the role out,
    /// a project pressed out included. One that can't be read holds nothing back, as a session is never kept from starting
    /// for it.
    pub async fn held_skills_for(&self, role: ToolRole, project_id: &str) -> HeldSkills {
        let found = match self.found(Some(project_id)).await {
            Ok((_, found)) => found,
            Err(error) => {
                tracing::warn!(%error, "The skills a session isn't given couldn't be read");
                return HeldSkills::default();
            }
        };
        let mut held = HeldSkills::default();
        for one in found {
            if one.row.roles.contains(&role) {
                continue;
            }
            held.names.insert(one.row.name.clone());
            if !one.store_only {
                let called = one.called.filter(|called| *called != one.row.name);
                let name = one.row.name;
                held.agent.push(HeldSkill { name, called });
            }
        }
        held
    }

    /// The skills of Althar's store laid out for one run of an agent, but those held: none for an agent with no way to be
    /// given them. `run_skills_over` throws them away.
    pub async fn run_skills(
        &self,
        agent: &Agent,
        run_id: &str,
        keep_out_of: Vec<PathBuf>,
        held: BTreeSet<String>,
    ) -> Result<Option<RunSkills>, SkillError> {
        let (store, agent, run_id) = (self.store().clone(), agent.clone(), run_id.to_owned());
        off_thread(move || run_skills(&store, &agent, &run_id, &keep_out_of, &held)).await
    }

    /// Throws a run's skills away.
    pub async fn run_skills_over(&self, run_id: &str) -> Result<(), StoreFailed> {
        let (store, run_id) = (self.store().clone(), run_id.to_owned());
        off_thread(move || store.release(&run_id)).await
    }

    /// Keeps what a session said of one of the person's servers as it worked, for Settings' list of them.
    pub fn server_said(
        &self,
        agent: SyncedAgent,
        server: &str,
        status: ServerStatus,
        why: Option<&str>,
    ) {
        let (io, server, why) = (self.io(), server.to_owned(), why.map(str::to_owned));
        self.begins("AgentTools.serverSaid", async move {
            health::note(&io, agent, &server, status, why.as_deref()).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Variables {
        let mut env = Variables::none();
        env.set("NOTES", "made-up-for-a-test");
        env
    }

    #[test]
    fn fills_in_what_a_reference_names() {
        let said = |value| expand(value, &env());
        assert_eq!(said("${NOTES}").as_deref(), Some("made-up-for-a-test"));
        assert_eq!(
            said("Bearer ${NOTES}").as_deref(),
            Some("Bearer made-up-for-a-test")
        );
        assert_eq!(said("as it is").as_deref(), Some("as it is"));
        assert_eq!(said("${NOT_SET}"), None);
    }

    #[test]
    fn a_token_by_its_variable_goes_in_the_header() {
        let mut spec = ServerSpec::new("notes", ServerTransport::Http);
        spec.token_variable = Some("NOTES".to_owned());
        let filled = expanded_spec(&spec, &env());
        let headers = filled.headers.expect("headers");
        assert_eq!(
            headers.get("Authorization"),
            Some("Bearer made-up-for-a-test")
        );
        assert_eq!(filled.token_variable, None);
        spec.token_variable = Some("NOT_SET".to_owned());
        assert_eq!(expanded_spec(&spec, &env()).headers, None);
    }
}
