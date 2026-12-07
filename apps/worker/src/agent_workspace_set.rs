use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use rustix::fs::{CWD, RenameFlags, renameat_with};

use crate::{
    agent_workspace::{WorkspaceTransfer, private_directory},
    valid_id,
    wire::{AgentWorkspaceRepository, AgentWorkspaceSource},
};

const MAX_REPOSITORIES: usize = 8;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Invalid or oversized set of worker repositories",
    )
}

/// A repository's folder in a set's: a plain name, never a path.
pub(crate) fn valid_folder(folder: &str) -> bool {
    (1..=64).contains(&folder.len())
        && folder.as_bytes()[0].is_ascii_alphanumeric()
        && folder.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
        })
}

pub(crate) struct AgentWorkspace {
    pub(crate) root: PathBuf,
    repositories: BTreeMap<String, PathBuf>,
}

impl AgentWorkspace {
    pub(crate) fn single(root: PathBuf) -> Self {
        Self {
            root,
            repositories: BTreeMap::new(),
        }
    }

    pub(crate) fn checkout(&self, workspace: &str) -> Option<&Path> {
        if self.repositories.is_empty() && workspace.is_empty() {
            return Some(&self.root);
        }
        self.repositories.get(workspace).map(PathBuf::as_path)
    }

    /// Where a file of the run is read, written or listed: a repository's checkout, or a set's own folder, above its
    /// repositories, by an empty workspace ID.
    pub(crate) fn folder(&self, workspace: &str) -> Option<&Path> {
        if workspace.is_empty() {
            return Some(&self.root);
        }
        self.checkout(workspace)
    }
}

pub(crate) struct WorkspaceSet {
    staging: PathBuf,
    /// The project's folder, where its copy of the history is kept: each repository's send goes through it.
    project: PathBuf,
    destination: PathBuf,
    installed: AgentWorkspace,
}

impl WorkspaceSet {
    pub(crate) fn new(
        destination: PathBuf,
        run_id: &str,
        primary: &str,
        repos: &[AgentWorkspaceRepository],
    ) -> io::Result<Self> {
        if !(2..=MAX_REPOSITORIES).contains(&repos.len()) {
            return Err(invalid());
        }
        let mut names = HashSet::new();
        let mut repositories = BTreeMap::new();
        for entry in repos {
            if !valid_id(&entry.workspace_id, "ws_")
                || !valid_folder(&entry.directory)
                || !names.insert(entry.directory.as_str())
            {
                return Err(invalid());
            }
            if repositories
                .insert(
                    entry.workspace_id.clone(),
                    destination.join(&entry.directory),
                )
                .is_some()
            {
                return Err(invalid());
            }
            // Each repository's send is bounded by its own size; after the first, it carries only what the copy lacks.
            if entry.source.is_none() {
                return Err(invalid());
            }
        }
        if !repositories.contains_key(primary) {
            return Err(invalid());
        }
        let project = destination.parent().ok_or_else(invalid)?;
        match private_directory(project) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
        if project.canonicalize()? != project
            || !project.is_dir()
            || fs::symlink_metadata(&destination).is_ok()
        {
            return Err(invalid());
        }
        let staging = project.join(format!(".{run_id}.workspaces"));
        private_directory(&staging)?;
        let installed = AgentWorkspace {
            root: destination.clone(),
            repositories,
        };
        Ok(Self {
            staging,
            project: project.to_owned(),
            destination,
            installed,
        })
    }

    pub(crate) fn uploads<'a>(
        &self,
        entries: &'a [AgentWorkspaceRepository],
    ) -> io::Result<Vec<(WorkspaceTransfer, &'a AgentWorkspaceSource)>> {
        entries
            .iter()
            .map(|entry| {
                let source = entry.source.as_ref().ok_or_else(invalid)?;
                let transfer = WorkspaceTransfer::create(
                    self.staging.join(&entry.directory),
                    &entry.workspace_id,
                    source,
                    &self.project,
                )?;
                Ok((transfer, source))
            })
            .collect()
    }

    pub(crate) fn publish(self) -> io::Result<AgentWorkspace> {
        renameat_with(
            CWD,
            &self.staging,
            CWD,
            &self.destination,
            RenameFlags::NOREPLACE,
        )
        .map_err(io::Error::from)?;
        fs::File::open(self.destination.parent().ok_or_else(invalid)?)?.sync_all()?;
        Ok(AgentWorkspace {
            root: self.installed.root.clone(),
            repositories: self.installed.repositories.clone(),
        })
    }
}

impl Drop for WorkspaceSet {
    fn drop(&mut self) {
        // Once published, the staging name is gone. Never remove a checkout an agent used.
        if let Err(error) = fs::remove_dir_all(&self.staging)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("Could not remove a staged workspace set ({})", error.kind());
        }
    }
}
