//! Where the host keeps its workspace (`configuredHome`, apps/host/src/config/configuration.ts): its profile, and the
//! worktrees' folder it was first given. What is stored wins over a default, and another folder is a migration its operator
//! makes, never one a start makes by itself.

use std::path::{Path, PathBuf};

use althar_kit::files::{create_private, existing_directory, private_directory};
use serde::{Deserialize, Serialize};

use super::error::{Code, HostError, Hosted, not_initialized};
use super::options::{HostOptions, is_plain};
use super::private::{on_disk, read};

#[derive(Serialize, Deserialize)]
struct Configuration {
    version: u8,
    worktrees: String,
}

fn worktrees_in(stored: &[u8]) -> Hosted<PathBuf> {
    let read: Option<Configuration> = serde_json::from_slice(stored).ok();
    let read = read.filter(|read| read.version == 1).ok_or_else(|| {
        HostError::invalid("The host configuration is invalid. Restore its original host.json.")
    })?;
    if !Path::new(&read.worktrees).is_absolute() || !is_plain(&read.worktrees) {
        return Err(HostError::invalid(
            "The stored worktree location must be an absolute path without control characters.",
        ));
    }
    Ok(althar_git::resolve(Path::new("/"), read.worktrees))
}

fn configure(options: &HostOptions, initialize: bool) -> Hosted<HostOptions> {
    let directory = |path: &Path, create: bool| {
        if create {
            private_directory(path)
        } else {
            existing_directory(path)
        }
    };
    let profile = directory(Path::new(&options.profile), initialize)?;
    let path = profile.join("host.json");
    let stored = match read(&path, 4096)? {
        Some(stored) => stored,
        None if !initialize => return Err(not_initialized()),
        None => {
            let worktrees = private_directory(Path::new(&options.worktrees))?;
            let kept = Configuration {
                version: 1,
                worktrees: worktrees.to_string_lossy().into_owned(),
            };
            let kept = serde_json::to_vec(&kept).map_err(|_| HostError::storage())?;
            create_private(&path, &kept)?;
            read(&path, 4096)?.unwrap_or_default()
        }
    };
    let worktrees = worktrees_in(&stored)?;
    if options.worktrees_explicit {
        let asked = existing_directory(Path::new(&options.worktrees))?;
        if asked != worktrees {
            return Err(HostError::new(
                Code::InvalidConfig,
                "This host already has a different worktree location. Migrate its folders explicitly before changing that location.",
            ));
        }
    }
    // A disk or a folder that is missing must not turn into a new, empty one as it starts again.
    let worktrees = existing_directory(&worktrees)?;
    Ok(HostOptions {
        profile: profile.to_string_lossy().into_owned(),
        worktrees: worktrees.to_string_lossy().into_owned(),
        ..options.clone()
    })
}

/// The options with the paths the host keeps its workspace at; made, where it is being initialized.
pub async fn configured_home(options: &HostOptions, initialize: bool) -> Hosted<HostOptions> {
    let options = options.clone();
    on_disk(move || configure(&options, initialize)).await
}
