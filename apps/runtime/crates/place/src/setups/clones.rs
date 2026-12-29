//! Copies that are clones where the disk can make one (packages/runtime/src/kit/files/clones.ts): APFS on a Mac, Btrfs or
//! XFS on Linux. A clone shares the blocks of what it copies until one side changes them, so it takes no room and is made in
//! moments, however big. Where the disk can't make one, a file is copied byte by byte, or, where only a clone is worth
//! making, nothing is. Nothing is cloned on Windows.
//!
//! Each is made file by file, never over or into what is there: every file and folder is made anew, or the copy fails. All
//! of it waits on the disk.

use std::fs::{File, FileTimes, Metadata, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use althar_agents::processes::{clean_up, remove_fully};
use althar_kit::files::real_path;

/// How a copy was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// As a clone.
    Cloned,
    /// Byte by byte.
    Copied,
}

/// Told to stop, a copy ends at its next file.
pub type Stop = AtomicBool;

/// How long a folder's clone may take before it is stopped, and nothing is cloned.
const CLONING: Duration = Duration::from_secs(2 * 60);
/// Where the probe goes, inside the folder the clone makes, and out again at once.
const PROBE: &str = ".althar-clone";

/// How a file or folder is copied.
#[derive(Clone, Copy)]
struct How<'a> {
    /// Only as a clone: it fails at the first file the disk can't clone.
    clones_only: bool,
    /// As the system's own copy of a folder makes it: its links as they are written, and its times kept. Else a relative link
    /// leads where it led, which it says whole.
    as_it_is: bool,
    stop: &'a Stop,
    until: Option<Instant>,
}

/// A copy that didn't go through, and whether it made anything where it was to go: what it didn't make isn't its to remove.
struct Broken {
    made: bool,
}

/// Copies a file or folder to where nothing is yet, as a clone where the disk can make one. It is cloned first, which fails
/// at its first file where the disk can't, and what that made is taken away before it is copied, as a clone of each file
/// where one can be made after all. None where it can't be copied, or `stop` said so: what it made is taken away.
pub fn clone_or_copy(from: &Path, to: &Path, stop: &Stop) -> Option<Made> {
    let mut how = How {
        clones_only: true,
        as_it_is: false,
        stop,
        until: None,
    };
    for made in [Made::Cloned, Made::Copied] {
        how.clones_only = made == Made::Cloned;
        match copy_new(from, to, how) {
            Ok(()) => return Some(made),
            Err(Broken { made: true }) => remove_fully(to).ok()?,
            Err(Broken { made: false }) => {}
        }
        if stop.load(Ordering::Relaxed) {
            return None;
        }
    }
    None
}

/// Clones a folder to where nothing is yet, only where the disk can: never byte by byte, which for a folder of installed
/// packages takes the room and the time a clone saves. Whether it can is tried first with `probe`, a file on the same disk as
/// the folder, cloned into the new one and taken out again; where it can't, that fails at once. Where it fails, takes too
/// long or is stopped, what it made is taken away, so no half a folder of packages is left for an install to take as
/// installed, and it says so.
pub fn clone_tree(from: &Path, to: &Path, probe: &Path, stop: &Stop) -> bool {
    if std::fs::create_dir(to).is_err() {
        return false;
    }
    let how = How {
        clones_only: true,
        as_it_is: true,
        stop,
        until: Some(Instant::now() + CLONING),
    };
    let cloned = || -> io::Result<()> {
        let there = to.join(PROBE);
        clone_file(probe, &there)?;
        std::fs::remove_file(there)?;
        let looked = std::fs::symlink_metadata(from)?;
        fill(from, to, &looked, how)
    };
    let cloned = cloned().is_ok();
    if !cloned {
        clean_up(to, "a clone of installed packages that didn’t go through");
    }
    cloned
}

/// Copies a file or folder to where nothing is, in folders made for it where there are none.
fn copy_new(from: &Path, to: &Path, how: How<'_>) -> Result<(), Broken> {
    let nothing = |_: io::Error| Broken { made: false };
    let looked = std::fs::symlink_metadata(from).map_err(nothing)?;
    let beside = to.parent().ok_or(Broken { made: false })?;
    std::fs::create_dir_all(beside).map_err(nothing)?;
    if !looked.is_dir() {
        return copied(from, to, &looked, how).map_err(nothing);
    }
    // A folder is never copied into itself.
    let real = |path| real_path(path).map_err(nothing);
    if real(beside)?.starts_with(real(from)?) {
        return Err(Broken { made: false });
    }
    std::fs::create_dir(to).map_err(nothing)?;
    fill(from, to, &looked, how).map_err(|_| Broken { made: true })
}

/// Copies one thing, and all in it, to where nothing is. What isn't a folder is there whole, or not at all.
fn copied(from: &Path, to: &Path, looked: &Metadata, how: How<'_>) -> io::Result<()> {
    let kind = looked.file_type();
    if kind.is_symlink() {
        return link(from, to, how);
    }
    if kind.is_dir() {
        std::fs::create_dir(to)?;
        return fill(from, to, looked, how);
    }
    if !kind.is_file() {
        // A socket or a pipe is of what runs, not of the folder.
        return Err(ErrorKind::Unsupported.into());
    }
    match clone_file(from, to) {
        Err(error) if how.clones_only || error.kind() == ErrorKind::AlreadyExists => {
            return Err(error);
        }
        Err(_) => copy_file(from, to, looked)?,
        Ok(()) => {}
    }
    if how.as_it_is {
        keep_times(to, looked)?;
    }
    Ok(())
}

/// Copies what is in a folder into one made for it, which takes the folder's own mode last, as one nothing may be written in
/// must be filled first.
fn fill(from: &Path, to: &Path, looked: &Metadata, how: How<'_>) -> io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let late = how.until.is_some_and(|until| Instant::now() > until);
        if late || how.stop.load(Ordering::Relaxed) {
            return Err(ErrorKind::TimedOut.into());
        }
        let entry = entry?;
        let (inside, there) = (entry.path(), to.join(entry.file_name()));
        copied(&inside, &there, &entry.metadata()?, how)?;
    }
    if how.as_it_is {
        keep_times(to, looked)?;
    }
    std::fs::set_permissions(to, looked.permissions())
}

#[cfg(unix)]
fn keep_times(to: &Path, looked: &Metadata) -> io::Result<()> {
    let times = FileTimes::new()
        .set_accessed(looked.accessed()?)
        .set_modified(looked.modified()?);
    match File::open(to) {
        Ok(file) => file.set_times(times),
        // One its owner may not read has its times as they are.
        Err(error) if error.kind() == ErrorKind::PermissionDenied => Ok(()),
        Err(error) => Err(error),
    }
}

/// Only a clone keeps its times, and nothing is cloned here.
#[cfg(not(unix))]
fn keep_times(_: &Path, _: &Metadata) -> io::Result<()> {
    Ok(())
}

/// A link again: as it is written, or, where it is relative, to where it leads from where it was.
fn link(from: &Path, to: &Path, how: How<'_>) -> io::Result<()> {
    let written = std::fs::read_link(from)?;
    let leads = if how.as_it_is || written.is_absolute() {
        written
    } else {
        let beside = from.parent().unwrap_or(Path::new(""));
        tidied(&beside.join(written))
    };
    linked(&leads, to)
}

/// A whole path without its `.` and `..`, by its words alone.
fn tidied(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut tidy = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                tidy.pop();
            }
            part => tidy.push(part),
        }
    }
    tidy
}

#[cfg(unix)]
fn linked(leads: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(leads, to)
}

#[cfg(windows)]
fn linked(leads: &Path, to: &Path) -> io::Result<()> {
    let at = to.parent().unwrap_or(Path::new("")).join(leads);
    if at.is_dir() {
        std::os::windows::fs::symlink_dir(leads, to)
    } else {
        std::os::windows::fs::symlink_file(leads, to)
    }
}

/// Copies a file byte by byte to where nothing is, with its mode. It is its owner's alone until it is whole.
fn copy_file(from: &Path, to: &Path, looked: &Metadata) -> io::Result<()> {
    let mut source = File::open(from)?;
    let mut made = new_file(to)?;
    let copied = io::copy(&mut source, &mut made);
    let kept = copied.and_then(|_| made.set_permissions(looked.permissions()));
    unless_kept(kept, made, to)
}

/// Takes a file made just now away again where it isn't whole.
fn unless_kept(kept: io::Result<()>, made: File, to: &Path) -> io::Result<()> {
    if kept.is_err() {
        drop(made);
        std::fs::remove_file(to)?;
    }
    kept
}

fn new_file(to: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(to)
}

/// Clones a file to where nothing is, with its mode; one the disk can't clone leaves nothing there.
#[cfg(target_os = "linux")]
fn clone_file(from: &Path, to: &Path) -> io::Result<()> {
    let source = File::open(from)?;
    let made = new_file(to)?;
    let cloned = rustix::fs::ioctl_ficlone(&made, &source).map_err(io::Error::from);
    let kept = cloned.and_then(|()| made.set_permissions(source.metadata()?.permissions()));
    unless_kept(kept, made, to)
}

/// Clones a file to where nothing is, with its mode; one the disk can't clone leaves nothing there.
#[cfg(target_os = "macos")]
fn clone_file(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, CloneFlags, fclonefileat};
    let source = File::open(from)?;
    fclonefileat(&source, CWD, to, CloneFlags::empty())?;
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn clone_file(_: &Path, _: &Path) -> io::Result<()> {
    Err(ErrorKind::Unsupported.into())
}
