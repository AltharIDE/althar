//! What a file's trouble is said as: Node's own words, which a model has read many times over
//! (`ENOENT: no such file or directory, open '/a'`).

use std::io;

use super::super::Failed;

/// The system's name for an error, and what it means, as libuv has them.
#[cfg(unix)]
fn named(error: &io::Error) -> Option<(&'static str, &'static str)> {
    use rustix::io::Errno;
    let errno = Errno::from_raw_os_error(error.raw_os_error()?);
    Some(match errno {
        Errno::ACCESS => ("EACCES", "permission denied"),
        Errno::BUSY => ("EBUSY", "resource busy or locked"),
        Errno::DQUOT => ("EDQUOT", "disk quota exceeded"),
        Errno::EXIST => ("EEXIST", "file already exists"),
        Errno::FBIG => ("EFBIG", "file too large"),
        Errno::INVAL => ("EINVAL", "invalid argument"),
        Errno::IO => ("EIO", "i/o error"),
        Errno::ISDIR => ("EISDIR", "illegal operation on a directory"),
        Errno::LOOP => ("ELOOP", "too many symbolic links encountered"),
        Errno::MFILE => ("EMFILE", "too many open files"),
        Errno::NAMETOOLONG => ("ENAMETOOLONG", "name too long"),
        Errno::NFILE => ("ENFILE", "file table overflow"),
        Errno::NODEV => ("ENODEV", "no such device"),
        Errno::NOENT => ("ENOENT", "no such file or directory"),
        Errno::NOSPC => ("ENOSPC", "no space left on device"),
        Errno::NOTDIR => ("ENOTDIR", "not a directory"),
        Errno::NOTEMPTY => ("ENOTEMPTY", "directory not empty"),
        Errno::NXIO => ("ENXIO", "no such device or address"),
        Errno::PERM => ("EPERM", "operation not permitted"),
        Errno::ROFS => ("EROFS", "read-only file system"),
        Errno::SPIPE => ("ESPIPE", "invalid seek"),
        Errno::TXTBSY => ("ETXTBSY", "text file is busy"),
        Errno::XDEV => ("EXDEV", "cross-device link not permitted"),
        _ => return None,
    })
}

#[cfg(windows)]
fn named(error: &io::Error) -> Option<(&'static str, &'static str)> {
    use io::ErrorKind;
    Some(match error.kind() {
        ErrorKind::NotFound => ("ENOENT", "no such file or directory"),
        ErrorKind::PermissionDenied => ("EPERM", "operation not permitted"),
        ErrorKind::AlreadyExists => ("EEXIST", "file already exists"),
        ErrorKind::NotADirectory => ("ENOTDIR", "not a directory"),
        ErrorKind::IsADirectory => ("EISDIR", "illegal operation on a directory"),
        ErrorKind::DirectoryNotEmpty => ("ENOTEMPTY", "directory not empty"),
        ErrorKind::ReadOnlyFilesystem => ("EROFS", "read-only file system"),
        ErrorKind::StorageFull => ("ENOSPC", "no space left on device"),
        ErrorKind::CrossesDevices => ("EXDEV", "cross-device link not permitted"),
        ErrorKind::ResourceBusy => ("EBUSY", "resource busy or locked"),
        _ => return None,
    })
}

/// Says what a call of the system's failed as: `on` is what it was given, as Node writes it.
pub(in crate::native) fn said(error: &io::Error, call: &str, on: &str) -> Failed {
    match named(error) {
        Some((name, means)) => Failed(format!("{name}: {means}, {call}{on}")),
        None => Failed(format!("{error}, {call}{on}")),
    }
}

/// As `said`, of a call on one path.
pub(in crate::native) fn on_path(error: &io::Error, call: &str, path: &str) -> Failed {
    said(error, call, &format!(" '{path}'"))
}
