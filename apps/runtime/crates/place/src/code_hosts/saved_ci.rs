//! What an agent saves of CI in its task's worktree, at `.althar/ci` (`saveCI`, packages/runtime/src/connections/codeHosts/
//! readChecks.ts): scratch exports only, with no host-controlled path, no link followed, nothing extracted nor run, and nothing
//! that is there written over.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use althar_record::json::sha256_hex;

/// Something to save, and what names it.
pub(super) struct Kept {
    pub id: String,
    pub extension: &'static str,
    pub bytes: Vec<u8>,
}

/// Each target repository needs its own ignore, independent of Althar's checkout.
const IGNORED: &str = "*\n";

/// Saves it, giving where, from the worktree; or why not, in words for the agent.
pub(super) async fn save_ci(workspace: &Path, kept: Kept) -> Result<String, String> {
    let workspace = workspace.to_owned();
    let saving = tokio::task::spawn_blocking(move || saved(&workspace, &kept));
    let saved = saving
        .await
        .unwrap_or_else(|error| Err(NotSaved::Failed(io::Error::other(error))));
    saved.map_err(|not| match not {
        NotSaved::There(name) => format!(
            "CI output is already saved at .althar/ci/{name}; existing files are never overwritten."
        ),
        NotSaved::Failed(error) => format!("Couldn't save CI output: Error: {error}"),
    })
}

enum NotSaved {
    There(String),
    Failed(io::Error),
}

impl From<io::Error> for NotSaved {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

fn saved(workspace: &Path, kept: &Kept) -> Result<String, NotSaved> {
    let folder = scratch(workspace)?;
    ignored(&folder)?;
    let name = name_of(kept);
    let target = folder.join(&name);
    let mut file = made_new(&target).map_err(|error| {
        let there = error.kind() == ErrorKind::AlreadyExists
            && fs::symlink_metadata(&target).is_ok_and(|there| there.is_file());
        if there {
            NotSaved::There(name.clone())
        } else {
            NotSaved::Failed(error)
        }
    })?;
    if let Err(error) = file.write_all(&kept.bytes) {
        // Never left in part under a name nothing is written over.
        drop(file);
        let _ = fs::remove_file(&target);
        return Err(error.into());
    }
    Ok(format!(".althar/ci/{name}"))
}

/// The folder it goes in, made where it isn't there: a folder itself, each on the way to it too, never a link to one.
fn scratch(workspace: &Path) -> io::Result<PathBuf> {
    let mut folder = fs::canonicalize(workspace)?;
    for part in [".althar", "ci"] {
        folder.push(part);
        match fs::create_dir(&folder) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        if !fs::symlink_metadata(&folder)?.is_dir() || fs::canonicalize(&folder)? != folder {
            return Err(io::Error::other(
                "CI scratch directory must not be a symlink",
            ));
        }
    }
    Ok(folder)
}

fn ignored(folder: &Path) -> io::Result<()> {
    let ignore = folder.join(".gitignore");
    match made_new(&ignore) {
        Ok(mut file) => file.write_all(IGNORED.as_bytes()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let there = fs::symlink_metadata(&ignore)?.is_file();
            if there && fs::read(&ignore)? == IGNORED.as_bytes() {
                Ok(())
            } else {
                Err(io::Error::other(
                    "CI scratch .gitignore must contain only *",
                ))
            }
        }
        Err(error) => Err(error),
    }
}

/// A file made anew, the person's alone: one there already isn't opened, nor what a link there leads to.
fn made_new(path: &Path) -> io::Result<File> {
    let mut how = OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        how.mode(0o600);
    }
    how.open(path)
}

fn name_of(kept: &Kept) -> String {
    let plain = kept.id.chars().map(|c| match c {
        c if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') => c.to_string(),
        c => "_".repeat(c.len_utf16()),
    });
    let mut plain: String = plain.collect();
    plain.truncate(80);
    let sum = sha256_hex(&kept.id);
    format!("{plain}-{}.{}", &sum[..12], kept.extension)
}
