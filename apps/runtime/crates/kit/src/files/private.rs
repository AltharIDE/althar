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
    read(path, most, false)
}

/// As [`read_private`], and only where the file has that one name: not one linked to from elsewhere, where it may be changed.
pub fn read_alone(path: &Path, most: usize) -> Result<Option<Vec<u8>>, PrivateFileError> {
    read(path, most, true)
}

fn read(path: &Path, most: usize, alone: bool) -> Result<Option<Vec<u8>>, PrivateFileError> {
    let file = match system::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) if system::is_link(&error) => return Err(PrivateFileError::Unsafe),
        Err(error) => return Err(error.into()),
    };
    if !system::is_private(&file, path)? || (alone && !system::is_alone(&file.metadata()?, path)?) {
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
    let aside = aside(path)?;
    let written = put(&aside, holds).and_then(|()| std::fs::rename(&aside, path));
    if written.is_err() {
        // Gone already where it was never made.
        let _ = std::fs::remove_file(&aside);
    }
    written?;
    path.parent().map_or(Ok(()), system::kept)
}

/// Writes a private file where there is none, whole and on the disk before it is seen there: whether it did. One there already is
/// left as it is, however close two writes come.
pub fn create_private(path: &Path, holds: &[u8]) -> io::Result<bool> {
    let aside = aside(path)?;
    let written = put(&aside, holds).and_then(|()| match std::fs::hard_link(&aside, path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    });
    // Gone already where it was never made.
    let _ = std::fs::remove_file(&aside);
    let created = written?;
    path.parent().map_or(Ok(()), system::kept)?;
    Ok(created)
}

/// A folder that is this person's alone, made so where it isn't there: where it really is. Only the last folder is tightened,
/// never one above it.
pub fn private_directory(path: &Path) -> Result<PathBuf, PrivateFileError> {
    // A person running as root must never tighten a root they named.
    if std::path::absolute(path)?.parent().is_none() {
        return Err(PrivateFileError::Unsafe);
    }
    let mut made = std::fs::DirBuilder::new();
    made.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
    made.create(path)?;
    let found = std::fs::symlink_metadata(path)?;
    if !found.is_dir() || !system::is_own(&found) {
        return Err(PrivateFileError::Unsafe);
    }
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(std::fs::canonicalize(path)?)
}

/// A folder that is there and is this person's alone: where it really is. Nothing of it is changed.
pub fn existing_directory(path: &Path) -> Result<PathBuf, PrivateFileError> {
    let found = std::fs::symlink_metadata(path)?;
    if !found.is_dir() || !system::is_own(&found) || !system::is_closed(&found) {
        return Err(PrivateFileError::Unsafe);
    }
    Ok(std::fs::canonicalize(path)?)
}

/// Removes a private file, where there is one, its folder's record of it on the disk: one a stop left unfinished is finished.
pub fn remove_private(path: &Path, most: usize) -> Result<(), PrivateFileError> {
    if read_private(path, most)?.is_some() {
        std::fs::remove_file(path)?;
    }
    match path.parent().map_or(Ok(()), system::kept) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// A temporary folder that is this person's alone, as Node's `mkdtemp` makes one, named from `prefix` and gone with what is
/// returned. Made so, never tightened after: by itself `tempfile` leaves a folder to everyone on the computer to read.
pub fn private_temp(prefix: &str) -> io::Result<tempfile::TempDir> {
    private_temp_in(&std::env::temp_dir(), prefix)
}

/// As [`private_temp`], in `within`.
pub fn private_temp_in(within: &Path, prefix: &str) -> io::Result<tempfile::TempDir> {
    let mut made = tempfile::Builder::new();
    made.prefix(prefix);
    #[cfg(unix)]
    made.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    made.tempdir_in(within)
}

/// Whether what is at a path is a file of this person's alone, by that one name; none where there is nothing.
pub fn is_alone(path: &Path) -> io::Result<Option<bool>> {
    match std::fs::symlink_metadata(path) {
        Ok(found) => system::is_alone(&found, path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Where a file is written before it is seen in its place.
fn aside(path: &Path) -> io::Result<PathBuf> {
    let mut random = [0_u8; 12];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let ending: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".{ending}.tmp"));
    Ok(PathBuf::from(aside))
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

    pub fn is_own(found: &std::fs::Metadata) -> bool {
        found.uid() == rustix::process::getuid().as_raw()
    }

    /// Whether nobody else may read it or write in it.
    pub fn is_closed(found: &std::fs::Metadata) -> bool {
        found.mode() & 0o077 == 0
    }

    pub fn is_alone(found: &std::fs::Metadata, _: &Path) -> io::Result<bool> {
        Ok(found.is_file() && found.nlink() == 1 && found.mode() & 0o077 == 0 && is_own(found))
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

    pub fn is_own(_: &std::fs::Metadata) -> bool {
        true
    }

    pub fn is_closed(_: &std::fs::Metadata) -> bool {
        true
    }

    pub fn is_alone(found: &std::fs::Metadata, path: &Path) -> io::Result<bool> {
        Ok(found.is_file() && beneath::links_of(path)?.1 == 1)
    }

    pub fn kept(_: &Path) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_temporary_folder_is_this_persons_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let made = private_temp("althar-test-").unwrap();
        let mode = std::fs::metadata(made.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let path = made.path().to_owned();
        drop(made);
        assert!(!path.exists());
    }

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

    #[test]
    fn one_made_where_there_was_none_is_never_put_in_anothers_place() {
        let folder = tempfile::tempdir().unwrap();
        let own = private_directory(&folder.path().join("a/own")).unwrap();
        let path = own.join("kept.json");
        assert!(is_alone(&path).unwrap().is_none());
        assert!(create_private(&path, b"one").unwrap());
        assert!(!create_private(&path, b"two").unwrap());
        assert_eq!(
            read_private(&path, 16).unwrap().as_deref(),
            Some(b"one".as_slice())
        );
        assert_eq!(is_alone(&path).unwrap(), Some(true));
        assert!(read_alone(&path, 16).unwrap().is_some());
        // By another name too, it isn't this one's alone.
        std::fs::hard_link(&path, own.join("other.json")).unwrap();
        assert_eq!(is_alone(&path).unwrap(), Some(false));
        assert!(read_private(&path, 16).unwrap().is_some());
        assert!(matches!(
            read_alone(&path, 16),
            Err(PrivateFileError::Unsafe)
        ));
        assert_eq!(std::fs::read_dir(&own).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_is_tightened_and_never_a_link_or_the_root() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let folder = tempfile::tempdir().unwrap();
        let own = folder.path().join("own");
        std::fs::create_dir(&own).unwrap();
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_directory(&own).unwrap();
        let mode = std::fs::metadata(&own).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let link = folder.path().join("link");
        symlink(&own, &link).unwrap();
        for not in [link.as_path(), Path::new("/")] {
            assert!(matches!(
                private_directory(not),
                Err(PrivateFileError::Unsafe)
            ));
        }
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
