//! The files the git layer reads and writes itself, as Node reads and writes them for the TypeScript: what it says of
//! one that can't be, a file's stamp, and folders kept only for a while.

use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::TempDir;

/// What `String(error)` says of a system call that failed on a path in Node: `Error: ENOENT: no such file or directory,
/// stat '/x'`.
pub fn node_says(error: &io::Error, call: &str, path: &str) -> String {
    let (code, words) = match error.kind() {
        io::ErrorKind::NotFound => ("ENOENT", "no such file or directory"),
        // A Unix system's `EPERM`; and Windows' one refusal, which libuv says so.
        io::ErrorKind::PermissionDenied if cfg!(windows) || error.raw_os_error() == Some(1) => {
            ("EPERM", "operation not permitted")
        }
        io::ErrorKind::PermissionDenied => ("EACCES", "permission denied"),
        io::ErrorKind::AlreadyExists => ("EEXIST", "file already exists"),
        io::ErrorKind::NotADirectory => ("ENOTDIR", "not a directory"),
        io::ErrorKind::IsADirectory => ("EISDIR", "illegal operation on a directory"),
        io::ErrorKind::DirectoryNotEmpty => ("ENOTEMPTY", "directory not empty"),
        io::ErrorKind::StorageFull => ("ENOSPC", "no space left on device"),
        io::ErrorKind::ReadOnlyFilesystem => ("EROFS", "read-only file system"),
        io::ErrorKind::ResourceBusy => ("EBUSY", "resource busy or locked"),
        io::ErrorKind::FileTooLarge => ("EFBIG", "file too large"),
        io::ErrorKind::InvalidFilename => ("ENAMETOOLONG", "name too long"),
        _ => return format!("Error: {error}, {call} {path}"),
    };
    format!("Error: {code}: {words}, {call} {path}")
}

/// A path as `node_says` names it.
pub fn quoted(path: &Path) -> String {
    format!("'{}'", path.display())
}

/// A file's text, what isn't UTF-8 in it as the replacement character; none where it can't be read.
pub(crate) fn text_of(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What a file is now, by which file it is, its size and when it was written: any new file renamed over it, and any
/// write to it, changes it. `-` where there is none.
pub(crate) fn stamp_of(path: &Path) -> String {
    stamp(path).unwrap_or_else(|| "-".to_owned())
}

/// A file's stamp; none where there is none.
pub(crate) fn stamp(path: &Path) -> Option<String> {
    let found = fs::metadata(path).ok()?;
    let (which, written) = identity(path, &found)?;
    Some(format!("{which}:{}:{written}", found.len()))
}

#[cfg(unix)]
fn identity(_: &Path, found: &Metadata) -> Option<(u64, i128)> {
    use std::os::unix::fs::MetadataExt as _;
    let written = i128::from(found.mtime()) * 1_000_000_000 + i128::from(found.mtime_nsec());
    Some((found.ino(), written))
}

/// The file's index on its volume, as Node's `ino` is on Windows, and when it was written, in the 100 ns NTFS keeps.
#[cfg(windows)]
#[allow(unsafe_code)]
fn identity(path: &Path, found: &Metadata) -> Option<(u64, u64)> {
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, GetFileInformationByHandle,
    };
    // Its attributes alone, which no one holding the file refuses; a folder opens only with this flag.
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .ok()?;
    // SAFETY: an all-zero BY_HANDLE_FILE_INFORMATION is a valid value of it, filled in below.
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open for the whole call, and `information` lives across it.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut information) } == 0 {
        return None;
    }
    let which =
        (u64::from(information.nFileIndexHigh) << 32) | u64::from(information.nFileIndexLow);
    Some((which, found.last_write_time()))
}

/// A file opened to set its times alone, which a file nobody may write still allows its owner.
fn for_times(path: &Path) -> io::Result<fs::File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::Storage::FileSystem::FILE_WRITE_ATTRIBUTES;
        fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .open(path)
    }
    #[cfg(not(windows))]
    fs::File::open(path)
}

/// Copies a file with its own time, a millisecond before it: a moment earlier only has git read a few more files again,
/// where a later one would have it miss an edit. Nothing where the file isn't there. What Node would say otherwise.
pub(crate) fn copy_with_time(file: &Path, copy: &Path) -> Result<(), String> {
    let kept = |done: io::Result<()>, call: &str, paths: String| match done {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(node_says(&error, call, &paths))
        }
        done => Ok(done.is_ok()),
    };
    let mut written = None;
    let looked = fs::metadata(file)
        .and_then(|found| found.modified())
        .map(|at| written = Some(at));
    kept(looked, "stat", quoted(file))?;
    let Some(written) = written else {
        return Ok(());
    };
    let both = format!("{} -> {}", quoted(file), quoted(copy));
    if !kept(fs::copy(file, copy).map(drop), "copyfile", both)? {
        return Ok(());
    }
    let millisecond = Duration::from_millis(1);
    let past = written
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(Duration::ZERO, |since| {
            Duration::from_nanos(u64::from(since.subsec_nanos()) % 1_000_000)
        });
    let millisecond_before = written - past - millisecond;
    let times = fs::FileTimes::new()
        .set_accessed(millisecond_before)
        .set_modified(millisecond_before);
    kept(
        for_times(copy).and_then(|file| file.set_times(times)),
        "utime",
        quoted(copy),
    )?;
    Ok(())
}

/// A folder of its own for files kept only while something is read, removed when it goes: with `clean`, tried a few
/// times over, or as it is dropped, where what it was for was cut short.
pub(crate) struct Aside(TempDir);

impl Aside {
    /// A new folder in `within`, its name `start` and a few letters.
    pub(crate) fn new(within: &Path, start: &str) -> Result<Self, String> {
        tempfile::Builder::new()
            .prefix(start)
            .rand_bytes(6)
            .tempdir_in(within)
            .map(Self)
            .map_err(|error| {
                let named = format!("{start}XXXXXX");
                node_says(&error, "mkdtemp", &quoted(&within.join(named)))
            })
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    /// Removes it, `what` saying what it was for.
    pub(crate) async fn clean(self, what: &str) {
        clean_up(self.path().to_owned(), what).await;
        // Nothing is left to remove as it is dropped, or what was logged is left where it is.
        let _ = self.0.keep();
    }
}

/// A folder being made, or a file, which goes where its making is cut short: as this is dropped, unless it was `done`
/// with.
pub struct Making(Option<PathBuf>);

impl Making {
    /// One at `folder`, made or about to be, that nothing else has the name of.
    pub fn new(folder: &Path) -> Self {
        Self(Some(folder.to_owned()))
    }

    /// The folder is made, or was removed: nothing is left to do.
    pub fn done(mut self) {
        self.0 = None;
    }
}

impl Drop for Making {
    /// It is removed before what cut it short goes on, as a scope that closes waits for its work to end. What wrote in it
    /// is told to stop by then, and may be a moment at it still.
    fn drop(&mut self) {
        let Some(folder) = self.0.take() else { return };
        for tried in 1.. {
            let Err(error) = remove(&folder) else { return };
            if tried > AGAIN || !is_held(&error) {
                let reason = error.to_string();
                tracing::warn!(
                    reason,
                    "Could not remove {}, which was never finished; it is left there",
                    folder.display()
                );
                return;
            }
            std::thread::sleep(Duration::from_millis(20) * tried);
        }
    }
}

/// How many times more a removal is tried where the system says a path is busy, 100 ms longer each time: a folder can be
/// held a moment after the process that ran in it has gone.
const AGAIN: u32 = 5;

/// Removes what was there only for a while, `what` saying what it was for (provider-adapters' `cleanUp`). It never
/// fails: one that stays is logged as a warning and left, and the work it followed stands.
pub async fn clean_up(path: PathBuf, what: &str) {
    for tried in 1.. {
        let folder = path.clone();
        let removed = tokio::task::spawn_blocking(move || remove(&folder))
            .await
            .unwrap_or_else(|gone| Err(io::Error::other(gone)));
        let Err(error) = removed else { return };
        if tried > AGAIN || !is_held(&error) {
            let reason = error.to_string();
            tracing::warn!(
                reason,
                "Could not remove {}, {what}; it is left there",
                path.display()
            );
            return;
        }
        // The computer's own time, as Node waits: what holds the folder doesn't go by a clock moved by hand.
        tokio::time::sleep(Duration::from_millis(100) * tried).await;
    }
}

/// Removes a file, a link (never what it points at) or a folder with all in it; nothing there is removed already.
fn remove(path: &Path) -> io::Result<()> {
    let removed = match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) => Err(error),
    };
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Whether a removal failed as the path is held for now, or not yet empty.
fn is_held(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ResourceBusy
            | io::ErrorKind::DirectoryNotEmpty
            | io::ErrorKind::PermissionDenied
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_failed_as_node_does() {
        let folder = tempfile::tempdir().expect("a folder");
        let nowhere = folder.path().join("nowhere");
        let error = fs::metadata(&nowhere).expect_err("nothing there");
        assert_eq!(
            node_says(&error, "stat", &quoted(&nowhere)),
            format!(
                "Error: ENOENT: no such file or directory, stat '{}'",
                nowhere.display()
            )
        );
    }

    #[test]
    fn copies_a_file_as_if_written_a_millisecond_before_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let (file, copy) = (folder.path().join("one"), folder.path().join("two"));
        fs::write(&file, "one").expect("a file");
        let at = std::time::UNIX_EPOCH + Duration::new(1_700_000_000, 2_345_600);
        fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|file| file.set_modified(at))
            .expect("its time set");
        // One nobody may write is copied, and its copy timed, all the same.
        let mut readable = fs::metadata(&file).expect("the file").permissions();
        readable.set_readonly(true);
        fs::set_permissions(&file, readable).expect("read only");
        copy_with_time(&file, &copy).expect("a copy");
        assert_eq!(
            fs::metadata(&copy).and_then(|found| found.modified()).ok(),
            Some(std::time::UNIX_EPOCH + Duration::from_millis(1_700_000_000_001))
        );
        copy_with_time(&folder.path().join("none"), &folder.path().join("three"))
            .expect("nothing to copy is nothing wrong");
        assert!(!folder.path().join("three").exists());
    }

    #[test]
    fn stamps_a_file_by_which_it_is_its_size_and_when_it_was_written() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("one");
        assert_eq!(stamp_of(&file), "-");
        fs::write(&file, "one").expect("a file");
        let first = stamp_of(&file);
        assert_eq!(stamp_of(&file), first);
        fs::write(folder.path().join("two"), "two").expect("another");
        fs::rename(folder.path().join("two"), &file).expect("renamed over it");
        assert_ne!(stamp_of(&file), first);
    }
}
