//! What a project's leads' sandboxes let through, as Althar works it out on this computer (`workedOutReach`,
//! packages/runtime/src/policy/rules/sandboxReach.ts): from each repository's folder (a task's worktree, else its checkout
//! here) and what is kept for how it runs and is set up, its remotes, and the trackers Althar is connected to.
//!
//! Read from the record ([`places`]), then from the folders ([`Places::reach`]), which waits on the disk.

use std::collections::HashMap;

use althar_domain::ConnectionProduct;
use althar_record::rusqlite::Connection;
use althar_rt_store::reads::rows;
use althar_rt_store::{Instance, ReadError};
use althar_rules::hosts::runs_outside;
use althar_rules::paths::Paths;
use althar_rules::reach::{
    always, commands_in, hosts_in, hosts_of_remote, hosts_of_tracker, install_in, run_command_in,
    run_commands_of, setup_commands_of, writes_in,
};
use althar_rules::system::{Machine, Platform};

use super::permissions::Reach;
use crate::projects::setup::recorded_of;

/// A repository of the project's here.
struct Place {
    root: String,
    /// The folder in it the project is about.
    within: Option<String>,
    run_command: Option<String>,
    run_setup: Option<String>,
    recorded_setup: Option<String>,
    remotes: String,
}

/// A connection that is ready, by its addresses.
struct Connected {
    product: ConnectionProduct,
    web_url: String,
    api_url: String,
}

/// What the record says of where a project's leads work and what it reaches.
pub struct Places {
    places: Vec<Place>,
    /// The commands kept for the project.
    kept: Vec<String>,
    connections: Vec<Connected>,
}

/// Where a project's leads work, or a task's, and what is kept for it.
pub fn places(
    connection: &Connection,
    instance: &Instance,
    project_id: &str,
    task_id: Option<&str>,
) -> Result<Places, ReadError> {
    let worktrees: HashMap<String, String> = rows(
        connection,
        "SELECT binding_id, path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'write'",
        (task_id, &instance.device_id),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?
    .into_iter()
    .collect();
    let bindings = rows(
        connection,
        "SELECT b.id, b.folder AS within, l.path AS repository, b.run_command, b.run_setup, b.recorded_setup,
        l.observed_remotes AS remotes
      FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
      WHERE b.project_id = ?1 AND b.detached_at IS NULL
      ORDER BY b.created_at, b.rowid",
        [project_id, &instance.device_id],
        |row| {
            let id: String = row.get(0)?;
            let repository: String = row.get(2)?;
            Ok(Place {
                root: worktrees.get(&id).cloned().unwrap_or(repository),
                within: row.get(1)?,
                run_command: row.get(3)?,
                run_setup: row.get(4)?,
                recorded_setup: row.get(5)?,
                remotes: row.get(6)?,
            })
        },
    )?;
    let kept = rows(
        connection,
        "SELECT command FROM runnables
      WHERE project_id = ?1 AND dropped_at IS NULL AND command IS NOT NULL
      ORDER BY position, created_at, rowid",
        [project_id],
        |row| row.get(0),
    )?;
    let connections = rows(
        connection,
        "SELECT product, web_url, api_url FROM connections WHERE device_id = ?1 AND state = 'ready'
      ORDER BY created_at, rowid",
        [&instance.device_id],
        |row| {
            let product: String = row.get(0)?;
            Ok((product, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
        },
    )?;
    let connected = |(product, web_url, api_url): (String, String, String)| {
        let product = ConnectionProduct::from_word(&product)?;
        Some(Connected {
            product,
            web_url,
            api_url,
        })
    };
    Ok(Places {
        places: bindings,
        kept,
        // One of a product a newer version knows reaches what it says there.
        connections: connections.into_iter().filter_map(connected).collect(),
    })
}

/// Each once, in the order first met.
fn once(all: impl Iterator<Item = String>) -> Vec<String> {
    let mut met: Vec<String> = Vec::new();
    for one in all {
        if !met.contains(&one) {
            met.push(one);
        }
    }
    met
}

/// How this system writes the folder in a repository a project is about.
fn paths_of(platform: Platform) -> Paths {
    match platform {
        Platform::Windows => Paths::windows("C:\\", Vec::new()),
        _ => Paths::posix("/"),
    }
}

impl Place {
    fn folder(&self, paths: &Paths) -> String {
        match &self.within {
            None => self.root.clone(),
            Some(within) => paths.join(&[&self.root, within]),
        }
    }

    /// The commands its run command and its setup imply, kept or worked out, and those a lead recorded.
    fn own_commands(&self, folder: &str, machine: &Machine) -> Vec<String> {
        let root = &self.root;
        let run = self
            .run_command
            .clone()
            .or_else(|| Some(run_command_in(folder, root, machine.platform, machine)?.command));
        let setup = self
            .run_setup
            .clone()
            .or_else(|| install_in(folder, root, machine));
        let recorded = recorded_of(self.recorded_setup.as_deref());
        let recorded = recorded.map_or_else(Vec::new, |recorded| recorded.commands);
        let run = run.iter().flat_map(|run| run_commands_of(run));
        let setup = setup.iter().chain(&recorded);
        run.chain(setup.flat_map(|setup| setup_commands_of(setup)))
            .collect()
    }

    fn remotes(&self) -> Vec<String> {
        let read: Vec<serde_json::Value> = serde_json::from_str(&self.remotes).unwrap_or_default();
        let named = read.iter().filter_map(serde_json::Value::as_str);
        named.map(str::to_owned).collect()
    }
}

impl Places {
    /// What the sandboxes let through from the start, before the person's edits. It waits on the disk.
    pub fn reach(&self, machine: &Machine) -> Reach {
        let paths = paths_of(machine.platform);
        let places: Vec<(&Place, String)> = (self.places.iter())
            .map(|place| (place, place.folder(&paths)))
            .collect();
        let each = || {
            places
                .iter()
                .map(|(place, folder)| (*place, folder.as_str()))
        };
        let commands = each()
            .flat_map(|(place, folder)| commands_in(folder, &place.root, machine.platform, machine))
            .chain(each().flat_map(|(place, folder)| place.own_commands(folder, machine)))
            .chain(self.kept.iter().flat_map(|kept| run_commands_of(kept)))
            .chain(always(machine.platform));
        let remotes = each().flat_map(|(place, _)| place.remotes());
        let hosts = remotes
            .flat_map(|remote| hosts_of_remote(&remote))
            .chain(each().flat_map(|(place, folder)| hosts_in(folder, &place.root, machine)))
            .chain((self.connections.iter()).flat_map(|connected| {
                hosts_of_tracker(connected.product, &connected.web_url, &connected.api_url)
            }));
        let writes = each()
            .flat_map(|(place, folder)| writes_in(folder, &place.root, machine.platform, machine));
        let mut commands = once(commands);
        commands.retain(|command| runs_outside(command));
        Reach {
            commands,
            hosts: once(hosts),
            denied_hosts: Vec::new(),
            writes: once(writes),
        }
    }
}
