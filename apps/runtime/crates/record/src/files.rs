//! The database's file: its one canonical path, so the lock beside it is the same file however it was named.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

/// The canonical database: a regular file with one link where it exists, else where it will be made, in its folder's
/// canonical path. Each hard link would name a lock and a WAL of its own, and a dangling link could make the database
/// somewhere else under this path's lock, so both are refused (the TypeScript store's `canonicalDatabase`).
pub(crate) fn canonical_database(filename: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(filename) {
        Ok(canonical) => {
            let file = fs::metadata(&canonical)?;
            if !file.is_file() || links(&canonical)? > 1 {
                return Err(io::Error::other(
                    "The database must be a regular file with one link.",
                ));
            }
            Ok(canonical)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match fs::symlink_metadata(filename) {
                Ok(_) => {
                    return Err(io::Error::other(
                        "The database path does not lead to an existing file.",
                    ));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let name = filename
                .file_name()
                .ok_or_else(|| io::Error::other("The database path names no file."))?;
            Ok(fs::canonicalize(folder_of(filename))?.join(name))
        }
        Err(error) => Err(error),
    }
}

/// The folder a path is in: `.` for a bare name, as Node's `dirname` says.
fn folder_of(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// A path with a suffix on its last part: `<database>.owner`.
pub(crate) fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// A path made absolute without following links, its `.` and `..` worked out by its parts, as Node's `resolve` does.
pub(crate) fn resolve(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut out = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    Ok(out)
}

/// How many links a file has.
#[cfg(unix)]
pub(crate) fn links(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt as _;
    Ok(fs::metadata(path)?.nlink())
}

/// How many links a file has.
#[cfg(windows)]
pub(crate) fn links(path: &Path) -> io::Result<u64> {
    open_links(&File::open(path)?)
}

/// How many links an open file has.
#[cfg(unix)]
pub(crate) fn open_links(file: &File) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt as _;
    Ok(file.metadata()?.nlink())
}

/// How many links an open file has.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn open_links(file: &File) -> io::Result<u64> {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    // SAFETY: the handle is the open file's own, alive for the call, and the structure is plain data SQLite's own
    // Windows code fills the same way.
    unsafe {
        let mut information: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(file.as_raw_handle(), &mut information) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(u64::from(information.nNumberOfLinks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_as_node_does() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(
            resolve(Path::new("a/../b/./c")).unwrap(),
            here.join("b").join("c")
        );
        assert_eq!(
            beside(Path::new("/p/althar.sqlite"), ".owner"),
            PathBuf::from("/p/althar.sqlite.owner")
        );
        assert_eq!(folder_of(Path::new("althar.sqlite")), Path::new("."));
    }

    #[test]
    fn refuses_a_hard_link_and_a_dangling_one() {
        let folder = tempfile::tempdir().unwrap();
        let store = folder.path().join("althar.sqlite");
        fs::write(&store, b"").unwrap();
        assert_eq!(
            canonical_database(&store).unwrap(),
            fs::canonicalize(&store).unwrap()
        );
        fs::hard_link(&store, folder.path().join("again.sqlite")).unwrap();
        assert!(canonical_database(&store).is_err());

        let fresh = folder.path().join("new.sqlite");
        assert_eq!(
            canonical_database(&fresh).unwrap(),
            fs::canonicalize(folder.path()).unwrap().join("new.sqlite")
        );
        #[cfg(unix)]
        {
            let dangling = folder.path().join("dangling.sqlite");
            std::os::unix::fs::symlink(folder.path().join("nowhere.sqlite"), &dangling).unwrap();
            assert!(canonical_database(&dangling).is_err());
        }
    }
}
