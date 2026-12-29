//! What each project's repositories bring of their own: the servers of their `.mcp.json`, in no role until the person turns
//! them on, and the skills of their `.claude/skills` (packages/runtime/src/agents/tools/agentTools.ts, `repositoryRoots`,
//! `repositoryServersOf`, `repositoryServerOn`).

use althar_agents::servers::{ServerSpec, repository_servers};
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use rusqlite::Connection;

use crate::tool_roles::{self, ToolRoles};

/// The person's choices, and the checkouts of the projects that are listed: read at once, before any file is.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    pub roles: ToolRoles,
    /// Each project, with its repositories' roots.
    pub projects: Vec<(String, Vec<String>)>,
}

impl Kept {
    /// The projects are the one asked for, or every one.
    pub fn read(connection: &Connection, project_id: Option<&str>) -> Result<Self, ReadError> {
        let projects = match project_id {
            Some(project_id) => vec![project_id.to_owned()],
            None => rows(
                connection,
                "SELECT id FROM projects WHERE archived_at IS NULL ORDER BY created_at, id",
                [],
                |row| row.get(0),
            )?,
        };
        let projects = projects.into_iter().map(|project_id| {
            let roots = roots(connection, &project_id)?;
            Ok((project_id, roots))
        });
        Ok(Self {
            roles: ToolRoles::read(connection)?,
            projects: projects.collect::<Result<_, ReadError>>()?,
        })
    }
}

/// The project's repositories' roots on this computer: the project's own checkouts, never a pull request's. One that isn't
/// there any more has nothing to be read.
pub fn roots(connection: &Connection, project_id: &str) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT l.path FROM repository_bindings b
         JOIN projects p ON p.id = b.project_id AND p.archived_at IS NULL
         JOIN repository_locations l ON l.binding_id = b.id
           AND l.device_id = (SELECT id FROM devices ORDER BY created_at, id LIMIT 1)
         WHERE b.project_id = ?1 AND b.detached_at IS NULL
         ORDER BY b.created_at, b.rowid",
        [project_id],
        |row| row.get(0),
    )
}

/// A project's repositories' own servers, the first of a name kept. Each runs a command the person hasn't chosen, so it is
/// in no role until they turn it on: ADR-097 leaves whether to trust it to the agent's own call, and Althar gives it to no
/// agent on its own.
pub fn servers(roots: &[String]) -> Vec<ServerSpec> {
    let mut found: Vec<ServerSpec> = Vec::new();
    for root in roots {
        for spec in repository_servers(root.as_ref()) {
            if spec.name != "althar" && !found.iter().any(|one| one.name == spec.name) {
                found.push(spec);
            }
        }
    }
    found
}

/// Whether the person has turned a repository's own server on in a project: it is in no role until they do, so its command
/// is one nobody has chosen to run. What reads it stays passive until then.
pub fn server_on(connection: &Connection, name: &str, project_id: &str) -> Result<bool, ReadError> {
    let key = tool_roles::key(name, Some(project_id));
    let roles = ToolRoles::read(connection)?;
    Ok(!roles.of("server", &key, Some(project_id), &[]).is_empty())
}
