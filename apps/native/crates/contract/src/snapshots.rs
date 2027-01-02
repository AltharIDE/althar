//! A task's files copied from its worker to a folder of this computer, as `packages/transport-node`'s `workerSnapshot.ts`
//! installs them: each repository a Git bundle read in chunks, checked against what the workspace said of it, and laid out
//! as a worktree of its own with what was staged staged. What the workspace says is a stranger's: its names make the
//! folders here, so each is held to the contract's shape first. A copy that fails leaves nothing.
//!
//! Blocking, on the thread that asks. How Git is run, and what calls it off, are the program's ([`Installs`]): the app's
//! shell, and `althar` on the command line.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::digest::{Context, SHA256};
use ring::rand::{SecureRandom as _, SystemRandom};

use crate::{ReadWorkerSnapshotChunkPayload, WorkerSnapshot, WorkerSnapshotChunk};

pub const SNAPSHOT_REF: &str = "refs/althar/worker-snapshot";
pub const INDEX_REF: &str = "refs/althar/worker-index";
/// The most one repository's bundle holds, all of them together, and a chunk (the contract's `workerSnapshot`).
pub const MAX_BYTES: i64 = 128 * 1024 * 1024;
const MAX_SET_BYTES: i64 = 256 * 1024 * 1024;
const MAX_CHUNK: usize = 128 * 1024;
const MAX_REPOSITORIES: usize = 8;

pub const INVALID: &str = "The workspace supplied an invalid folder snapshot.";
pub const INCOMPLETE: &str = "The workspace returned an incomplete folder chunk.";

/// A repository's folder in the copy: the prefix makes its name safe as a Windows folder too.
pub fn worker_copy_folder(name: &str) -> String {
    format!("repo-{}", name.trim_end_matches('.'))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_hex(text: &str, lengths: &[usize]) -> bool {
    lengths.contains(&text.len())
        && (text.bytes()).all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_id(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .is_some_and(|hex| is_hex(hex, &[32]))
}

/// A repository's name: 64 letters, digits, dots, lines and underscores at most, starting with a letter or a digit.
fn is_name(name: &str) -> bool {
    let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    (1..=64).contains(&name.len())
        && name.bytes().next().is_some_and(plain)
        && (name.bytes()).all(|byte| plain(byte) || b"._-".contains(&byte))
}

/// Whether a snapshot is of the contract's shape (`WorkerSnapshot`), each repository in it once.
fn is_valid(snapshot: &WorkerSnapshot) -> bool {
    let all = &snapshot.repositories;
    let names: HashSet<&str> = all.iter().map(|one| one.name.as_str()).collect();
    // As they are on a disk that takes `a.` and `a` for one.
    let copies: HashSet<String> = all
        .iter()
        .map(|one| worker_copy_folder(&one.name))
        .collect();
    let folders: HashSet<&str> = all.iter().map(|one| one.folder_id.as_str()).collect();
    is_id(&snapshot.id, "snap_")
        && is_id(&snapshot.project_id, "proj_")
        && is_id(&snapshot.task_id, "task_")
        && (1..=MAX_REPOSITORIES).contains(&all.len())
        && [names.len(), copies.len(), folders.len()] == [all.len(); 3]
        && all.iter().all(|one| {
            is_id(&one.folder_id, "ws_")
                && is_name(&one.name)
                && (1..=MAX_BYTES).contains(&one.bytes)
                && is_hex(&one.sha256, &[64])
                && [&one.head, &one.tree, &one.index]
                    .iter()
                    .all(|object| is_hex(object, &[40, 64]))
        })
        && all.iter().map(|one| one.bytes).sum::<i64>() <= MAX_SET_BYTES
}

/// The program that installs a copy.
pub trait Installs {
    /// Why it was called off, once it was.
    fn called_off(&self) -> Option<String>;
    /// Runs git with these arguments in this environment alone, to its end or until it's called off: what it wrote, or what it
    /// said of why it failed.
    fn git(&self, args: &[String], environment: &HashMap<String, String>)
    -> Result<String, String>;
}

fn going(cancel: &dyn Installs) -> Result<(), String> {
    cancel.called_off().map_or(Ok(()), Err)
}

/// Where a path is on disk, links followed, without the `\\\\?\\` Windows' own answer begins with, which git doesn't read.
fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = fs::canonicalize(path)?;
    if cfg!(windows)
        && let Some(plain) = real.to_str().and_then(|real| real.strip_prefix(r"\\?\"))
        && !plain.starts_with("UNC")
    {
        return Ok(PathBuf::from(plain));
    }
    Ok(real)
}

fn said(error: std::io::Error) -> String {
    error.to_string()
}

fn make_private(path: &Path) -> Result<(), String> {
    let mut folder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        folder.mode(0o700);
    }
    folder.recursive(false).create(path).map_err(said)
}

fn new_private(path: &Path) -> Result<fs::File, String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path).map_err(said)
}

/// Git, run in the copy with none of the person's own configuration, hooks or variables, and asking nothing.
struct Git<'a> {
    environment: HashMap<String, String>,
    hooks: String,
    cancel: &'a dyn Installs,
}

impl Git<'_> {
    fn run(&self, folder: &Path, args: &[&str]) -> Result<String, String> {
        let mut all = vec!["-C".to_owned(), folder.to_string_lossy().into_owned()];
        all.extend(["-c".to_owned(), self.hooks.clone()]);
        all.extend(args.iter().map(|one| (*one).to_owned()));
        let ran = self.cancel.git(&all, &self.environment);
        going(self.cancel)?;
        match ran {
            Ok(said) => Ok(said.trim().to_owned()),
            Err(said) => Err(format!("Git couldn't lay out the copy: {said}")),
        }
    }
}

/// Refuses a link that leads out of the copy or into its Git folder, and what is neither a file, a folder nor a link.
fn check_links(root: &Path, folder: &Path, cancel: &dyn Installs) -> Result<(), String> {
    for entry in fs::read_dir(folder).map_err(said)? {
        going(cancel)?;
        let entry = entry.map_err(said)?;
        if entry.file_name() == ".git" && folder == root {
            continue;
        }
        let kind = entry.file_type().map_err(said)?;
        if kind.is_symlink() {
            let within = real_path(&entry.path()).ok().is_some_and(|leads| {
                leads.starts_with(root) && !leads.starts_with(root.join(".git"))
            });
            if !within {
                return Err("The folder copy contains a link outside its project files.".into());
            }
        } else if kind.is_dir() {
            check_links(root, &entry.path(), cancel)?;
        } else if !kind.is_file() {
            return Err("The folder copy contains an unsupported file.".into());
        }
    }
    Ok(())
}

/// Copies a snapshot into a folder of its own in `destination`, each chunk read with `read`: where it is. One that fails,
/// or is called off, leaves nothing there.
pub fn install_worker_snapshot(
    snapshot: &WorkerSnapshot,
    destination: &Path,
    read: &mut dyn FnMut(ReadWorkerSnapshotChunkPayload) -> Result<WorkerSnapshotChunk, String>,
    cancel: &dyn Installs,
) -> Result<PathBuf, String> {
    if !is_valid(snapshot) {
        return Err(INVALID.into());
    }
    going(cancel)?;
    let parent = real_path(destination).map_err(said)?;
    if !parent.is_dir() {
        return Err("Choose a folder for the folder copy.".into());
    }
    let mut random = [0_u8; 16];
    let made = SystemRandom::new().fill(&mut random);
    made.map_err(|_| "This computer gave no random bytes.".to_owned())?;
    let transfer = parent.join(format!("althar-copy-{}", hex(&random)));
    make_private(&transfer)?;
    let installed = lay_out(snapshot, &transfer, read, cancel);
    if installed.is_err() {
        let _ = fs::remove_dir_all(&transfer);
    }
    installed
}

fn lay_out(
    snapshot: &WorkerSnapshot,
    transfer: &Path,
    read: &mut dyn FnMut(ReadWorkerSnapshotChunkPayload) -> Result<WorkerSnapshotChunk, String>,
    cancel: &dyn Installs,
) -> Result<PathBuf, String> {
    let staging = transfer.join(".preparing");
    let config = transfer.join(".empty-gitconfig");
    make_private(&staging)?;
    new_private(&config)?;
    let mut environment: HashMap<String, String> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, _)| !name.to_uppercase().starts_with("GIT_"))
        .collect();
    for (name, value) in [
        ("GIT_CONFIG_NOSYSTEM", "1".to_owned()),
        ("GIT_CONFIG_GLOBAL", config.to_string_lossy().into_owned()),
        ("GIT_TERMINAL_PROMPT", "0".to_owned()),
    ] {
        environment.insert(name.to_owned(), value);
    }
    let hooks = transfer.join(".disabled-hooks");
    let git = Git {
        environment,
        hooks: format!("core.hooksPath={}", hooks.to_string_lossy()),
        cancel,
    };
    for repository in &snapshot.repositories {
        let archive = transfer.join(format!("{}.bundle", repository.folder_id));
        let mut file = new_private(&archive)?;
        let mut digest = Context::new(&SHA256);
        let mut offset = 0_i64;
        while offset < repository.bytes {
            going(cancel)?;
            let chunk = read(ReadWorkerSnapshotChunkPayload {
                id: snapshot.id.clone(),
                folder_id: repository.folder_id.clone(),
                offset,
                ..Default::default()
            })?;
            // Strict: only as the contract's own writer has it, with no line, no padding missing.
            let bytes = (STANDARD.decode(&chunk.body_base64)).map_err(|_| INCOMPLETE.to_owned())?;
            let next = offset + bytes.len() as i64;
            if bytes.is_empty()
                || bytes.len() > MAX_CHUNK
                || next > repository.bytes
                || chunk.next_offset != next
                || chunk.done != (next == repository.bytes)
            {
                return Err(INCOMPLETE.into());
            }
            file.write_all(&bytes).map_err(said)?;
            digest.update(&bytes);
            offset = next;
        }
        if hex(digest.finish().as_ref()) != repository.sha256 {
            return Err("The folder download did not match its checksum.".into());
        }
        file.sync_all().map_err(said)?;
        drop(file);
        let folder = staging.join(worker_copy_folder(&repository.name));
        make_private(&folder)?;
        let format = match repository.head.len() {
            64 => "--object-format=sha256",
            _ => "--object-format=sha1",
        };
        git.run(&folder, &["init", "--quiet", "--template=", format])?;
        git.run(
            &folder,
            &[
                "-c",
                "protocol.file.allow=always",
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-recurse-submodules",
                &archive.to_string_lossy(),
                &format!("{SNAPSHOT_REF}:refs/althar/import-files"),
                &format!("{INDEX_REF}:refs/althar/import-index"),
            ],
        )?;
        for (of, is) in [
            ("refs/althar/import-files^{tree}", &repository.tree),
            ("refs/althar/import-files^", &repository.head),
            ("refs/althar/import-index^{tree}", &repository.index),
            ("refs/althar/import-index^", &repository.head),
        ] {
            if git.run(&folder, &["rev-parse", of])? != *is {
                return Err("The Git bundle did not contain the verified folder state.".into());
            }
        }
        let files = "refs/althar/import-files";
        git.run(&folder, &["checkout", "--quiet", "--detach", files])?;
        check_links(&folder, &folder, cancel)?;
        let head = ["update-ref", "--no-deref", "HEAD", &repository.head];
        git.run(&folder, &head)?;
        git.run(&folder, &["read-tree", &repository.index])?;
        fs::remove_file(&archive).map_err(said)?;
    }
    // Names exactly which folder versions are available even when the original worker goes away.
    let manifest = serde_json::to_string_pretty(snapshot).map_err(|error| error.to_string())?;
    new_private(&staging.join("althar-snapshot.json"))?
        .write_all(format!("{manifest}\n").as_bytes())
        .map_err(said)?;
    fs::remove_file(&config).map_err(said)?;
    going(cancel)?;
    let installed = transfer.join("workspace");
    fs::rename(&staging, &installed).map_err(said)?;
    Ok(installed)
}
