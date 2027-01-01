//! Where a downloaded agent is kept: each version in a folder of its own, with `current` pointing at the one in use.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use althar_agents::processes::{clean_up, remove_fully};
use althar_agents::system::System;

use super::Set;
use crate::agents::off_thread;

/// Letters no two are given: what a folder or a link made only for a while is named by.
pub(super) fn unique() -> std::io::Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(super::fetching::hex(&bytes))
}

/// An install under way: its place among those that are, and the folder it works in. Both go once nothing works in it any
/// more, however it ended.
pub(super) struct Scratch {
    pub folder: PathBuf,
    what: String,
    agent_id: String,
    installing: Arc<Mutex<Set>>,
}

impl Scratch {
    /// The agent's one install under way, in `folder`; none where another already is.
    pub fn claim(
        installing: &Arc<Mutex<Set>>,
        agent_id: &str,
        folder: PathBuf,
        what: String,
    ) -> Option<Self> {
        let mut now = installing.lock().unwrap_or_else(PoisonError::into_inner);
        now.insert(agent_id.to_owned()).then(|| Self {
            folder,
            what,
            agent_id: agent_id.to_owned(),
            installing: installing.clone(),
        })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        clean_up(&self.folder, &self.what);
        let mut now = self
            .installing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        now.remove(&self.agent_id);
    }
}

/// An install's hold on its scratch, let go of off the thread that answers, as cleaning a large one waits on the disk. Work
/// still under way on the disk has a hold of its own, so the folder stays until that is done.
pub(super) struct Hold(Option<Arc<Scratch>>);

impl Hold {
    pub fn new(scratch: Scratch) -> Self {
        Self(Some(Arc::new(scratch)))
    }

    /// Another hold, for work on the disk. None once let go of.
    pub fn again(&self) -> Option<Arc<Scratch>> {
        self.0.clone()
    }

    /// Lets go of it, and waits until it is clean.
    pub async fn done(mut self) {
        let held = self.0.take();
        off_thread(move || drop(held)).await;
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(held) = self.0.take() {
            // Whoever asked has gone, so nobody waits for it.
            drop(tokio::task::spawn_blocking(move || drop(held)));
        }
    }
}

/// What a version's folder is made of.
pub(super) enum Kept {
    /// All a pinned archive or a package held.
    Whole(PathBuf),
    /// The command alone, under this name.
    Alone(PathBuf, String),
}

impl Kept {
    fn place(&self, version: &Path) -> std::io::Result<()> {
        match self {
            Self::Whole(whole) => std::fs::rename(whole, version),
            Self::Alone(command, name) => {
                std::fs::create_dir(version)?;
                std::fs::rename(command, version.join(name))
            }
        }
    }
}

/// `link` made to point at the version's folder, `tag` in the folder both are in. A junction on Windows, which needs no
/// administrator, and an absolute target; a relative link elsewhere.
fn point(system: System, home: &Path, tag: &str, link: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let _ = system;
        junction::create(home.join(tag), link)
    }
    #[cfg(unix)]
    {
        let target = match system {
            System::Windows => home.join(tag),
            _ => PathBuf::from(tag),
        };
        std::os::unix::fs::symlink(target, link)
    }
}

/// Removes a link alone, never what it points at; nothing there is fine.
fn unlink(link: &Path) -> std::io::Result<()> {
    // A junction is removed as a folder is, which never goes into it.
    let removed = std::fs::remove_file(link).or_else(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Err(error),
        _ => std::fs::remove_dir(link),
    });
    match removed {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Removes what an install cut short left beside the versions in `home`: where it downloaded, and a link not yet in place.
pub(super) fn clear_left(home: &Path, what: &str) {
    for entry in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let left = [".download-", ".adopt-", ".current-"];
        if left.iter().any(|left| name.starts_with(left)) {
            clean_up(&entry.path(), what);
        }
    }
}

/// Makes `tag`'s folder in `home` the copy in use: what was unpacked put there, then `current` moved to it in one step, and
/// the versions before it gone, with what any earlier download left; one an agent still runs from stays.
pub(super) fn keep(
    system: System,
    home: &Path,
    tag: &str,
    kept: &Kept,
    agent_name: &str,
) -> std::io::Result<()> {
    let version = home.join(tag);
    remove_fully(&version).map_err(|failed| std::io::Error::other(failed.reason))?;
    kept.place(&version)?;
    let next = home.join(format!(".current-{}", unique()?));
    point(system, home, tag, &next)?;
    let current = home.join("current");
    // Windows can't rename over a junction, so the old one goes first; elsewhere the rename replaces it in one step.
    let moved = match system {
        System::Windows => unlink(&current),
        _ => Ok(()),
    };
    if let Err(error) = moved.and_then(|()| std::fs::rename(&next, &current)) {
        let _ = unlink(&next);
        return Err(error);
    }
    let what = format!("an earlier {agent_name} Althar downloaded");
    for entry in std::fs::read_dir(home)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != tag && name != "current" && !name.starts_with('.') {
            clean_up(&entry.path(), &what);
        }
    }
    Ok(())
}

/// A copy of a folder that costs nothing on the same disk: each file hard-linked, or copied where it can't be; no links.
pub(super) fn lend_into(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut folder = std::fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            lend_into(&source, &target)?;
        } else if kind.is_file() && std::fs::hard_link(&source, &target).is_err() {
            // Copied with who may run it.
            std::fs::copy(&source, &target)?;
        }
    }
    Ok(())
}
