//! What a report can say with no runtime to ask: when it hasn't started, has stopped, or can't open the store, as after
//! an update that couldn't move it (apps/desktop/src/main/report/mainFacts.ts). The store's migrations and the names to
//! hide, read from it read-only by the Node Althar ships, which has SQLite. The agents and their versions aren't read:
//! only the runtime knows them here.

use std::path::Path;
use std::time::Duration;

use super::facts::{RuntimeFacts, facts_in};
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
}
