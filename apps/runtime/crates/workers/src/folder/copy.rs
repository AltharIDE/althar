//! A file of a worker task's, read from the workspace's copy of its folder as the worker reads one from its own
//! (packages/runtime/src/kit/files/homeCopyFile.ts): the same paths, beneath the folder, through no link on the way (so none reaches
//! its .git), one regular file with no other name, read no further than the limit. It is opened beneath the folder, so a rename or a
//! link put in its way meanwhile reads nothing outside it.

use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;

use althar_kit::files::{Anchor, names_of, open_beneath};
use althar_rt_reach::encoded::hex;
use ring::digest::{SHA256, digest};

use crate::runs::files::{MOST_FILE, is_file_path};

/// A file's bytes, and what tells them from another's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub bytes: Vec<u8>,
    pub sha256: String,
}

/// The file; none where there is no such file to read. It waits on the disk.
pub fn home_copy_file(worktree: &Path, path: &str) -> Option<Copied> {
    if !is_file_path(path) {
        return None;
    }
    let pieces: Vec<&OsStr> = path.split('/').map(OsStr::new).collect();
    let mut file = open_beneath(&Anchor::of(worktree)?, &pieces)?;
    let opened = file.metadata().ok()?;
    let most = u64::try_from(MOST_FILE).ok()?;
    if names_of(&file, &worktree.join(path))? != 1 || opened.len() > most {
        return None;
    }
    let mut bytes = Vec::new();
    // As much as it says it holds, and one byte more to tell one that grew.
    let mut whole = Read::by_ref(&mut file).take(opened.len() + 1);
    let read = whole.read_to_end(&mut bytes).ok()?;
    let end = file.metadata().ok()?;
    let is_same = u64::try_from(read).ok()? == opened.len()
        && end.len() == opened.len()
        && end.modified().ok()? == opened.modified().ok()?;
    is_same.then(|| Copied {
        sha256: hex(digest(&SHA256, &bytes).as_ref()),
        bytes,
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{create_dir, create_dir_all, hard_link, write};
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn reads_what_the_worker_would_send_and_nothing_beyond_the_folder() {
        let root = tempfile::tempdir().unwrap();
        let (folder, outside) = (root.path().join("task"), root.path().join("outside.txt"));
        create_dir_all(folder.join("src")).unwrap();
        create_dir(folder.join(".git")).unwrap();
        write(folder.join("src/app.ts"), "export {}\n").unwrap();
        write(folder.join(".git/config"), "its own\n").unwrap();
        write(&outside, "not the task’s\n").unwrap();
        // Links in the tree to a file outside it, to its own .git and to a folder of it: none is followed.
        symlink(&outside, folder.join("escape.txt")).unwrap();
        symlink(folder.join(".git"), folder.join("git-link")).unwrap();
        symlink(folder.join("src"), folder.join("linked-src")).unwrap();
        // A file with another name outside the folder.
        hard_link(&outside, folder.join("hard.txt")).unwrap();

        let read = home_copy_file(&folder, "src/app.ts").unwrap();
        assert_eq!(read.bytes, b"export {}\n");
        assert_eq!(read.sha256, hex(digest(&SHA256, b"export {}\n").as_ref()));
        for path in [
            ".git/config",
            "../outside.txt",
            "escape.txt",
            "git-link/config",
            "linked-src/app.ts",
            "hard.txt",
            "src",
            "missing.ts",
            "/etc/passwd",
        ] {
            assert_eq!(home_copy_file(&folder, path), None, "{path}");
        }
    }
}
