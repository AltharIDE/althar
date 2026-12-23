//! What a report can say with no runtime to ask: when it hasn't started, has stopped, or can't open the store, as after
//! an update that couldn't move it (apps/desktop/src/main/report/mainFacts.ts). The store's migrations and the names to
//! hide, read from it read-only by the Node Althar ships, which has SQLite; and each agent Althar knows, by its CLI's
//! version and its adapter's, as the desktop's own code finds them (its `report/agents.ts`, built beside the runtime).
//! Whether one is signed in is the runtime's to say, so it is unknown here.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::facts::{AgentFacts, RuntimeFacts, facts_in};
use crate::runtime::find_node;
use crate::workspaces::run::{Cancel, RunOptions, run_program};

/// Reads the store of the profile it is given, and prints what it says as JSON.
const READS: &str = include_str!("store.js");
/// How long it has.
const WITHIN: Duration = Duration::from_secs(10);

/// What the profile's store says; none where it can't be read, or there is no Node to read it by.
pub fn store_facts(profile: &Path) -> Option<RuntimeFacts> {
    read(profile).ok()
}

/// How long the agents have to say their versions: each CLI has eight seconds, all at once, and Node its start.
const AGENTS_WITHIN: Duration = Duration::from_secs(12);

/// What a report says with no runtime: what the store says, and the agents as `agents` prints them; none where neither can be read.
pub fn facts_without(profile: &Path, agents: Option<&Path>) -> Option<RuntimeFacts> {
    let program = agents.map(Path::to_path_buf);
    let asking = std::thread::Builder::new()
        .name("althar-report-agents".into())
        .spawn(move || agents_by(&program?));
    let store = store_facts(profile);
    let agents = asking.ok().and_then(|asking| asking.join().ok()).flatten();
    if store.is_none() && agents.is_none() {
        return None;
    }
    Some(RuntimeFacts {
        agents: agents.unwrap_or_default(),
        ..store.unwrap_or_default()
    })
}

/// The agents as the desktop's `program` prints them; none where it can't be run.
fn agents_by(program: &Path) -> Option<Vec<AgentFacts>> {
    let ran = run_program(
        &find_node(None).ok()?,
        &[program.to_str()?.to_owned()],
        RunOptions::new(Cancel::new(), AGENTS_WITHIN),
    );
    let said: Value = serde_json::from_str(&ran.stdout).ok()?;
    Some(facts_in(&json!({ "agents": said }))?.agents)
}

/// As [`store_facts`], or why not, which names folders: for the tests alone.
fn read(profile: &Path) -> Result<RuntimeFacts, String> {
    let given = profile.to_str().ok_or("the profile's path isn't Unicode")?;
    let arguments = [
        "--no-warnings".to_owned(),
        "-e".to_owned(),
        READS.to_owned(),
        "--".to_owned(),
        given.to_owned(),
    ];
    let ran = run_program(
        &find_node(None).map_err(|why| why.to_string())?,
        &arguments,
        RunOptions::new(Cancel::new(), WITHIN),
    );
    if ran.code != Some(0) {
        return Err(format!("{ran:?}"));
    }
    serde_json::from_str(&ran.stdout)
        .ok()
        .and_then(|said| facts_in(&said))
        .ok_or_else(|| format!("{ran:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a script on the Node the reading runs on, with the store's path.
    fn node(script: &str, file: &Path) {
        let ran = std::process::Command::new(find_node(None).unwrap())
            .args(["--no-warnings", "-e", script, "--"])
            .arg(file)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{ran:?}");
    }

    #[test]
    fn reads_the_stores_migrations_and_every_name_to_hide_and_nothing_where_there_is_none() {
        let profile = tempfile::tempdir().unwrap();
        assert_eq!(read(profile.path()), Ok(RuntimeFacts::default()));
        node(
            "const db = new (require('node:sqlite').DatabaseSync)(process.argv[1])
             db.exec(`CREATE TABLE schema_migrations (migration_id INTEGER, name TEXT);
               INSERT INTO schema_migrations VALUES (2, 'second'), (1, 'first');
               CREATE TABLE projects (id TEXT, name TEXT, slug TEXT, kind TEXT);
               INSERT INTO projects VALUES ('p1', 'This computer', 'computer', 'computer'), ('p2', 'Kestrel', 'kestrel', NULL);
               CREATE TABLE project_folders (project_id TEXT, path TEXT);
               INSERT INTO project_folders VALUES ('p1', '/home/ana/computer'), ('p2', '/home/ana/code/notes');
               CREATE TABLE repository_bindings (slug TEXT, display_name TEXT, remote_fingerprints TEXT);
               INSERT INTO repository_bindings VALUES ('api', 'Kestrel API', '[\"github.com/hawks/api.git\", 3]');
               CREATE TABLE repository_locations (path TEXT, observed_remotes TEXT);
               INSERT INTO repository_locations VALUES ('/home/ana/code/checkout', 'not json');`)",
            &profile.path().join("althar.sqlite"),
        );
        let facts = store_facts(profile.path()).unwrap();
        let migrations: Vec<i64> = facts.migrations.iter().map(|one| one.id).collect();
        assert_eq!(migrations, [1, 2]);
        assert_eq!(
            facts.projects,
            ["Kestrel", "kestrel"],
            "this computer's own place is Althar's word"
        );
        assert_eq!(
            facts.repositories,
            ["api", "Kestrel API", "checkout", "notes", "hawks", "api"]
        );
    }

    #[test]
    fn names_the_agents_as_the_desktops_own_program_prints_them_and_none_where_it_is_not_there() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("agents.js");
        assert_eq!(agents_by(&program), None);
        std::fs::write(
            &program,
            r#"console.log(JSON.stringify([
                { id: 'codex', name: 'Codex', version: '1.2.3', adapter: '0.9.0', signIn: 'unknown' },
                { id: 'other', name: 'Other', version: 7 },
            ]))"#,
        )
        .unwrap();
        let agents = agents_by(&program).unwrap();
        assert_eq!(
            agents.len(),
            1,
            "one that isn't what it should be is left out"
        );
        assert_eq!(agents[0].id, "codex");
        assert_eq!(agents[0].version.as_deref(), Some("1.2.3"));
    }
}
