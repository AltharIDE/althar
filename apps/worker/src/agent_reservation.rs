//! Which runs are going on this login, for each worker process here to tell its own from another's.
//!
//! Each run holds a record of its own while its process serves it, `althar-worker-runs/<run>` in the login's private
//! runtime folder, locked by that process: many runs go at once, a home's beside another home's. A record nobody locks
//! is a run whose process ended, and whose units ended with it (their guardians' input closed). The sweep at start
//! (cleanup.rs) keeps what a locked record's run made.
//!
//! An older release kept one reservation for the whole login (`althar-worker-agent.lock`, with the run it last
//! reserved in `althar-worker-agent.run`): one run at a time. Each run here holds that lock shared, so an older worker
//! process beside this one neither starts a run nor sweeps meanwhile; and one of its runs going on keeps its folders.

use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use rustix::{
    fs::{FlockOperation, Mode, OFlags, flock, open},
    io::Errno,
    process::geteuid,
};
use tokio::{process::Command, time::timeout};

use crate::{
    project::{cgroup_empty, cgroup_path},
    valid_id,
};

const LOCK: &str = "althar-worker-agent.lock";
const RECORD: &str = "althar-worker-agent.run";
const RUNS: &str = "althar-worker-runs";

fn runtime() -> PathBuf {
    PathBuf::from(format!("/run/user/{}", geteuid().as_raw()))
}

fn private(metadata: &fs::Metadata) -> bool {
    metadata.uid() == geteuid().as_raw() && metadata.permissions().mode() & 0o077 == 0
}

fn checked(file: &File) -> io::Result<()> {
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || !private(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The worker reservation files must be private",
        ));
    }
    Ok(())
}

fn private_folder(directory: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(directory)?;
    if !metadata.is_dir() || !private(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The worker needs its private systemd user runtime directory",
        ));
    }
    Ok(())
}

fn open_private(path: &Path, create: bool) -> io::Result<File> {
    let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = open(
        path,
        if create {
            flags | OFlags::CREATE
        } else {
            flags
        },
        Mode::RUSR | Mode::WUSR,
    )?;
    let file = File::from(fd);
    checked(&file)?;
    Ok(file)
}

/// Locks `file` as asked without waiting: false where another holds it so that this can't.
fn try_lock(file: &File, operation: FlockOperation) -> io::Result<bool> {
    match flock(file, operation) {
        Ok(()) => Ok(true),
        Err(Errno::WOULDBLOCK) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// The folder of the runs' records, made where it isn't yet.
fn runs(directory: &Path) -> io::Result<PathBuf> {
    private_folder(directory)?;
    let folder = directory.join(RUNS);
    match fs::create_dir(&folder) {
        Ok(()) => fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    private_folder(&folder)?;
    Ok(folder)
}

/// A run's hold on this login, kept while its process serves it, through its home's stream ending where it is kept: and
/// on its task's own folder, where it has one (`hold`).
pub(crate) struct Reservation {
    _record: File,
    _shared: File,
    _folder: Option<File>,
}

impl Reservation {
    /// Holds its task's folder as long as the run: no other run opens it meanwhile, nor does its home let it go.
    pub(crate) fn hold(&mut self, folder: File) {
        self._folder = Some(folder);
    }
}

/// Holds a task's own folder (cleanup.rs), locked: none where another run, or a letting go, holds it now. A folder that
/// isn't there says so, as `NotFound`.
pub(crate) fn hold_folder(path: &Path) -> io::Result<Option<File>> {
    let folder = File::from(open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    Ok(try_lock(&folder, FlockOperation::NonBlockingLockExclusive)?.then_some(folder))
}

fn reserve_in(directory: &Path, run_id: &str) -> io::Result<Reservation> {
    if !valid_id(run_id, "war_") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid worker reservation",
        ));
    }
    let shared = open_private(&directory.join(LOCK), true)?;
    if !try_lock(&shared, FlockOperation::NonBlockingLockShared)? {
        // An older worker process on this login is at work, or sweeping: it runs one run at a time, and holds the
        // login meanwhile.
        return Err(io::Error::new(
            io::ErrorKind::ResourceBusy,
            "An older Althar worker on this account is at work. Update it, or wait for it to finish.",
        ));
    }
    let record = open_private(&runs(directory)?.join(run_id), true)?;
    if !try_lock(&record, FlockOperation::NonBlockingLockExclusive)? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "This run is already reserved",
        ));
    }
    Ok(Reservation {
        _record: record,
        _shared: shared,
        _folder: None,
    })
}

/// Holds this login for a run: beside any others going, of this process or another's.
pub(crate) fn reserve(run_id: &str) -> io::Result<Reservation> {
    reserve_in(&runtime(), run_id)
}

/// Forgets a run's record, once its end is recorded and nothing it made is kept.
pub(crate) fn release(run_id: &str) {
    if valid_id(run_id, "war_") {
        let _ = fs::remove_file(runtime().join(RUNS).join(run_id));
    }
}

/// Whether a run is going on this login in another process: its record is locked, or it is the run an older worker
/// process reserved last and holds the login for.
fn live_in(directory: &Path, run_id: &str, legacy: Option<&str>) -> bool {
    if legacy == Some(run_id) {
        return true;
    }
    let path = directory.join(RUNS).join(run_id);
    match open_private(&path, false) {
        Ok(record) => match try_lock(&record, FlockOperation::NonBlockingLockExclusive) {
            // Nobody holds it: its process ended, and its units with it. Its record goes; what it made is the sweep's.
            Ok(true) => {
                let _ = fs::remove_file(&path);
                false
            }
            Ok(false) => true,
            // Unsure, keep it.
            Err(_) => true,
        },
        Err(error) => error.kind() != io::ErrorKind::NotFound,
    }
}

pub(crate) fn agent_service(run_id: &str) -> String {
    format!("althar-agent-{run_id}.service")
}

async fn previous_stopped(run_id: &str) -> io::Result<bool> {
    let unit = agent_service(run_id);
    let inspected = timeout(
        Duration::from_secs(3),
        Command::new("/usr/bin/systemctl")
            .args([
                "--user",
                "show",
                "--property=ActiveState",
                "--property=LoadState",
                "--property=ControlGroup",
                &unit,
            ])
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    let output = std::str::from_utf8(&inspected.stdout).map_err(io::Error::other)?;
    let property = |prefix| output.lines().find_map(|line| line.strip_prefix(prefix));
    let inactive = matches!(property("ActiveState="), Some("inactive" | "failed"));
    let empty = match property("ControlGroup=") {
        Some(group) if !group.is_empty() => cgroup_empty(&cgroup_path(&unit, group.as_bytes())?),
        _ => inactive,
    };
    Ok(inactive
        && empty
        && (inspected.status.success() || property("LoadState=") == Some("not-found")))
}

/// The run an older worker process reserved last on this login, where its unit may still be going.
async fn legacy_live(directory: &Path) -> io::Result<Option<String>> {
    let fd = match open(
        directory.join(RECORD),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => file,
        Err(Errno::NOENT) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let file = File::from(fd);
    checked(&file)?;
    let mut record = String::new();
    file.take(37).read_to_string(&mut record)?;
    if !valid_id(&record, "war_") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The last worker reservation could not be verified",
        ));
    }
    Ok(match previous_stopped(&record).await {
        Ok(true) => None,
        _ => Some(record),
    })
}

/// For sweeping what runs left (cleanup.rs): whether a run is going in another process on this login, asked as each
/// folder is looked at, so a run that starts meanwhile, its record made before its folders, is kept. None where it
/// can't be told: then nothing is swept.
pub(crate) async fn others_live() -> Option<Box<dyn Fn(&str) -> bool>> {
    let directory = runtime();
    match fs::symlink_metadata(&directory) {
        // No user runtime directory: no run can be going on this login.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(Box::new(|_| false)),
        Err(_) => return None,
        Ok(_) => {}
    }
    let legacy = legacy_live(&directory).await.ok()?;
    Some(Box::new(move |run| {
        live_in(&directory, run, legacy.as_deref())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Waits, up to five seconds, for what a drop let go to be free. A test beside this one that forks a command holds a
    /// copy of every open file until the child execs, a record's and the login's lock too, so a lock can outlive its drop
    /// by a moment.
    fn eventually(free: impl Fn() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !free() {
            assert!(
                std::time::Instant::now() < deadline,
                "still held after it was dropped"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn runs_go_side_by_side_and_each_is_told_live_while_held() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700))?;
        let first = format!("war_{}", "1".repeat(32));
        let second = format!("war_{}", "2".repeat(32));
        let one = reserve_in(directory.path(), &first)?;
        let two = reserve_in(directory.path(), &second)?;
        // The same run twice is one run, not two.
        assert_eq!(
            reserve_in(directory.path(), &first)
                .err()
                .map(|error| error.kind()),
            Some(io::ErrorKind::AlreadyExists)
        );
        assert!(live_in(directory.path(), &first, None));
        assert!(live_in(directory.path(), &second, None));
        drop(one);
        // Its process let it go: not live, and its record is gone.
        eventually(|| !live_in(directory.path(), &first, None));
        assert!(!directory.path().join(RUNS).join(&first).exists());
        assert!(live_in(directory.path(), &second, None));
        // An older worker's run it holds the login for stays live, and that worker holding the login stops a start.
        assert!(live_in(directory.path(), &first, Some(&first)));
        drop(two);
        let older = open_private(&directory.path().join(LOCK), true)?;
        eventually(|| try_lock(&older, FlockOperation::NonBlockingLockExclusive).unwrap_or(false));
        assert_eq!(
            reserve_in(directory.path(), &second)
                .err()
                .map(|error| error.kind()),
            Some(io::ErrorKind::ResourceBusy)
        );
        Ok(())
    }
}
