//! Files as the workspace reads them (packages/runtime/src/kit/files, and what `store/artifacts/handed.ts` asks of a
//! path): where a path really is, whether anything is there, a file opened beneath a folder that others change, the disk a folder is on, and where new tasks' folders go. Each
//! waits on the disk: never on a thread that answers.

mod beneath;
mod disk;
mod fit_picture;
mod owned;
mod private;
mod task_root;
mod usage;

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

pub use beneath::{Anchor, FolderMark, file_id, names_of, open_beneath};
pub use disk::{Disk, device_of, disk_of};
pub use fit_picture::fit_picture;
pub use owned::owned_bytes;
pub use private::{
    PrivateFileError, create_private, existing_directory, is_alone, private_directory,
    private_temp, private_temp_in, read_alone, read_private, remove_private, write_private,
};
pub use task_root::{TASK_FOLDERS_MARK, TaskRoot, usable_root};
pub use usage::{Measured, Size, is_beneath, measure};

/// Where a path really is, its links followed (`realpath`), as this system writes it: without the mark Windows puts
/// before the paths it resolves, which git doesn't read.
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    std::fs::canonicalize(path).map(unmarked)
}

/// Whether anything is at a path (`there`, packages/runtime/src/kit/files/there.ts), a link whose end isn't there too. One
/// that can't be looked at, as under a folder that can't be read, is taken to be there: nothing is forgotten, or marked
/// gone, for it.
pub fn there(path: &Path) -> bool {
    let gone = [io::ErrorKind::NotFound, io::ErrorKind::NotADirectory];
    std::fs::symlink_metadata(path).map_or_else(|error| !gone.contains(&error.kind()), |_| true)
}

/// A path without Windows' `\\?\`.
fn unmarked(path: PathBuf) -> PathBuf {
    let plain = path.to_str().and_then(|path| {
        let bare = path.strip_prefix(r"\\?\")?;
        Some(match bare.strip_prefix(r"UNC\") {
            Some(share) => PathBuf::from(format!(r"\\{share}")),
            None => PathBuf::from(bare),
        })
    });
    plain.unwrap_or(path)
}

/// Where a path really is, where that is in one of `folders`, or is one of them (`inside`): none where it isn't there, or a
/// link leads out of them.
pub fn real_inside(path: &Path, folders: &[&Path]) -> Option<PathBuf> {
    let real = real_path(path).ok()?;
    let within = |folder: &&Path| real_path(folder).is_ok_and(|root| real.starts_with(root));
    folders.iter().any(within).then_some(real)
}

/// One name of a file or a folder, never a way to another: on Windows a backslash is one too, and a colon names a
/// stream.
fn is_name(piece: &OsStr) -> bool {
    let bytes = piece.as_encoded_bytes();
    let parts = |byte: &u8| matches!(byte, b'/' | 0) || (cfg!(windows) && b"\\:".contains(byte));
    !matches!(bytes, b"" | b"." | b"..") && !bytes.iter().any(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_system_says_is_not_there_is_gone() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("file");
        assert!(!there(&file));
        std::fs::write(&file, "").unwrap();
        assert!(there(&file) && !there(&file.join("under")));
        #[cfg(unix)]
        {
            // A link to nothing is something; and nobody can look past one to itself, whoever they are.
            let (loose, round) = (root.path().join("loose"), root.path().join("round"));
            std::os::unix::fs::symlink(root.path().join("nowhere"), &loose).unwrap();
            std::os::unix::fs::symlink(&round, &round).unwrap();
            assert!(there(&loose) && there(&round.join("under")));
        }
    }

    #[test]
    fn a_name_is_never_a_way_elsewhere() {
        for name in ["a", "a b", "...", ".git", "é"] {
            assert!(is_name(OsStr::new(name)), "{name}");
        }
        for name in ["", ".", "..", "a/b", "/", "a\0b"] {
            assert!(!is_name(OsStr::new(name)), "{name}");
        }
        for name in ["a\\b", "a:b"] {
            assert_eq!(is_name(OsStr::new(name)), !cfg!(windows), "{name}");
        }
    }

    #[test]
    fn a_path_is_read_without_windows_mark() {
        for (marked, plain) in [
            (r"\\?\C:\a b", r"C:\a b"),
            (r"\\?\UNC\srv\share\a", r"\\srv\share\a"),
            ("/a/b", "/a/b"),
        ] {
            assert_eq!(unmarked(PathBuf::from(marked)), Path::new(plain));
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_link_out_of_a_folder_is_not_inside_it() {
        let held = tempfile::tempdir().unwrap();
        let (inner, outer) = (held.path().join("in"), held.path().join("out"));
        for folder in [&inner, &outer, &held.path().join("in-two")] {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("a"), "x").unwrap();
        }
        std::os::unix::fs::symlink(outer.join("a"), inner.join("leads")).unwrap();
        let inside = |path: &Path| real_inside(path, &[&inner]);
        assert!(inside(&inner.join("a")).is_some());
        assert!(inside(&inner).is_some());
        for elsewhere in ["in/leads", "in-two/a", "in/none", "in/../out/a"] {
            assert_eq!(inside(&held.path().join(elsewhere)), None, "{elsewhere}");
        }
    }
}
