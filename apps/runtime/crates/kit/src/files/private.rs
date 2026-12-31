//! Files that are this person's alone, as the workspace keeps a key or a setting of who may reach it
//! (packages/runtime/src/kit/files/privateFiles.ts): read only where nobody else could have written or can read them, and
//! written whole or not at all.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Why a private file isn't read.
#[derive(Debug, thiserror::Error)]
pub enum PrivateFileError {
    /// It isn't a file of this person's alone.
    #[error(
        "Host files must be owned by this user, private, and regular files or directories, without symbolic links."
    )]
    Unsafe,
    /// It is longer than what it holds can be.
    #[error("A private host file exceeds its size limit.")]
    TooLong,
    /// The system wouldn't.
    #[error(transparent)]
    System(#[from] io::Error),
}

/// What a private file holds, of `most` bytes at most; none where there is none. A link put in its place is never followed,
/// nor is one read that another person owns, or that others may read.
pub fn read_private(path: &Path, most: usize) -> Result<Option<Vec<u8>>, PrivateFileError> {
    let file = match system::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) if system::is_link(&error) => return Err(PrivateFileError::Unsafe),
        Err(error) => return Err(error.into()),
    };
    if !system::is_private(&file, path)? {
        return Err(PrivateFileError::Unsafe);
    }
    let limit = u64::try_from(most).unwrap_or(u64::MAX);
    if file.metadata()?.len() > limit {
        return Err(PrivateFileError::TooLong);
    }
    // One byte past it, in case it grows as it is read.
    let mut held = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut held)?;
    if held.len() > most {
        return Err(PrivateFileError::TooLong);
    }
    Ok(Some(held))
}

/// Writes a private file in the place of what is there, whole and on the disk before it is seen there.
pub fn write_private(path: &Path, holds: &[u8]) -> io::Result<()> {
    let mut random = [0_u8; 12];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let ending: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".{ending}.tmp"));
    let aside = PathBuf::from(aside);
    let written = put(&aside, holds).and_then(|()| std::fs::rename(&aside, path));
    if written.is_err() {
        // Gone already where it was never made.
        let _ = std::fs::remove_file(&aside);
    }
    written?;
    path.parent().map_or(Ok(()), system::kept)
}

fn put(path: &Path, holds: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file: File = options.open(path)?;
    file.write_all(holds)?;
    file.sync_all()
}

#[cfg(unix)]
mod system {
    use std::fs::File;
    use std::io;
    use std::os::unix::fs::MetadataExt as _;
    use std::path::Path;

    use rustix::fs::{Mode, OFlags, open as open_at};

    pub fn open(path: &Path) -> io::Result<File> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        Ok(File::from(open_at(path, flags, Mode::empty())?))
    }

    pub fn is_link(error: &io::Error) -> bool {
        error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error())
    }

    pub fn is_private(file: &File, _: &Path) -> io::Result<bool> {
        let found = file.metadata()?;
        let own = found.uid() == rustix::process::getuid().as_raw();
        Ok(found.is_file() && own && found.mode() & 0o077 == 0)
    }

    /// The folder's own record of what is in it, on the disk.
    pub fn kept(folder: &Path) -> io::Result<()> {
        // The folder of a bare name is this one.
        let folder = if folder.as_os_str().is_empty() {
            Path::new(".")
        } else {
            folder
        };
        File::open(folder)?.sync_all()
    }
}

#[cfg(windows)]
mod system {
    use std::fs::File;
    use std::io;
    use std::path::Path;

    use super::super::beneath;

    pub fn open(path: &Path) -> io::Result<File> {
        File::open(path)
    }

    pub fn is_link(_: &io::Error) -> bool {
        false
    }

    /// What was opened is what is at its path, and that is no link.
    pub fn is_private(file: &File, path: &Path) -> io::Result<bool> {
        let named = std::fs::symlink_metadata(path)?;
        let (there, _) = beneath::links_of(path)?;
        Ok(named.is_file() && there.is_some() && there == beneath::which(file))
    }

    pub fn kept(_: &Path) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_and_nothing_is_left_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("kept.json");
        assert!(read_private(&path, 16).unwrap().is_none());
        for holds in [b"one".as_slice(), b"another"] {
            write_private(&path, holds).unwrap();
            assert_eq!(read_private(&path, 16).unwrap().as_deref(), Some(holds));
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        assert!(matches!(
            read_private(&path, 6),
            Err(PrivateFileError::TooLong)
        ));
        assert!(write_private(&folder.path().join("none/kept.json"), b"x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn one_others_may_read_or_a_link_is_refused() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("kept.json");
        write_private(&path, b"x").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let link = folder.path().join("link.json");
        symlink(&path, &link).unwrap();
        assert!(matches!(
            read_private(&link, 16),
            Err(PrivateFileError::Unsafe)
        ));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(matches!(
            read_private(&path, 16),
            Err(PrivateFileError::Unsafe)
        ));
        assert!(matches!(
            read_private(folder.path(), 16),
            Err(PrivateFileError::Unsafe)
        ));
    }
}
