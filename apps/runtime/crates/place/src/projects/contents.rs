//! What is in a project's repositories, for the person to pick from: the folders at the head of its default branch, where
//! an artifact could be saved (`folders`, packages/runtime/src/coordinator/canvases/canvasSaves.ts), and the scripts its
//! package.json files say, as they are here (`scripts`, packages/runtime/src/workspace/launches/launches.ts).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};

use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Instance, ReadError};
use althar_rules::reach::{Script, scripts_in};
use althar_rules::system::Machine;
use rusqlite::Connection;

use super::{Projects, on_disk};

/// The most folders a listing says.
const FOLDER_LIMIT: usize = 5000;

/// Where teams usually keep designs, the likeliest first.
const DESIGNS: [&str; 3] = ["design", "designs", "docs/design"];

/// A repository's folders, each with its slash at the end; whether there are more than are said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folders {
    pub folders: Vec<String>,
    pub truncated: bool,
}

/// The head of a repository's default branch as last read, and its folders there.
#[derive(Clone, Debug)]
pub(super) struct Tree {
    commit: String,
    folders: Folders,
}

/// A script, by the repository it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryScript {
    pub repository: String,
    pub script: Script,
}

impl Projects {
    fn trees(&self) -> MutexGuard<'_, HashMap<String, Tree>> {
        self.trees.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The head of a repository's default branch, as its remote last said it is here, and where the repository is: none where
    /// it has no clone on this device, or no remote.
    async fn default_head(
        &self,
        project_id: &str,
        repository_id: &str,
    ) -> Result<Option<(PathBuf, String)>, ReadError> {
        let (project, repository) = (project_id.to_owned(), repository_id.to_owned());
        let read = move |connection: &Connection, instance: &Instance| {
            let found = first(
                connection,
                "SELECT b.default_base_ref, l.path FROM repository_bindings b
                LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1 AND l.state = 'ready'
                WHERE b.project_id = ?2 AND b.detached_at IS NULL AND b.id = ?3",
                [&instance.device_id, &project, &repository],
                |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?)),
            )?;
            found.ok_or_else(|| ReadError::not_found("repository", &repository))
        };
        let (base, Some(path)) = self.read(read).await? else {
            return Ok(None);
        };
        let (git, at) = (&self.git, PathBuf::from(path));
        let head = ["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"];
        let head = match git.git(&at, head).await {
            Ok(head) => Some(head),
            Err(_) => base.map(|base| format!("refs/remotes/origin/{base}")),
        };
        let Some(head) = head else {
            return Ok(None);
        };
        let commit = git.commit_of(&at, &head).await.ok();
        Ok(commit.map(|commit| (at, commit)))
    }

    /// The folder a repository keeps its designs in, of those teams usually do, at the head of its default branch; none where
    /// it has none, or that can't be read.
    pub async fn design_folder(
        &self,
        project_id: &str,
        repository_id: &str,
    ) -> Option<&'static str> {
        let (at, commit) = self
            .default_head(project_id, repository_id)
            .await
            .ok()
            .flatten()?;
        let asked = ["ls-tree", "-d", "-z", "--name-only", &commit, "--"];
        let asked = asked.into_iter().chain(DESIGNS);
        let listed = self.git.exactly(&at, asked).await.ok()?;
        let there: Vec<&str> = listed.split('\0').collect();
        DESIGNS.into_iter().find(|folder| there.contains(folder))
    }

    /// A repository's folders at the head of its default branch, as its remote last said it is here: none where it has no
    /// clone on this device, or no remote.
    pub async fn folders(
        &self,
        project_id: &str,
        repository_id: &str,
    ) -> Result<Folders, ReadError> {
        let Some((at, commit)) = self.default_head(project_id, repository_id).await? else {
            return Ok(Folders::default());
        };
        let read = self.trees().get(repository_id).cloned();
        if let Some(tree) = read.filter(|tree| tree.commit == commit) {
            return Ok(tree.folders);
        }
        let mut listed = self.git.folders_in(&at, &commit, FOLDER_LIMIT).await?;
        let truncated = listed.len() > FOLDER_LIMIT;
        listed.truncate(FOLDER_LIMIT);
        let folders = Folders {
            folders: listed.iter().map(|folder| format!("{folder}/")).collect(),
            truncated,
        };
        let tree = Tree {
            commit,
            folders: folders.clone(),
        };
        self.trees().insert(repository_id.to_owned(), tree);
        Ok(folders)
    }

    /// The scripts in the package.json files of the project's repositories, as they are here: of the folder in it the
    /// project is about, where it is about one.
    pub async fn scripts(&self, project_id: &str) -> Result<Vec<RepositoryScript>, ReadError> {
        let project = project_id.to_owned();
        let read = move |connection: &Connection, instance: &Instance| {
            rows(
                connection,
                "SELECT b.display_name, b.folder, l.path FROM repository_bindings b
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1
                WHERE b.project_id = ?2 AND b.detached_at IS NULL
                ORDER BY b.created_at, b.rowid",
                [&instance.device_id, &project],
                |row| {
                    let within: Option<String> = row.get(1)?;
                    Ok((row.get::<_, String>(0)?, within, row.get::<_, String>(2)?))
                },
            )
        };
        let places = self.read(read).await?;
        on_disk(move || {
            let machine = Machine::local();
            let of = |(name, within, root): (String, Option<String>, String)| {
                let folder = within.map_or_else(
                    || root.clone(),
                    |within| Path::new(&root).join(within).to_string_lossy().into_owned(),
                );
                let scripts = scripts_in(&folder, &root, &machine).into_iter();
                let said = scripts.map(move |script| RepositoryScript {
                    repository: name.clone(),
                    script,
                });
                said.collect::<Vec<_>>()
            };
            places.into_iter().flat_map(of).collect()
        })
        .await
    }
}
