//! Where an agent may run in this runtime so far (`MayRun`): on a project's coordinator's thread, whose turns nothing waits on
//! that isn't here. What follows from the turns of a task's lead, of its reviewers and of its helpers is its runs' and its
//! reviews', a later wave's, so nothing starts on their threads and nothing is said to them: the TypeScript's runtime has
//! them until then.
//!
//! Nor does one start for a person whose agents have servers or skills of their own: a session is given some of those and
//! has others held back (ADR-097), and one started without would lack what they chose, or have what they turned off.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_agents::servers::{SyncedAgent, agent_servers};
use althar_agents::system::Computer;
use althar_rt_place::tool_roles;
use althar_rt_read::Connection;
use althar_rt_sessions::sessions::ports::MayRun;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, Reads};
use futures_util::future::BoxFuture;
use serde_json::Value;

/// The coordinators, for a person with nothing of their own to give a session.
pub struct Coordinators {
    pub reads: Reads,
    /// Where the person's agents keep their servers.
    pub computer: Arc<Computer>,
    /// The store of the skills they installed.
    pub skills: PathBuf,
}

/// Whether the store holds a skill: also where what it keeps can't be read, as nobody can say what is in it.
fn has_skills(store: &Path) -> bool {
    let kept = match std::fs::read(store.join("installs.json")) {
        Ok(kept) => kept,
        Err(error) => return error.kind() != std::io::ErrorKind::NotFound,
    };
    let kept: Option<Value> = serde_json::from_slice(&kept).ok();
    let installs = kept.as_ref().and_then(|kept| kept["installs"].as_array());
    installs.is_none_or(|installs| !installs.is_empty())
}

/// Whether one of the person's agents has a server of theirs. A file that doesn't read gives a session none.
fn has_servers(computer: &Computer) -> bool {
    let servers = SyncedAgent::ALL.map(|agent| agent_servers(agent, computer).servers);
    servers
        .iter()
        .flatten()
        .any(|server| server.name != "althar")
}

impl MayRun for Coordinators {
    fn may_run<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async move {
            let id = thread_id.to_owned();
            let read = self
                .reads
                .run(Lane::Interactive, move |connection: &Connection| {
                    let sql = "SELECT kind FROM threads WHERE id = ?1";
                    let kind = first(connection, sql, [&id], |row| row.get::<_, String>(0))?;
                    let kind = kind.ok_or_else(|| ReadError::not_found("thread", &id))?;
                    Ok((kind, tool_roles::are_chosen(connection)?))
                });
            let (kind, chosen) = read.await?;
            if kind != "coordinator" {
                return Err(ActError::owed("the sessions of a task's agents"));
            }
            let (computer, skills) = (self.computer.clone(), self.skills.clone());
            let own =
                tokio::task::spawn_blocking(move || has_skills(&skills) || has_servers(&computer));
            // One that broke down has said nothing, so it isn't taken for none.
            if chosen || own.await.unwrap_or(true) {
                return Err(ActError::owed(
                    "the person's own servers and skills in a session",
                ));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_skill_the_person_installed() {
        let store = tempfile::tempdir().unwrap();
        let has = |kept: Option<&str>| {
            let path = store.path().join("installs.json");
            match kept {
                Some(kept) => std::fs::write(path, kept).unwrap(),
                None => drop(std::fs::remove_file(path)),
            }
            has_skills(store.path())
        };
        assert!(!has(None));
        assert!(!has(Some(r#"{"installs":[]}"#)));
        assert!(has(Some(r#"{"installs":[{"id":"notes"}]}"#)));
        assert!(has(Some("{")));
    }

    #[test]
    fn finds_a_server_of_the_persons() {
        let home = tempfile::tempdir().unwrap();
        let mut computer = Computer::here();
        computer.home = home.path().to_string_lossy().into_owned();
        computer.env = Default::default();
        assert!(!has_servers(&computer));
        let file = home.path().join(".claude.json");
        let kept = |servers: &str| format!(r#"{{"mcpServers":{servers}}}"#);
        std::fs::write(&file, kept(r#"{"althar":{"command":"althar"}}"#)).unwrap();
        assert!(!has_servers(&computer));
        std::fs::write(&file, kept(r#"{"notes":{"command":"notes"}}"#)).unwrap();
        assert!(has_servers(&computer));
    }
}
