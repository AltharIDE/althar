//! The lock of an installation, or of a setup, held by one process at a time. `flock` takes it and becomes the release's Node
//! with it, as the launcher and the units have it; but Node lets nothing it was given but its own streams go on to the program
//! it becomes, so this takes it again, for as long as it runs.

#[cfg(target_os = "linux")]
use std::fs::File;
use std::io;
use std::path::Path;

/// Whether this process was started with the lock in its hands.
#[cfg(target_os = "linux")]
fn has_it(lock: &File) -> io::Result<bool> {
    use std::os::fd::AsRawFd as _;
    use std::os::unix::fs::MetadataExt as _;

    let found = lock.metadata()?;
    for entry in std::fs::read_dir("/proc/self/fd")? {
        let entry = entry?;
        if entry.file_name().to_string_lossy() == lock.as_raw_fd().to_string() {
            continue;
        }
        // One may have closed since it was listed.
        let other = std::fs::metadata(entry.path());
        if other.is_ok_and(|other| (other.dev(), other.ino()) == (found.dev(), found.ino())) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Holds a lock until this process ends, waiting for another to let go of it where it is to `wait`: false where another has it.
#[cfg(target_os = "linux")]
pub fn hold(path: &Path, wait: bool) -> io::Result<bool> {
    use rustix::fs::{FlockOperation, OFlags, flock};
    use std::os::unix::fs::OpenOptionsExt as _;

    let mut options = File::options();
    let options = options.read(true).write(true).create(true).truncate(false);
    let lock = options
        .mode(0o600)
        .custom_flags(OFlags::NOFOLLOW.bits() as i32)
        .open(path)?;
    if has_it(&lock)? {
        return Ok(true);
    }
    let how = match wait {
        true => FlockOperation::LockExclusive,
        false => FlockOperation::NonBlockingLockExclusive,
    };
    match flock(&lock, how) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    // Let go of as the process ends, and never before.
    std::mem::forget(lock);
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
pub fn hold(_: &Path, _: bool) -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn one_process_holds_it_at_a_time_and_one_given_it_has_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lock");
        let held = File::create(&path).unwrap();
        // As another process would have it: only what this one was given counts as its own.
        let mut other = std::process::Command::new("flock")
            .args(["--exclusive", "--no-fork"])
            .arg(&path)
            .args(["sh", "-c", "echo held; read -r _"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = [0; 5];
        io::Read::read_exact(other.stdout.as_mut().unwrap(), &mut said).unwrap();
        assert!(hold(&path, false).unwrap(), "given it as it started");
        drop(held);
        assert!(!hold(&path, false).unwrap(), "another has it");
        drop(other.stdin.take());
        other.wait().unwrap();
        assert!(hold(&path, true).unwrap());
        assert!(hold(&path, true).unwrap(), "its own already");
    }
}
