//! A task's files copied from its worker to a folder of this computer (`althar_contract::snapshots`), its git run as the
//! shell runs every program for a workspace: in a tree of its own, with a deadline, and stopped as it's called off.
//!
//! Blocking, on the thread that asks, never the window's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_contract::snapshots::{self, Installs};
use althar_contract::{ReadWorkerSnapshotChunkPayload, WorkerSnapshot, WorkerSnapshotChunk};

use super::run::{Cancel, RunOptions, run_program};

/// How long one of git's steps may take.
const GIT_WITHIN: Duration = Duration::from_secs(10 * 60);

impl Installs for Cancel {
    fn called_off(&self) -> Option<String> {
        self.reason()
    }

    fn git(
        &self,
        args: &[String],
        environment: &HashMap<String, String>,
    ) -> Result<String, String> {
        let options = RunOptions {
            environment: Some(environment.clone()),
            ..RunOptions::new(self.clone(), GIT_WITHIN)
        };
        let ran = run_program(Path::new("git"), args, options);
        match ran.code {
            Some(0) => Ok(ran.stdout),
            _ => Err(ran.stderr),
        }
    }
}

/// Copies a snapshot into a folder of its own in `destination`, each chunk read with `read`: where it is. One that fails,
/// or is called off, leaves nothing there.
pub fn install_worker_snapshot(
    snapshot: &WorkerSnapshot,
    destination: &Path,
    read: &mut dyn FnMut(ReadWorkerSnapshotChunkPayload) -> Result<WorkerSnapshotChunk, String>,
    cancel: &Cancel,
) -> Result<PathBuf, String> {
    snapshots::install_worker_snapshot(snapshot, destination, read, cancel)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::process::Command;

    use althar_contract::snapshots::{
        INCOMPLETE, INDEX_REF, INVALID, MAX_BYTES, SNAPSHOT_REF, worker_copy_folder,
    };
    use althar_contract::{WorkerSnapshotRepository, WorkerSnapshotSource};
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use ring::digest::SHA256;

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
