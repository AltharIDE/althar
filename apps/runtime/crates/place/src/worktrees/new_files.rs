//! A new file nobody has added yet, read as git would add it: a link as its target, never what it points at, and anything
//! that isn't a file or a link not at all (packages/runtime/src/workspace/worktrees/diffs.ts, `newFile`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _};
use std::path::Path;

/// How much of a new file is read.
pub const READ_AT_MOST: u64 = 2 * 1024 * 1024;

/// What a new file holds, as git would add it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewFile {
    Text(String),
    Binary,
    /// A link, by its target.
    Link(String),
    /// Nothing git adds.
    Other,
}

/// Whether bytes look like a binary file: git's own test, a NUL early on.
fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8_000).any(|byte| *byte == 0)
}

/// Opened not following a link, should the file have become one since it was looked at, nor waiting on a pipe.
fn opened(at: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
        options.custom_flags(flags.bits().cast_signed());
    }
    options.open(at)
}

/// Reads a new file, blocking; with `read` unset, a file is only told to be one, its text left empty.
pub fn new_file(worktree: &Path, path: &str, read: bool) -> NewFile {
    read_new(&worktree.join(path), read).unwrap_or(NewFile::Other)
}

fn read_new(at: &Path, read: bool) -> io::Result<NewFile> {
    let found = fs::symlink_metadata(at)?;
    if found.is_symlink() {
        let target = fs::read_link(at)?;
        return Ok(NewFile::Link(target.to_string_lossy().into_owned()));
    }
    if !found.is_file() {
        return Ok(NewFile::Other);
    }
    if !read {
        return Ok(NewFile::Text(String::new()));
    }
    let file = opened(at)?;
    // What was opened, not what was looked at: a pipe put in its place isn't read.
    if !file.metadata()?.is_file() {
        return Ok(NewFile::Other);
    }
    let mut bytes = Vec::new();
    file.take(READ_AT_MOST.min(found.len()))
        .read_to_end(&mut bytes)?;
    Ok(if looks_binary(&bytes) {
        NewFile::Binary
    } else {
        NewFile::Text(String::from_utf8_lossy(&bytes).into_owned())
    })
}
