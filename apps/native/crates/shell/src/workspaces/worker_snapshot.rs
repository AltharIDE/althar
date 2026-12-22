//! A task's files copied from its worker to a folder of this computer, as `packages/transport-node`'s `workerSnapshot.ts`
//! installs them: each repository a Git bundle read in chunks, checked against what the workspace said of it, and laid out
//! as a worktree of its own with what was staged staged. What the workspace says is a stranger's: its names make the
//! folders here, so each is held to the contract's shape first. A copy that fails leaves nothing.
//!
//! Blocking, on the thread that asks, never the window's.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_contract::{ReadWorkerSnapshotChunkPayload, WorkerSnapshot, WorkerSnapshotChunk};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::digest::{Context, SHA256};

use crate::places::repositories::real_path;

use super::run::{Cancel, RunOptions, run_program};

const SNAPSHOT_REF: &str = "refs/althar/worker-snapshot";
const INDEX_REF: &str = "refs/althar/worker-index";
/// The most one repository's bundle holds, all of them together, and a chunk (the contract's `workerSnapshot`).
const MAX_BYTES: i64 = 128 * 1024 * 1024;
const MAX_SET_BYTES: i64 = 256 * 1024 * 1024;
const MAX_CHUNK: usize = 128 * 1024;
const MAX_REPOSITORIES: usize = 8;
/// How long one of git's steps may take.
const GIT_WITHIN: Duration = Duration::from_secs(10 * 60);

const INVALID: &str = "The workspace supplied an invalid folder snapshot.";
const INCOMPLETE: &str = "The workspace returned an incomplete folder chunk.";

/// A repository's folder in the copy: the prefix makes its name safe as a Windows folder too.
pub fn worker_copy_folder(name: &str) -> String {
    format!("repo-{}", name.trim_end_matches('.'))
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

fn going(cancel: &Cancel) -> Result<(), String> {
    cancel.reason().map_or(Ok(()), Err)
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
    cancel: &'a Cancel,
}

impl Git<'_> {
    fn run(&self, folder: &Path, args: &[&str]) -> Result<String, String> {
        let mut all = vec!["-C".to_owned(), folder.to_string_lossy().into_owned()];
        all.extend(["-c".to_owned(), self.hooks.clone()]);
        all.extend(args.iter().map(|one| (*one).to_owned()));
        let options = RunOptions {
            environment: Some(self.environment.clone()),
            ..RunOptions::new(self.cancel.clone(), GIT_WITHIN)
        };
        let ran = run_program(Path::new("git"), &all, options);
        going(self.cancel)?;
        match ran.code {
            Some(0) => Ok(ran.stdout.trim().to_owned()),
            _ => Err(format!("Git couldn't lay out the copy: {}", ran.stderr)),
        }
    }
}

/// Refuses a link that leads out of the copy or into its Git folder, and what is neither a file, a folder nor a link.
fn check_links(root: &Path, folder: &Path, cancel: &Cancel) -> Result<(), String> {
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
    cancel: &Cancel,
) -> Result<PathBuf, String> {
    if !is_valid(snapshot) {
        return Err(INVALID.into());
    }
    going(cancel)?;
    let parent = real_path(destination).map_err(said)?;
    if !parent.is_dir() {
        return Err("Choose a folder for the folder copy.".into());
    }
    let transfer = parent.join(format!("althar-copy-{}", uuid::Uuid::new_v4().simple()));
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
    cancel: &Cancel,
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
        let digest: String = (digest.finish().as_ref().iter())
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if digest != repository.sha256 {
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

#[cfg(all(test, unix))]
mod tests {
    use std::process::Command;

    use althar_contract::{WorkerSnapshotRepository, WorkerSnapshotSource};

    use super::*;

    fn git(folder: &Path, args: &[&str]) -> String {
        let ran = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@althar.test"])
            .args(args)
            .current_dir(folder)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{args:?}: {ran:?}");
        String::from_utf8(ran.stdout).unwrap().trim().to_owned()
    }

    fn sha256(bytes: &[u8]) -> String {
        (ring::digest::digest(&SHA256, bytes).as_ref().iter())
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn snapshot_of(bytes: &[u8]) -> WorkerSnapshot {
        WorkerSnapshot {
            id: format!("snap_{}", "2".repeat(32)),
            project_id: format!("proj_{}", "3".repeat(32)),
            task_id: format!("task_{}", "4".repeat(32)),
            source: WorkerSnapshotSource::Worker,
            repositories: vec![WorkerSnapshotRepository {
                name: "project".into(),
                folder_id: format!("ws_{}", "1".repeat(32)),
                bytes: bytes.len() as i64,
                sha256: sha256(bytes),
                head: "a".repeat(40),
                tree: "b".repeat(40),
                index: "c".repeat(40),
                extra: Default::default(),
            }],
            extra: Default::default(),
        }
    }

    fn chunk(body: &str, next_offset: i64, done: bool) -> WorkerSnapshotChunk {
        WorkerSnapshotChunk {
            body_base64: body.into(),
            next_offset,
            done,
            extra: Default::default(),
        }
    }

    fn listed(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|one| one.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn trims_only_trailing_dots_and_prefixes_names_reserved_by_windows() {
        assert_eq!(worker_copy_folder("con..."), "repo-con");
        assert_eq!(worker_copy_folder("my.project..."), "repo-my.project");
    }

    #[test]
    fn leaves_nothing_where_a_chunk_s_bytes_offsets_or_end_disagree_with_what_was_said() {
        let destination = tempfile::tempdir().unwrap();
        let snapshot = snapshot_of(b"abc");
        for bad in [
            chunk("", 3, true),
            chunk("YWJjZA==", 3, true),
            chunk("YWJj\n", 3, true),
            chunk("YWJj", 2, true),
            chunk("YWJj", 3, false),
        ] {
            let mut read = |_| Ok(bad.clone());
            let ended =
                install_worker_snapshot(&snapshot, destination.path(), &mut read, &Cancel::new());
            assert_eq!(ended, Err(INCOMPLETE.to_owned()));
            assert!(listed(destination.path()).is_empty());
        }
    }

    #[test]
    fn refuses_what_is_not_the_contract_s_shape_and_stops_one_called_off_before_it_reads() {
        let destination = tempfile::tempdir().unwrap();
        let mut read = |_| -> Result<WorkerSnapshotChunk, String> { panic!("nothing is read") };
        let snapshot = snapshot_of(b"abc");
        let one = snapshot.repositories[0].clone();
        let with = |change: &dyn Fn(&mut WorkerSnapshotRepository)| {
            let mut other = one.clone();
            change(&mut other);
            other
        };
        let other_folder = format!("ws_{}", "2".repeat(32));
        for repositories in [
            vec![],
            vec![one.clone(), with(&|other| other.name = "other".into())],
            vec![
                one.clone(),
                with(&|other| other.folder_id = other_folder.clone()),
            ],
            vec![with(&|other| other.name = "../../outside".into())],
            vec![with(&|other| other.folder_id = "../outside".into())],
            vec![with(&|other| other.head = "--upload-pack=sh".into())],
            vec![with(&|other| other.bytes = MAX_BYTES + 1)],
        ] {
            let bad = WorkerSnapshot {
                repositories,
                ..snapshot.clone()
            };
            let ended =
                install_worker_snapshot(&bad, destination.path(), &mut read, &Cancel::new());
            assert_eq!(ended, Err(INVALID.to_owned()));
        }
        let cancel = Cancel::new();
        cancel.cancel("Copy cancelled");
        let ended = install_worker_snapshot(&snapshot, destination.path(), &mut read, &cancel);
        assert_eq!(ended, Err("Copy cancelled".to_owned()));
        assert!(listed(destination.path()).is_empty());
    }

    #[test]
    fn copies_what_was_committed_staged_and_changed_beside_what_the_folder_has_and_no_link_out_of_it()
     {
        let root = tempfile::tempdir().unwrap();
        let (source, destination) = (root.path().join("source"), root.path().join("destination"));
        fs::create_dir(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        fs::write(destination.join("existing"), "Keep me").unwrap();
        git(&source, &["init", "-qb", "main"]);
        fs::write(source.join("README.md"), "Committed\n").unwrap();
        git(&source, &["add", "README.md"]);
        git(&source, &["commit", "-qm", "Committed state"]);
        let head = git(&source, &["rev-parse", "HEAD"]);
        fs::write(source.join("README.md"), "Staged edit\n").unwrap();
        git(&source, &["add", "README.md"]);
        let index = git(&source, &["write-tree"]);
        fs::write(source.join("README.md"), "Unstaged edit\n").unwrap();
        fs::write(source.join("scratch.txt"), "Untracked work\n").unwrap();
        git(&source, &["add", "-A"]);
        let tree = git(&source, &["write-tree"]);
        let keep = |name: &str, state: &str| {
            let commit = git(&source, &["commit-tree", state, "-p", &head, "-m", name]);
            git(&source, &["update-ref", name, &commit]);
        };
        keep(INDEX_REF, &index);
        keep(SNAPSHOT_REF, &tree);
        let bundled = || {
            let archive = root.path().join("snapshot.bundle");
            let path = archive.to_string_lossy().into_owned();
            git(
                &source,
                &["bundle", "create", &path, INDEX_REF, SNAPSHOT_REF],
            );
            fs::read(&archive).unwrap()
        };
        let snapshot_of_tree = |bytes: &[u8], tree: &str| {
            let mut snapshot = snapshot_of(bytes);
            let one = &mut snapshot.repositories[0];
            (one.head, one.index, one.tree) = (head.clone(), index.clone(), tree.to_owned());
            snapshot
        };
        let reads = |bytes: Vec<u8>| {
            move |asked: ReadWorkerSnapshotChunkPayload| {
                let from = asked.offset as usize;
                let to = (from + 53).min(bytes.len());
                let body = STANDARD.encode(&bytes[from..to]);
                Ok(chunk(&body, to as i64, to == bytes.len()))
            }
        };
        let bytes = bundled();
        let snapshot = snapshot_of_tree(&bytes, &tree);

        let mut wrong = snapshot.clone();
        wrong.repositories[0].sha256 = "0".repeat(64);
        let mut read = reads(bytes.clone());
        let ended = install_worker_snapshot(&wrong, &destination, &mut read, &Cancel::new());
        assert!(ended.unwrap_err().contains("checksum"));
        assert_eq!(listed(&destination), ["existing"]);

        let mut read = reads(bytes);
        let local =
            install_worker_snapshot(&snapshot, &destination, &mut read, &Cancel::new()).unwrap();
        let copy = local.join("repo-project");
        let words = |file: &Path| fs::read_to_string(file).unwrap();
        assert_eq!(words(&destination.join("existing")), "Keep me");
        assert_eq!(git(&copy, &["rev-parse", "HEAD"]), head);
        assert_eq!(git(&copy, &["write-tree"]), index);
        assert_eq!(words(&copy.join("README.md")), "Unstaged edit\n");
        assert_eq!(words(&copy.join("scratch.txt")), "Untracked work\n");
        assert!(git(&copy, &["status", "--porcelain"]).contains("?? scratch.txt"));
        let kept: WorkerSnapshot =
            serde_json::from_str(&words(&local.join("althar-snapshot.json"))).unwrap();
        assert_eq!(kept, snapshot);

        std::os::unix::fs::symlink(destination.join("existing"), source.join("outside")).unwrap();
        git(&source, &["add", "outside"]);
        let linked = git(&source, &["write-tree"]);
        keep(SNAPSHOT_REF, &linked);
        let bytes = bundled();
        let before = listed(&destination);
        let mut read = reads(bytes.clone());
        let ended = install_worker_snapshot(
            &snapshot_of_tree(&bytes, &linked),
            &destination,
            &mut read,
            &Cancel::new(),
        );
        assert!(ended.unwrap_err().contains("link outside"));
        assert_eq!(listed(&destination), before);
    }
}
