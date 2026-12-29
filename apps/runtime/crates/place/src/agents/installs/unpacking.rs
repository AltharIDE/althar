//! Unpacking a download, and finding what it is for in it. Nothing in it is trusted to say where it goes.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_agents::system::Variables;
use althar_kit::machine::spawner::{Command, Spawner, Stopper};
use sha2::{Digest as _, Sha256};
use zip::ZipArchive;
use zip::result::ZipError;

use super::fetching::hex;

/// The bsdtar this computer has. On Windows its own, by its path, as Git's GNU tar may come first on the PATH, which takes
/// neither a zip nor a drive (C:) in a path.
fn tar_here(env: &Variables) -> OsString {
    if cfg!(windows) {
        let root = env.get("SystemRoot").unwrap_or("C:\\Windows");
        return Path::new(root).join("System32").join("tar.exe").into();
    }
    "tar".into()
}

/// Stops a program whose end nobody waits for any more.
struct StopsUnheard(Option<Stopper>);

impl Drop for StopsUnheard {
    fn drop(&mut self) {
        if let Some(stopper) = self.0.take() {
            stopper.stop();
        }
    }
}

/// Runs a program to its end within `bound`, in the environment Althar runs in; what went wrong, where it did.
pub(super) async fn run(
    program: OsString,
    args: Vec<OsString>,
    env: &Variables,
    bound: Duration,
    spawner: &dyn Spawner,
) -> Result<(), String> {
    let mut command = Command::new(&program).args(args);
    command.env = env
        .iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    command.detached = true;
    // The person waits for it.
    command.first = true;
    let started = spawner.start(command);
    let mut unheard = StopsUnheard(Some(started.stopper()));
    let program = program.to_string_lossy();
    let Ok(ended) = tokio::time::timeout(bound, started.ended()).await else {
        return Err(format!("{program} took too long"));
    };
    unheard.0 = None;
    if let Some(error) = ended.error {
        return Err(error.message);
    }
    if ended.code == Some(0) && !ended.over {
        return Ok(());
    }
    let how = match (ended.code, ended.signal) {
        (Some(code), _) => format!("ended with {code}"),
        (None, signal) => format!("was ended by {}", signal.unwrap_or_default()),
    };
    Err(format!("{program} {how}\n{}", ended.stderr))
}

/// Unpacks an archive tar takes into `folder`; `flags` say how.
pub(super) async fn untar(
    archive: &Path,
    folder: &Path,
    flags: &str,
    bound: Duration,
    env: &Variables,
    spawner: &dyn Spawner,
) -> Result<(), String> {
    let args = vec![flags.into(), archive.into(), "-C".into(), folder.into()];
    run(tar_here(env), args, env, bound, spawner).await
}

/// Unpacks a zip into `folder`, a file at a time as it is read, so a large one is never whole in memory: only the files it is
/// expected to hold, each at its top, and nothing else (no folder, no link, no other name). Gives the sha256 of each as it
/// was written.
pub(super) fn unzip_into(
    archive: &Path,
    folder: &Path,
    expected: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, String> {
    let said = |error: ZipError| error.to_string();
    let file = File::open(archive).map_err(|error| error.to_string())?;
    let mut zip = match ZipArchive::new(file) {
        Ok(zip) => zip,
        // Not a zip at all: it holds none of the files.
        Err(ZipError::InvalidArchive(_)) => return Ok(BTreeMap::new()),
        Err(error) => return Err(said(error)),
    };
    let mut held = BTreeMap::new();
    let mut piece = vec![0; 1 << 20];
    for at in 0..zip.len() {
        let mut entry = zip.by_index(at).map_err(said)?;
        let name = entry.name().map_err(said)?.into_owned();
        if !expected.contains_key(&name) || !entry.is_file() {
            return Err(format!("It holds {name}, which it shouldn't."));
        }
        let mut options = OpenOptions::new();
        // Never over what is there: the folder is new, so a name twice in it is no zip of ours.
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o700);
        let mut unpack = || -> std::io::Result<String> {
            let mut file = options.open(folder.join(&name))?;
            let mut sum = Sha256::new();
            loop {
                let read = entry.read(&mut piece)?;
                let Some(piece) = piece.get(..read).filter(|piece| !piece.is_empty()) else {
                    return Ok(hex(&sum.finalize()));
                };
                sum.update(piece);
                file.write_all(piece)?;
            }
        };
        let sum = unpack().map_err(|error| error.to_string())?;
        held.insert(name, sum);
    }
    Ok(held)
}

/// The first file named `name` under `folder`, a level or two down, as archives nest it. Never by a link: a link in the
/// archive could point at a file the digest never covered, so neither a linked file nor a linked folder counts.
pub(super) fn find_in(folder: &Path, name: &str, depth: u8) -> std::io::Result<Option<PathBuf>> {
    let mut entries = std::fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        // Of the entry itself, never what it points at.
        let kind = entry.file_type()?;
        if kind.is_file() && entry.file_name() == name {
            return Ok(Some(entry.path()));
        }
        if kind.is_dir() && depth > 0 {
            let found = find_in(&entry.path(), name, depth - 1)?;
            if found.is_some() {
                return Ok(found);
            }
        }
    }
    Ok(None)
}

/// Whether there is a file there, and no link to one.
pub(super) fn is_own_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_file())
}

/// Lets a program be run.
pub(super) fn make_runnable(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(windows)]
    let _ = path;
    Ok(())
}
