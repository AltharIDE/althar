//! A small file Althar keeps of its own, a store's or the person's preferences, read and written so that nothing in it is
//! lost: a write is whole or not at all, however it ends, the power gone among them, and what doesn't read is put beside it
//! before anything is written where it was.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How often a file another program holds is tried, and how long apart: what looks for viruses, or a search's index, has one
/// open for a moment on Windows, which keeps it from being read or replaced.
const TRIES: u32 = 5;
const APART: Duration = Duration::from_millis(40);

/// Tries again what the system refuses for now; one that isn't there is answered at once.
fn patiently<T>(mut tried: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..TRIES {
        match tried() {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied || held(&error) => {
                thread::sleep(APART);
            }
            done => return done,
        }
    }
    tried()
}

/// Whether another program has the file (Windows' sharing and lock violations).
fn held(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))
}

/// What the file holds; none where there is none. An error is a file that is there and can't be read now, which must never be
/// taken for none.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match patiently(|| fs::read(path)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes the file whole, only its owner's: to one beside it, whose bytes are on the disk before it takes the name. Without
/// that, the power gone, the name can be of an empty file.
pub fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let beside = beside(path, &format!("{}.writing", uuid::Uuid::new_v4()));
    let written =
        write_new(&beside, contents).and_then(|()| patiently(|| fs::rename(&beside, path)));
    if written.is_err() {
        let _ = fs::remove_file(&beside);
    }
    written
}

/// Puts a file that doesn't read beside where it was, for the person or whoever helps them to look into: where it went.
pub fn put_aside(path: &Path) -> io::Result<PathBuf> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let aside = beside(path, &format!("damaged-{}", now.as_millis()));
    patiently(|| fs::rename(path, &aside)).map(|()| aside)
}

fn beside(path: &Path, more: &str) -> PathBuf {
    let mut name = path.file_name().map(OsString::from).unwrap_or_default();
    name.push(".");
    name.push(more);
    path.with_file_name(name)
}

/// A file made new, only its owner's, its bytes on the disk before it is closed.
pub(crate) fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_whole_and_leaves_nothing_beside() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("kept.json");
        assert_eq!(read(&path).unwrap(), None);
        write(&path, b"one").unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(read(&path).unwrap().as_deref(), Some(&b"two"[..]));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        // One that can't take the name leaves nothing of itself: a folder is there.
        let taken = folder.path().join("taken");
        fs::create_dir_all(taken.join("full")).unwrap();
        assert!(write(&taken, b"three").is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[test]
    fn puts_what_doesnt_read_beside_as_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("kept.json");
        fs::write(&path, "{half").unwrap();
        let aside = put_aside(&path).unwrap();
        assert_eq!(read(&path).unwrap(), None);
        assert_eq!(fs::read_to_string(aside).unwrap(), "{half");
    }

    #[test]
    fn says_one_that_cant_be_read_apart_from_none() {
        let folder = tempfile::tempdir().unwrap();
        assert!(read(folder.path()).is_err());
    }
}
