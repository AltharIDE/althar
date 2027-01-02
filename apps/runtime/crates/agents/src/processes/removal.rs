//! Removing files and folders (`removal.ts`; ARCHITECTURE.md, Failures and diagnostics). A folder can still be held a
//! moment after the process that ran in it has gone: Windows keeps one busy while the process's tree goes, or a scanner
//! reads what was just written. So each removal is tried again over a second and a half or so.
//!
//! Removing what was there only for a while, after the work it was for, is best effort (`clean_up`): it never fails, and
//! one that stays is logged and left. A removal that is the work itself says when it couldn't (`remove_fully`). Both
//! block their thread while they wait: call them on one that may.

use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;

/// How often it is tried again where the system says the path is busy or not yet empty, 100 ms longer each time.
const AGAIN: u32 = 5;
const LONGER: Duration = Duration::from_millis(100);

/// Something of what was removed is still there.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Could not remove {path}: {reason}")]
pub struct RemoveFailed {
    /// What was removed.
    pub path: String,
    /// What the system said.
    pub reason: String,
}

/// Removes a file, a link (never what it points at) or a folder with all in it; nothing there is removed already. Fails
/// where any of it stays.
pub fn remove_fully(path: &Path) -> Result<(), RemoveFailed> {
    let mut tried = 0;
    loop {
        match removed(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) if tried < AGAIN && busy(&error) => {
                tried += 1;
                std::thread::sleep(LONGER * tried);
            }
            Err(error) => {
                return Err(RemoveFailed {
                    path: path.to_string_lossy().into_owned(),
                    reason: error.to_string(),
                });
            }
        }
    }
}

fn removed(path: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Whether the system may let it go in a moment, as Node takes it (`EBUSY`, `ENOTEMPTY`, `EPERM`, `EMFILE`, `ENFILE`).
fn busy(error: &io::Error) -> bool {
    let held = matches!(
        error.kind(),
        ErrorKind::ResourceBusy | ErrorKind::DirectoryNotEmpty
    );
    // Unix's EPERM, ENFILE and EMFILE; Windows' ERROR_ACCESS_DENIED and ERROR_SHARING_VIOLATION.
    let numbers: &[i32] = if cfg!(windows) {
        &[5, 32]
    } else {
        &[1, 23, 24]
    };
    held || error
        .raw_os_error()
        .is_some_and(|raw| numbers.contains(&raw))
}

/// Removes what was there only for a while, `what` saying what it was for. It never fails: one that stays is logged as a
/// warning and left, and the work it followed stands.
pub fn clean_up(path: &Path, what: &str) {
    if let Err(failed) = remove_fully(path) {
        tracing::warn!(
            reason = failed.reason,
            "Could not remove {}, {what}; it is left there",
            failed.path
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_a_folder_a_file_a_link_and_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let kept = folder.path().join("kept");
        std::fs::create_dir_all(kept.join("a/b")).unwrap();
        std::fs::write(kept.join("a/b/c"), "x").unwrap();
        #[cfg(unix)]
        {
            let link = folder.path().join("link");
            std::os::unix::fs::symlink(&kept, &link).unwrap();
            assert_eq!(remove_fully(&link), Ok(()));
            assert!(kept.join("a/b/c").exists());
        }
        assert_eq!(remove_fully(&kept.join("a/b/c")), Ok(()));
        assert_eq!(remove_fully(&kept), Ok(()));
        assert!(!kept.exists());
        assert_eq!(remove_fully(&kept), Ok(()));
    }

    #[test]
    fn says_what_stayed() {
        // A name no system takes.
        let failed = remove_fully(Path::new("a\0b")).unwrap_err();
        assert_eq!(failed.path, "a\0b");
        clean_up(Path::new("a\0b"), "a test's own");
    }
}
