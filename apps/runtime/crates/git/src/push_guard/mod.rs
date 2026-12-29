//! What can't be undone from a task, stopped where it happens, at git itself (ADR-071): the hooks folder of
//! packages/runtime/src/policy/rules/pushGuard.ts. A push to the default branch, a force push, deleting a branch that isn't
//! the task's, on the remote or here, and moving one so it loses commits. The rules read a command for these, but a script
//! or a loop hides them, and inside its sandbox a lead's command isn't read at all. So every lead's git takes its hooks from
//! a folder of Althar's (`core.hooksPath`, by the environment), whose `pre-push` and `reference-transaction` stop them,
//! saying what and how to ask for it, and whose every hook then runs the repository's own, as it would have run.
//!
//! Where the person allows a request that is one of these, Althar writes the session a pass naming the git commands they
//! allowed, for the next two minutes, each with the repository it runs in and, for a push, the URL it pushes to. The guard
//! lets through only a git whose own words (`ps`), repository and URL are one of those, and only that one run of it.
//!
//! It holds against a mistake, not an agent set on getting past it: one that changes its environment or git's config gets
//! past it, as one outside its sandbox could anyway. Althar's own git runs no hooks (`Git`). What a lead's environment adds
//! for it, and who writes its passes, are the rules' (`guardEnv`, `passGuard`).

mod scripts;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub use scripts::HOOKS;
use scripts::{GUARD, SHIM};

/// The guard's folder: its hooks, the guard, and each session's pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guard {
    /// Where git takes its hooks from.
    pub hooks: PathBuf,
    /// Where each session's pass is.
    pub passes: PathBuf,
}

/// Althar's hooks folder for a runtime, made the first time it's asked for.
#[derive(Debug, Default)]
pub struct Guards(Mutex<Option<Guard>>);

impl Guards {
    /// The hooks folder, made in `root` where there is none yet, outside any agent's sandbox. One that couldn't be made is
    /// tried again when it is next asked for.
    pub fn guard(&self, root: &Path) -> io::Result<Guard> {
        let mut made = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(guard) = &*made {
            return Ok(guard.clone());
        }
        let guard = make(root)?;
        *made = Some(guard.clone());
        Ok(guard)
    }

    /// The hooks folder where it is made already: with none, no git runs the guard yet, and nothing needs a pass.
    pub fn made(&self) -> Option<Guard> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Writes the folder: the guard, every hook, and nothing in its passes yet. It stays for as long as anything may run its
/// hooks, past this run of the runtime.
fn make(root: &Path) -> io::Result<Guard> {
    let folder = tempfile::Builder::new()
        .prefix("althar-guard-")
        .rand_bytes(6)
        .tempdir_in(root)?;
    let (hooks, passes) = (folder.path().join("hooks"), folder.path().join("passes"));
    fs::create_dir(&hooks)?;
    fs::create_dir(&passes)?;
    write(&folder.path().join("guard"), GUARD)?;
    for hook in HOOKS {
        write(&hooks.join(hook), SHIM)?;
    }
    let _ = folder.keep();
    Ok(Guard { hooks, passes })
}

/// Writes a script anyone may run, and only its owner may change.
fn write(path: &Path, text: &str) -> io::Result<()> {
    fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}
