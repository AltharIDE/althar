use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Stdio,
};

use ring::digest::{Context, SHA256};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use tokio::process::Command;

use crate::{
    agent_checkpoint::{CheckpointLimits, Part, Written, size_words},
    agent_history::{History, git_command, run_git},
    wire::AgentWorkspaceSource,
};

#[cfg(test)]
use crate::agent_history::SNAPSHOT_REF;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(crate) struct WorkspaceTransfer {
    staging: PathBuf,
    destination: PathBuf,
    /// The project's folder, where its copy of the history is kept (agent_history.rs).
    project: PathBuf,
    archive: BufWriter<File>,
    digest: Context,
    remaining: u32,
    /// The task's own folder, which the worker keeps across its runs, there already: the send is brought into it in
    /// place rather than made a checkout of its own.
    kept: bool,
}

pub(crate) fn private_directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(path)
}

impl WorkspaceTransfer {
    /// A send for `destination`, staged beside it and made into a checkout from the copy of the history kept in
    /// `project`. A send may be as large as its 32-bit size says: after the first, it carries only what's new. With a
    /// remote, the copy fetches the project from its code host first, and the send carries only what the host hasn't:
    /// nothing at all (`size` 0) where it has the task's commit and the task changed no file since.
    pub(crate) fn create(
        destination: PathBuf,
        run_id: &str,
        source: &AgentWorkspaceSource,
        project: &Path,
    ) -> io::Result<Self> {
        let parent = destination
            .parent()
            .ok_or_else(|| invalid("No project directory"))?;
        let staging = parent.join(format!(".{run_id}.import"));
        Self::make(destination, staging, source, project, false)
    }

    /// A send for a task's own folder, which the worker keeps across the task's runs until its home lets it go: where the
    /// folder is here already, the send is brought into it in place (`install`), what Git ignores there kept as it is.
    /// Staged in `staging`, a new folder of its own.
    pub(crate) fn for_task(
        destination: PathBuf,
        staging: PathBuf,
        source: &AgentWorkspaceSource,
        project: &Path,
    ) -> io::Result<Self> {
        Self::make(destination, staging, source, project, true)
    }

    fn make(
        destination: PathBuf,
        staging: PathBuf,
        source: &AgentWorkspaceSource,
        project: &Path,
        keeps: bool,
    ) -> io::Result<Self> {
        if (source.size == 0 && (source.remote.is_none() || !source.index.is_empty()))
            || (source.size > 0 && source.sha256.len() != 32)
            || !matches!(source.head.len(), 40 | 64)
            || !source
                .head
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        {
            return Err(invalid("The home sent invalid Git workspace metadata"));
        }
        let parent = destination
            .parent()
            .ok_or_else(|| invalid("No project directory"))?;
        match private_directory(parent) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
        if parent.canonicalize()? != parent || !parent.is_dir() {
            return Err(invalid("The worker project directory is unavailable"));
        }
        if project.canonicalize()? != project || !project.is_dir() {
            return Err(invalid("The worker project directory is unavailable"));
        }
        let kept = match fs::symlink_metadata(&destination) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            // The task's own folder, a folder and no link: brought to the send where it is.
            Ok(found) if keeps && found.is_dir() && destination.canonicalize()? == destination => {
                true
            }
            Ok(_) if keeps => {
                return Err(invalid("The task's folder on this worker is unavailable"));
            }
            Ok(_) => {
                return Err(invalid(
                    "A worker workspace already exists; keep it for recovery",
                ));
            }
            Err(error) => return Err(error),
        };
        // Said before a byte of it is written, where the disk hasn't the room: never the system's own words from halfway.
        room_for(
            parent,
            u64::from(source.size).saturating_add(KEPT_FREE),
            "this task’s files from its home need",
        )?;
        private_directory(&staging)?;
        let archive = match OpenOptions::new()
            .mode(0o600)
            .create_new(true)
            .write(true)
            .open(staging.join("source.bundle"))
        {
            Ok(file) => file,
            Err(error) => {
                let _ = fs::remove_dir(&staging);
                return Err(error);
            }
        };
        Ok(Self {
            staging,
            destination,
            project: project.to_owned(),
            archive: BufWriter::new(archive),
            digest: Context::new(&SHA256),
            remaining: source.size,
            kept,
        })
    }

    /// Whether the folder it brings the send into was here already: kept from an earlier run of the task.
    pub(crate) fn kept(&self) -> bool {
        self.kept
    }

    pub(crate) fn put(&mut self, data: &[u8]) -> io::Result<()> {
        let count = u32::try_from(data.len()).map_err(io::Error::other)?;
        if count == 0 || count > self.remaining {
            return Err(invalid("The workspace transfer exceeded the declared size"));
        }
        self.archive.write_all(data)?;
        self.digest.update(data);
        self.remaining -= count;
        Ok(())
    }

    pub(crate) fn complete(&self) -> bool {
        self.remaining == 0
    }

    pub(crate) async fn install(mut self, source: &AgentWorkspaceSource) -> io::Result<PathBuf> {
        if !self.complete()
            || (source.size > 0
                && self.digest.clone().finish().as_ref() != source.sha256.as_slice())
        {
            return Err(invalid(
                "The worker received an incomplete or incorrect Git bundle",
            ));
        }
        self.archive.flush()?;
        self.archive.get_ref().sync_all()?;
        let sha256 = source.head.len() == 64;
        // The project's copy of the history takes the send in, whole or only what it lacked, and the checkout is
        // fetched from the copy.
        let history = History::open(&self.project, sha256).await?;
        let staged = !source.index.is_empty();
        if staged && !crate::agent_history::object_id(&source.index) {
            return Err(invalid("The home sent an invalid staged commit"));
        }
        // From its code host first, with this worker's own sign-in: what a send builds on, and all else the host has.
        if let Some(remote) = &source.remote {
            history
                .fetch_remote(&remote.url, &remote.have, &remote.header)
                .await?;
        }
        let taken = if source.size == 0 {
            history.take_head(&source.head).await?
        } else {
            history
                .take_with(&self.staging.join("source.bundle"), staged)
                .await?
        };
        let installed = if self.kept {
            self.bring(&history, &taken, source).await
        } else {
            self.check_out(&history, &taken, source, sha256).await
        };
        history
            .settle(taken, installed.is_ok().then_some(source.head.as_str()))
            .await;
        installed
    }

    async fn check_out(
        &self,
        history: &History,
        taken: &crate::agent_history::Taken,
        source: &AgentWorkspaceSource,
        sha256: bool,
    ) -> io::Result<PathBuf> {
        let checkout = &self.staging.join("checkout");
        private_directory(checkout)?;
        let object_format = if sha256 {
            "--object-format=sha256"
        } else {
            "--object-format=sha1"
        };
        run_git(checkout, &["init", "--quiet", "--template=", object_format]).await?;
        // The checkout holds what the copy holds once more, as a pack, and its files beside it: about twice the copy.
        let needed = history
            .stored_bytes()
            .saturating_mul(2)
            .saturating_add(KEPT_FREE);
        room_for(&self.project, needed, "this task’s checkout needs")?;
        history.fetch_into(checkout, taken).await?;
        // A send's snapshot is a commit on the task's own; with nothing sent, the checkout is that commit itself.
        let started = if source.size == 0 {
            "FETCH_HEAD"
        } else {
            "FETCH_HEAD^"
        };
        let parent = run_git(checkout, &["rev-parse", "--verify", started]).await?;
        if parent.trim() != source.head {
            return Err(invalid(
                "The Git snapshot does not match the expected starting commit",
            ));
        }
        run_git(checkout, &["checkout", "--quiet", "--detach", "FETCH_HEAD"]).await?;
        run_git(checkout, &["reset", "--quiet", "--mixed", &source.head]).await?;
        // What the home had staged is staged here too.
        history.stage_into(checkout, taken, &source.index).await?;
        // Its code host as `origin`, its branches as the copy last fetched them: the lead fetches again itself.
        if let Some(remote) = &source.remote {
            run_git(checkout, &["remote", "add", "origin", &remote.url]).await?;
            history.branches_into(checkout, &remote.url).await?;
        }
        install_git_guard(checkout).await?;
        renameat_with(
            CWD,
            checkout,
            CWD,
            &self.destination,
            RenameFlags::NOREPLACE,
        )
        .map_err(io::Error::from)?;
        File::open(
            self.destination
                .parent()
                .ok_or_else(|| invalid("No project directory"))?,
        )?
        .sync_all()?;
        Ok(self.destination.clone())
    }
}

impl WorkspaceTransfer {
    /// Brings the task's own folder, kept here from an earlier run, to what its home sent: its commit the send's, its
    /// files the send's, what the home staged staged, and what Git ignores there (built dependencies, what its setup made)
    /// kept as it is. What else it holds that the send doesn't goes: its home took all of the folder's work at its last
    /// sync, before its run there closed, and what the home sends is that, and what the home did to it since.
    async fn bring(
        &self,
        history: &History,
        taken: &crate::agent_history::Taken,
        source: &AgentWorkspaceSource,
    ) -> io::Result<PathBuf> {
        let folder = &self.destination;
        history.fetch_into(folder, taken).await?;
        let started = if source.size == 0 {
            "FETCH_HEAD"
        } else {
            "FETCH_HEAD^"
        };
        let parent = run_git(folder, &["rev-parse", "--verify", started]).await?;
        if parent.trim() != source.head {
            return Err(invalid(
                "The Git snapshot does not match the expected starting commit",
            ));
        }
        // Off any branch its lead made, so the reset moves none, and out of a rebase it left: neither is the home's.
        let head = run_git(folder, &["rev-parse", "--verify", "HEAD"]).await?;
        run_git(folder, &["update-ref", "--no-deref", "HEAD", head.trim()]).await?;
        let _ = run_git(folder, &["rebase", "--quit"]).await;
        run_git(folder, &["reset", "--quiet", "--hard", "FETCH_HEAD"]).await?;
        // Neither `-x` nor a second `-f`: what Git ignores stays, and so does a repository of its own inside.
        run_git(folder, &["clean", "--quiet", "-d", "--force"]).await?;
        run_git(folder, &["reset", "--quiet", "--mixed", &source.head]).await?;
        history.stage_into(folder, taken, &source.index).await?;
        // Its code host as `origin` as its home says it now, its branches as the copy last fetched them.
        if let Some(remote) = &source.remote {
            let _ = run_git(folder, &["remote", "remove", "origin"]).await;
            run_git(folder, &["remote", "add", "origin", &remote.url]).await?;
            history.branches_into(folder, &remote.url).await?;
        }
        Ok(folder.clone())
    }
}

/// What its agents do goes to the code host only through the home, which holds the person's approvals: a push of the
/// lead's own is refused. The worker pushes the task's branch itself, from here, once its home says to (agent_remote.rs).
/// Fetching goes to the code host, with this worker's own sign-in, as the project's repository came from there.
async fn install_git_guard(checkout: &Path) -> io::Result<()> {
    let hooks = checkout.join(".git/althar-hooks");
    private_directory(&hooks)?;
    let mut hook = OpenOptions::new()
        .create_new(true)
        .mode(0o700)
        .write(true)
        .open(hooks.join("pre-push"))?;
    hook.write_all(
        b"#!/bin/sh\nprintf '%s\\n' 'Publish this task from its Althar home.' >&2\nexit 1\n",
    )?;
    hook.sync_all()?;
    run_git(
        checkout,
        &["config", "--local", "core.hooksPath", ".git/althar-hooks"],
    )
    .await?;
    Ok(())
}

impl Drop for WorkspaceTransfer {
    fn drop(&mut self) {
        // This name was exclusively created by this transfer. The installed workspace has a different name.
        if let Err(error) = fs::remove_dir_all(&self.staging)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!(
                "Could not remove a staged agent checkout ({})",
                error.kind()
            );
        }
    }
}

const COMMITS_REF: &str = "refs/althar/worker-head";
/// What stays free on the worker's disk once a checkout is made: its agent and builds need room too.
const KEPT_FREE: u64 = 256 * 1024 * 1024;

/// Refuses what needs more of the disk `folder` is on than is free, as `StorageFull` in words the home shows as they
/// are (agent.rs): what is free, what `what` needs, and what to do. Where the disk can't be read, it goes on, and the
/// system says what it says.
fn room_for(folder: &Path, needed: u64, what: &str) -> io::Result<()> {
    let free = rustix::fs::statvfs(folder)
        .map_or(u64::MAX, |disk| disk.f_bavail.saturating_mul(disk.f_frsize));
    enough_room(free, needed, what)
}

fn enough_room(free: u64, needed: u64, what: &str) -> io::Result<()> {
    if needed <= free {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::StorageFull,
        format!(
            "The worker has {} free; {what} about {} there. Free space on the worker, or run this task on the home.",
            size_words(free),
            size_words(needed)
        ),
    ))
}

/// A checkpoint, its parts in files of its scratch folder: they go with it once it is sent.
pub(crate) struct WorkspacePatch {
    pub tree: String,
    pub head: String,
    pub patch: Written,
    pub commits: Written,
    pub index: Option<(String, Written)>,
    _scratch: TemporaryIndex,
}

struct TemporaryIndex(PathBuf);

/// How many passes the checkpoint's index takes at a folder's files: a file can go as Git reads it, as a sandbox's
/// placeholder does once the command it stood in for ends (Claude Code's `.bash_profile`), and the next pass no longer
/// finds it. Git leaves its index as it was where a pass fails.
const RECORD_PASSES: usize = 3;

/// Whether one of `RECORD_PASSES` of `git` succeeded.
async fn recorded(mut git: impl FnMut() -> Command) -> io::Result<bool> {
    for _ in 0..RECORD_PASSES {
        if git().status().await?.success() {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Build a binary patch without changing the provider's index or refs.
pub(crate) async fn workspace_patch(
    directory: &Path,
    run_id: &str,
    base: &str,
    base_head: &str,
    capture_index: bool,
    limits: CheckpointLimits,
) -> io::Result<WorkspacePatch> {
    let object_id = |value: &str| {
        matches!(value.len(), 40 | 64)
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    };
    if !object_id(base) || !object_id(base_head) || base.len() != base_head.len() {
        return Err(invalid("Invalid workspace checkpoint identity"));
    }
    let head = run_git(directory, &["rev-parse", "--verify", "HEAD^{commit}"])
        .await?
        .trim()
        .to_owned();
    if !object_id(&head) || base.len() != head.len() {
        return Err(invalid("Invalid worker checkout commit"));
    }
    let parent = directory
        .parent()
        .ok_or_else(|| invalid("No project folder for the checkpoint"))?;
    let temporary = parent.join(format!(".{run_id}.checkpoint"));
    private_directory(&temporary)?;
    let index = TemporaryIndex(temporary);
    let object_format = if base.len() == 40 {
        "--object-format=sha1"
    } else {
        "--object-format=sha256"
    };
    run_git(
        &index.0,
        &["init", "--quiet", "--bare", "--template=", object_format],
    )
    .await?;
    let objects = directory.join(".git").join("objects");
    if objects.canonicalize()? != objects {
        return Err(invalid("The worker's Git object directory was replaced"));
    }
    // What the checkout's own .git/info/exclude keeps out stays out, as its home's Git keeps it out there: the checkpoint
    // reads the checkout through a Git folder of its own, which has none.
    if let Ok(exclude) = crate::agent_files::read_in_checkout(directory, ".git/info/exclude") {
        let info = index.0.join("info");
        fs::create_dir_all(&info)?;
        fs::write(info.join("exclude"), exclude)?;
    }
    // Read the workspace through fresh Git configuration. A provider can edit
    // its own .git/config; its filters must not run in the worker supervisor.
    let git_in_index = |name: &str| {
        let mut git = git_command(directory);
        git.env("GIT_OBJECT_DIRECTORY", &objects)
            .env("GIT_DIR", &index.0)
            .env("GIT_WORK_TREE", directory)
            .env("GIT_INDEX_FILE", index.0.join(name))
            .args(["-c", "core.bare=false"]);
        git
    };
    let checkpoint_git = || git_in_index("checkpoint-index");
    let saved_index = if capture_index {
        let original = crate::agent_files::read_in_checkout(directory, ".git/index")?;
        fs::write(index.0.join("saved-index"), &original)?;
        let staged = git_in_index("saved-index")
            .args(["write-tree"])
            .output()
            .await?;
        if !staged.status.success() || staged.stdout.len() > 66 {
            return Err(invalid("Could not read the worker's staged tree"));
        }
        let staged = String::from_utf8(staged.stdout)
            .map_err(io::Error::other)?
            .trim()
            .to_owned();
        if !object_id(&staged) || staged.len() != head.len() {
            return Err(invalid("Invalid worker staged tree"));
        }
        Some((original, staged))
    } else {
        None
    };
    // When copying staged files, begin from what Git tracks in the live index.
    // A force-added ignored file can have both staged and working contents.
    let tracked = saved_index.as_ref().map_or(head.as_str(), |(_, tree)| tree);
    let mut git = checkpoint_git();
    git.args(["read-tree", tracked]);
    if !git.status().await?.success() {
        return Err(invalid("Could not start the worker's workspace checkpoint"));
    }
    if !recorded(|| {
        let mut git = checkpoint_git();
        git.args(["add", "-A", "--", "."]);
        git
    })
    .await?
    {
        return Err(invalid(
            "Could not record the files in the worker's workspace checkpoint",
        ));
    }
    // A task's canvases, which its own .gitignore keeps out of the lead's commits as it does on the home, go home all the
    // same: the home publishes them from there.
    let canvases = directory.join(".althar").join("canvases");
    if fs::symlink_metadata(&canvases).is_ok_and(|found| found.is_dir())
        && fs::symlink_metadata(directory.join(".althar")).is_ok_and(|found| found.is_dir())
        && !recorded(|| {
            let mut git = checkpoint_git();
            git.args(["add", "-A", "-f", "--", ".althar/canvases"]);
            git
        })
        .await?
    {
        return Err(invalid(
            "Could not record the task's canvases in the worker's workspace checkpoint",
        ));
    }
    let tree = checkpoint_git().args(["write-tree"]).output().await?;
    if !tree.status.success() || tree.stdout.len() > 66 {
        return Err(invalid("Could not read the worker's checkpoint tree"));
    }
    let tree = String::from_utf8(tree.stdout)
        .map_err(io::Error::other)?
        .trim()
        .to_owned();
    let patch = workspace_diff(
        checkpoint_git(),
        base,
        &tree,
        &index.0.join("files.diff"),
        Part::Patch,
        limits,
    )
    .await?;
    let staged = match saved_index {
        Some((original, staged)) => {
            let patch = workspace_diff(
                checkpoint_git(),
                base,
                &staged,
                &index.0.join("staged.diff"),
                Part::Staged,
                limits,
            )
            .await?;
            if crate::agent_files::read_in_checkout(directory, ".git/index")? != original {
                return Err(invalid(
                    "The worker changed its staged files while the snapshot was being made",
                ));
            }
            Some((staged, patch))
        }
        None => None,
    };
    if run_git(directory, &["rev-parse", "--verify", "HEAD^{commit}"])
        .await?
        .trim()
        != head
    {
        return Err(invalid(
            "The worker committed while its files were being read",
        ));
    }
    let commits = if head == base_head {
        Written::default()
    } else {
        if !checkpoint_git()
            .args(["merge-base", "--is-ancestor", base_head, &head])
            .status()
            .await?
            .success()
        {
            return Err(invalid(
                "The worker rewrote the history the home already had",
            ));
        }
        if !checkpoint_git()
            .args(["update-ref", COMMITS_REF, &head])
            .status()
            .await?
            .success()
        {
            return Err(invalid("Could not reference the worker's new commits"));
        }
        let bundle = index.0.join("commits.bundle");
        if !checkpoint_git()
            .args(["bundle", "create"])
            .arg(&bundle)
            .arg(COMMITS_REF)
            .arg(format!("^{base_head}"))
            .status()
            .await?
            .success()
        {
            return Err(invalid("Could not package the worker's new commits"));
        }
        let size = fs::metadata(&bundle)?.len();
        limits.check(Part::Commits, size)?;
        Written {
            path: Some(bundle),
            size,
        }
    };
    Ok(WorkspacePatch {
        tree,
        head,
        patch,
        commits,
        index: staged,
        _scratch: index,
    })
}

/// The patch from `base` to `tree`, written to `to`: none where they're the same.
async fn workspace_diff(
    mut git: Command,
    base: &str,
    tree: &str,
    to: &Path,
    what: Part,
    limits: CheckpointLimits,
) -> io::Result<Written> {
    let output = format!(
        "--output={}",
        to.to_str()
            .ok_or_else(|| invalid("The checkpoint folder must be UTF-8"))?
    );
    let made = git
        .args([
            "diff",
            "--binary",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--no-relative",
            &output,
            base,
            tree,
            "--",
        ])
        .stdout(Stdio::null())
        .status()
        .await?;
    if !made.success() {
        return Err(invalid(
            "The worker couldn't write its changes for a checkpoint. Is its disk full?",
        ));
    }
    let size = fs::metadata(to)?.len();
    limits.check(what, size)?;
    Ok(Written {
        path: (size > 0).then(|| to.to_owned()),
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agent_workspace_set::WorkspaceSet, wire::AgentWorkspaceRepository};

    #[tokio::test]
    async fn records_again_where_a_file_went_as_it_was_read() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let passes = fixture.path().join("passes");
        // A pass that fails once, as one that met a file going does; the next finds nothing gone.
        let pass = || {
            let mut sh = Command::new("/bin/sh");
            sh.args(["-c", "echo >> \"$0\"; [ \"$(wc -l < \"$0\")\" -ge 2 ]"])
                .arg(&passes);
            sh
        };
        assert!(recorded(pass).await?);
        assert_eq!(fs::read_to_string(&passes)?.lines().count(), 2);
        // One that fails each time still fails, after its passes.
        assert!(!recorded(|| Command::new("/bin/false")).await?);
        Ok(())
    }

    #[test]
    fn says_plainly_when_the_disk_has_no_room_and_goes_on_where_it_has() {
        const MIB: u64 = 1024 * 1024;
        assert!(enough_room(512 * MIB, 512 * MIB, "this task’s checkout needs").is_ok());
        let refused = enough_room(127 * MIB, 300 * MIB, "this task’s files from its home need")
            .expect_err("Too little room");
        assert_eq!(refused.kind(), io::ErrorKind::StorageFull);
        assert_eq!(
            refused.to_string(),
            "The worker has 127 MB free; this task’s files from its home need about 300 MB there. Free space on the worker, or run this task on the home."
        );
    }

    /// Git as a test runs it, signed as no one in particular.
    async fn commit_in(directory: &Path, message: &str) -> io::Result<String> {
        run_git(
            directory,
            &[
                "-c",
                "user.name=Home",
                "-c",
                "user.email=home@althar.test",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                message,
            ],
        )
        .await?;
        Ok(run_git(directory, &["rev-parse", "HEAD"])
            .await?
            .trim()
            .to_owned())
    }

    #[tokio::test]
    async fn brings_a_task_s_kept_folder_to_its_home_s_send_in_place() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let host = fixture.path().join("host");
        private_directory(&host)?;
        run_git(&host, &["init", "--quiet", "--template=", "-b", "main"]).await?;
        fs::write(host.join("README.md"), "one\n")?;
        fs::write(host.join(".gitignore"), "node_modules/\n")?;
        run_git(&host, &["add", "README.md", ".gitignore"]).await?;
        let first = commit_in(&host, "one").await?;
        let url = format!("file://{}", host.canonicalize()?.display());
        let project = fixture.path().join("project");
        private_directory(&project)?;
        let project = project.canonicalize()?;
        let source = |head: &str| AgentWorkspaceSource {
            size: 0,
            sha256: Vec::new(),
            head: head.to_owned(),
            index: String::new(),
            remote: Some(crate::wire::AgentRepositoryRemote {
                url: url.clone(),
                have: vec![head.to_owned()],
                header: String::new(),
            }),
        };
        let folder = project.join("ws.task");
        let made = WorkspaceTransfer::for_task(
            folder.clone(),
            project.join(".one.import"),
            &source(&first),
            &project,
        )?;
        assert!(!made.kept());
        made.install(&source(&first)).await?;
        // Its lead's run: dependencies built, which Git ignores, a branch of its own, and a file it left about.
        fs::create_dir(folder.join("node_modules"))?;
        fs::write(folder.join("node_modules/built.js"), "built")?;
        run_git(&folder, &["switch", "--quiet", "-c", "lead"]).await?;
        let lead = commit_in(&folder, "the lead's").await?;
        fs::write(folder.join("stray.txt"), "left about")?;
        fs::write(folder.join("README.md"), "changed\n")?;
        // The home's copy took it all, and moved on: what it sends now is the task.
        fs::write(host.join("README.md"), "two\n")?;
        run_git(&host, &["add", "README.md"]).await?;
        let second = commit_in(&host, "two").await?;
        let again = WorkspaceTransfer::for_task(
            folder.clone(),
            project.join(".two.import"),
            &source(&second),
            &project,
        )?;
        assert!(again.kept());
        assert_eq!(again.install(&source(&second)).await?, folder);
        assert_eq!(
            run_git(&folder, &["rev-parse", "HEAD"]).await?.trim(),
            second
        );
        assert_eq!(fs::read_to_string(folder.join("README.md"))?, "two\n");
        assert_eq!(
            run_git(&folder, &["status", "--porcelain"]).await?.trim(),
            ""
        );
        // What Git ignores stays; what it doesn't, and the send hasn't, goes; the lead's branch is as it left it.
        assert_eq!(
            fs::read_to_string(folder.join("node_modules/built.js"))?,
            "built"
        );
        assert!(!folder.join("stray.txt").exists());
        assert_eq!(
            run_git(&folder, &["rev-parse", "refs/heads/lead"])
                .await?
                .trim(),
            lead
        );
        assert_eq!(
            run_git(&folder, &["rev-parse", "refs/remotes/origin/main"])
                .await?
                .trim(),
            second
        );
        // Nothing of its staging is left beside it.
        assert!(!project.join(".two.import").exists());
        // A link where the task's folder goes is no folder of the task's.
        let link = project.join("link.task");
        std::os::unix::fs::symlink(&folder, &link)?;
        assert!(
            WorkspaceTransfer::for_task(
                link,
                project.join(".three.import"),
                &source(&second),
                &project
            )
            .is_err()
        );
        Ok(())
    }

    #[tokio::test]
    async fn keeps_each_repository_of_a_project_apart_when_two_are_made_at_once() -> io::Result<()>
    {
        let fixture = tempfile::tempdir()?;
        // Two repositories of one project, on two hosts, each with its own main.
        let mut hosts = Vec::new();
        for name in ["api", "web"] {
            let host = fixture.path().join(name);
            private_directory(&host)?;
            run_git(&host, &["init", "--quiet", "--template=", "-b", "main"]).await?;
            fs::write(host.join("README.md"), format!("{name}\n"))?;
            run_git(&host, &["add", "README.md"]).await?;
            let main = commit_in(&host, name).await?;
            hosts.push((format!("file://{}", host.canonicalize()?.display()), main));
        }
        let project = fixture.path().join("project");
        private_directory(&project)?;
        let source = |(url, main): &(String, String)| AgentWorkspaceSource {
            size: 0,
            sha256: Vec::new(),
            head: main.clone(),
            index: String::new(),
            remote: Some(crate::wire::AgentRepositoryRemote {
                url: url.clone(),
                have: vec![main.clone()],
                header: String::new(),
            }),
        };
        let (api, web) = (source(&hosts[0]), source(&hosts[1]));
        let first = WorkspaceTransfer::create(project.join("api"), "api", &api, &project)?;
        let second = WorkspaceTransfer::create(project.join("web"), "web", &web, &project)?;
        // Both at once, into the project's one copy of the history.
        let (api_checkout, web_checkout) = tokio::join!(first.install(&api), second.install(&web));
        for (checkout, (url, main), name) in [
            (api_checkout?, &hosts[0], "api"),
            (web_checkout?, &hosts[1], "web"),
        ] {
            assert_eq!(
                fs::read_to_string(checkout.join("README.md"))?,
                format!("{name}\n")
            );
            assert_eq!(
                run_git(&checkout, &["remote", "get-url", "origin"])
                    .await?
                    .trim(),
                url
            );
            // Its own origin's main, and nothing of the other's.
            assert_eq!(
                run_git(&checkout, &["rev-parse", "refs/remotes/origin/main"])
                    .await?
                    .trim(),
                main
            );
            let branches = run_git(
                &checkout,
                &[
                    "for-each-ref",
                    "--format=%(objectname)",
                    "refs/remotes/origin",
                ],
            )
            .await?;
            assert_eq!(branches.trim(), main.as_str());
        }
        Ok(())
    }

    #[tokio::test]
    async fn makes_the_checkout_from_its_code_host_with_only_what_the_host_lacks_sent()
    -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        // The code host: a repository with main at a commit.
        let host = fixture.path().join("host");
        private_directory(&host)?;
        run_git(&host, &["init", "--quiet", "--template=", "-b", "main"]).await?;
        fs::write(host.join("README.md"), "Published\n")?;
        run_git(&host, &["add", "README.md"]).await?;
        let published = commit_in(&host, "Published").await?;
        let url = format!("file://{}", host.canonicalize()?.display());
        let project = fixture.path().join("project");
        private_directory(&project)?;
        let remote = crate::wire::AgentRepositoryRemote {
            url: url.clone(),
            have: vec![published.clone()],
            header: String::new(),
        };

        // Nothing the host lacks: nothing sent, and the checkout is the published commit, origin and all.
        let nothing = AgentWorkspaceSource {
            size: 0,
            sha256: Vec::new(),
            head: published.clone(),
            index: String::new(),
            remote: Some(remote.clone()),
        };
        let first = WorkspaceTransfer::create(project.join("first"), "first", &nothing, &project)?;
        assert!(first.complete());
        let checkout = first.install(&nothing).await?;
        assert_eq!(
            fs::read_to_string(checkout.join("README.md"))?,
            "Published\n"
        );
        assert_eq!(
            run_git(&checkout, &["rev-parse", "HEAD"]).await?.trim(),
            published
        );
        assert_eq!(
            run_git(&checkout, &["remote", "get-url", "origin"])
                .await?
                .trim(),
            url
        );
        assert_eq!(
            run_git(&checkout, &["rev-parse", "refs/remotes/origin/main"])
                .await?
                .trim(),
            published
        );
        // Nothing sent and no remote, or staged files with nothing sent: refused.
        let mut alone = nothing.clone();
        alone.remote = None;
        assert!(
            WorkspaceTransfer::create(project.join("alone"), "alone", &alone, &project).is_err()
        );
        let mut staged = nothing.clone();
        staged.index = published.clone();
        assert!(
            WorkspaceTransfer::create(project.join("staged"), "staged", &staged, &project).is_err()
        );

        // A commit of the task's own the host hasn't, and a file not committed: the send carries only those, built on
        // the published commit, which the worker fetched from its host.
        let home = fixture.path().join("home");
        run_git(fixture.path(), &["clone", "--quiet", &url, "home"]).await?;
        fs::write(home.join("task.txt"), "Not pushed\n")?;
        run_git(&home, &["add", "task.txt"]).await?;
        let own = commit_in(&home, "The task's own").await?;
        fs::write(home.join("draft.txt"), "Not committed\n")?;
        run_git(&home, &["add", "draft.txt"]).await?;
        let tree = run_git(&home, &["write-tree"]).await?;
        let snapshot = run_git(
            &home,
            &[
                "-c",
                "user.name=Althar",
                "-c",
                "user.email=althar@localhost",
                "commit-tree",
                tree.trim(),
                "-p",
                &own,
                "-m",
                "Snapshot",
            ],
        )
        .await?;
        run_git(&home, &["update-ref", SNAPSHOT_REF, snapshot.trim()]).await?;
        let archive = fixture.path().join("thin.bundle");
        run_git(
            &home,
            &[
                "bundle",
                "create",
                archive.to_str().unwrap(),
                SNAPSHOT_REF,
                &format!("^{published}"),
            ],
        )
        .await?;
        let bytes = fs::read(&archive)?;
        let thin = AgentWorkspaceSource {
            size: bytes.len() as u32,
            sha256: ring::digest::digest(&SHA256, &bytes).as_ref().to_vec(),
            head: own.clone(),
            index: String::new(),
            remote: Some(remote),
        };
        // A fresh project's copy has none of the history: the fetch brings what the bundle builds on.
        let other = fixture.path().join("other");
        private_directory(&other)?;
        let mut second = WorkspaceTransfer::create(other.join("second"), "second", &thin, &other)?;
        second.put(&bytes)?;
        let checkout = second.install(&thin).await?;
        assert_eq!(
            run_git(&checkout, &["rev-parse", "HEAD"]).await?.trim(),
            own
        );
        assert_eq!(
            fs::read_to_string(checkout.join("task.txt"))?,
            "Not pushed\n"
        );
        assert_eq!(
            fs::read_to_string(checkout.join("draft.txt"))?,
            "Not committed\n"
        );

        // A host it can't read: git's words, and nothing made.
        let mut unreadable = thin.clone();
        unreadable.remote = Some(crate::wire::AgentRepositoryRemote {
            url: format!("{url}-gone"),
            have: vec![published],
            header: String::new(),
        });
        let third = fixture.path().join("third");
        private_directory(&third)?;
        let mut refused = WorkspaceTransfer::create(third.join("t"), "third", &unreadable, &third)?;
        refused.put(&bytes)?;
        let error = refused.install(&unreadable).await.unwrap_err();
        assert!(
            error.to_string().starts_with("This worker couldn't fetch"),
            "{error}"
        );
        assert!(!third.join("t").exists());
        Ok(())
    }

    #[tokio::test]
    async fn stages_an_authenticated_bundle_and_exports_worker_commits_and_dirty_files()
    -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let source = fixture.path().join("source");
        private_directory(&source)?;
        run_git(
            &source,
            &["init", "--quiet", "--template=", "--object-format=sha1"],
        )
        .await?;
        fs::write(source.join("README.md"), "Home\n")?;
        run_git(&source, &["add", "README.md"]).await?;
        let author = [
            "-c",
            "user.name=Worker",
            "-c",
            "user.email=worker@althar.test",
        ];
        let mut commit = author.to_vec();
        commit.extend(["commit", "--quiet", "-m", "Base"]);
        run_git(&source, &commit).await?;
        let head = run_git(&source, &["rev-parse", "HEAD"])
            .await?
            .trim()
            .to_owned();
        let tree = run_git(&source, &["rev-parse", "HEAD^{tree}"])
            .await?
            .trim()
            .to_owned();
        let mut snapshot = author.to_vec();
        snapshot.extend(["commit-tree", &tree, "-p", &head, "-m", "Snapshot"]);
        let snapshot = run_git(&source, &snapshot).await?;
        run_git(&source, &["update-ref", SNAPSHOT_REF, snapshot.trim()]).await?;
        let archive = fixture.path().join("input.bundle");
        let archive_name = archive
            .to_str()
            .ok_or_else(|| invalid("The bundle path must be UTF-8"))?;
        run_git(&source, &["bundle", "create", archive_name, SNAPSHOT_REF]).await?;
        let bytes = fs::read(archive)?;
        let specification = AgentWorkspaceSource {
            size: bytes.len() as u32,
            head: head.clone(),
            sha256: ring::digest::digest(&SHA256, &bytes).as_ref().to_vec(),
            index: String::new(),
            remote: None,
        };
        let primary = format!("ws_{}", "1".repeat(32));
        let second = format!("ws_{}", "2".repeat(32));
        let entries = [
            AgentWorkspaceRepository {
                workspace_id: primary.clone(),
                directory: "api".into(),
                source: Some(specification.clone()),
            },
            AgentWorkspaceRepository {
                workspace_id: second.clone(),
                directory: "web".into(),
                source: Some(specification.clone()),
            },
        ];
        let grouped = fixture.path().join("project").join("grouped");
        {
            let plan = WorkspaceSet::new(grouped.clone(), "bad-group", &primary, &entries)?;
            let mut transfers = plan.uploads(&entries)?.into_iter();
            let (mut first, spec) = transfers
                .next()
                .ok_or_else(|| invalid("Missing first repo"))?;
            first.put(&bytes)?;
            first.install(spec).await?;
            let (mut wrong, spec) = transfers
                .next()
                .ok_or_else(|| invalid("Missing second repo"))?;
            wrong.put(&vec![0; bytes.len()])?;
            assert!(wrong.install(spec).await.is_err());
            assert!(!grouped.exists());
        }
        let plan = WorkspaceSet::new(grouped.clone(), "good-group", &primary, &entries)?;
        for (mut transfer, spec) in plan.uploads(&entries)? {
            transfer.put(&bytes)?;
            transfer.install(spec).await?;
            assert!(!grouped.exists());
        }
        let workspace = plan.publish()?;
        assert_eq!(
            workspace.checkout(&primary),
            Some(grouped.join("api").as_path())
        );
        assert_eq!(
            workspace.checkout(&second),
            Some(grouped.join("web").as_path())
        );
        assert!(workspace.checkout("").is_none());
        assert_eq!(fs::read_to_string(grouped.join("web/README.md"))?, "Home\n");
        let destination = fixture.path().join("project").join("attempt");
        let project = fixture.path().join("project");
        let mut bad_transfer =
            WorkspaceTransfer::create(destination.clone(), "bad", &specification, &project)?;
        bad_transfer.put(&vec![0; bytes.len()])?;
        assert!(bad_transfer.install(&specification).await.is_err());
        assert!(!destination.exists());
        let mut transfer =
            WorkspaceTransfer::create(destination, "good", &specification, &project)?;
        for chunk in bytes.chunks(128) {
            transfer.put(chunk)?;
        }
        let worker = transfer.install(&specification).await?;
        assert_eq!(fs::read_to_string(worker.join("README.md"))?, "Home\n");
        let push = Command::new("/usr/bin/git")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args([
                "-c",
                "protocol.file.allow=always",
                "push",
                source
                    .to_str()
                    .ok_or_else(|| invalid("Source path must be UTF-8"))?,
                "HEAD:refs/heads/from-worker",
            ])
            .current_dir(&worker)
            .output()
            .await?;
        assert!(!push.status.success());
        assert!(
            String::from_utf8_lossy(&push.stderr)
                .contains("Publish this task from its Althar home.")
        );
        fs::write(worker.join("README.md"), "On the worker\n")?;
        run_git(&worker, &["add", "README.md"]).await?;
        run_git(&worker, &commit).await?;
        fs::write(worker.join("draft.txt"), "Unsaved in Git\n")?;
        fs::write(worker.join("stage.txt"), "Staged by the worker\n")?;
        run_git(&worker, &["add", "stage.txt"]).await?;
        let staged = run_git(&worker, &["write-tree"]).await?;
        fs::write(worker.join("stage.txt"), "Working file on the worker\n")?;
        let large = CheckpointLimits::of(true);
        let update = workspace_patch(&worker, "check", &tree, &head, true, large).await?;
        let (index_tree, index_patch) = update.index.as_ref().expect("Requested staged tree");
        let index_patch = index_patch.bytes()?;
        let patch = update.patch.bytes()?;
        assert_eq!(index_tree, staged.trim());
        assert!(String::from_utf8_lossy(&index_patch).contains("+Staged by the worker"));
        assert!(!String::from_utf8_lossy(&index_patch).contains("Working file on the worker"));
        assert!(String::from_utf8_lossy(&patch).contains("+Working file on the worker"));
        assert_eq!(run_git(&worker, &["write-tree"]).await?, staged);
        assert!(String::from_utf8_lossy(&patch).contains("+On the worker"));
        assert!(String::from_utf8_lossy(&patch).contains("+Unsaved in Git"));
        assert!(update.commits.size > 0 && !update.commits.bytes()?.is_empty());
        assert_eq!(
            update.head,
            run_git(&worker, &["rev-parse", "HEAD"]).await?.trim()
        );
        drop(update);
        assert_eq!(
            run_git(&worker, &["status", "--porcelain"]).await?.trim(),
            "AM stage.txt\n?? draft.txt"
        );

        fs::write(worker.join(".gitignore"), "ignored.txt\n")?;
        fs::write(worker.join("ignored.txt"), "Forced into the index\n")?;
        run_git(&worker, &["add", "-f", "ignored.txt"]).await?;
        fs::write(worker.join("ignored.txt"), "New working contents\n")?;
        let copied = workspace_patch(&worker, "copy", &tree, &head, true, large).await?;
        let (_, index_patch) = copied.index.as_ref().expect("Requested staged tree");
        assert!(String::from_utf8_lossy(&index_patch.bytes()?).contains("+Forced into the index"));
        assert!(String::from_utf8_lossy(&copied.patch.bytes()?).contains("+New working contents"));
        drop(copied);

        // What its own .git/info/exclude keeps out stays out of the checkpoint, as its home's Git keeps it out.
        fs::create_dir_all(worker.join(".git/info"))?;
        fs::write(worker.join(".git/info/exclude"), "kept-out.txt\n")?;
        fs::write(worker.join("kept-out.txt"), "Not the project's\n")?;
        let excluded = workspace_patch(&worker, "exclude", &tree, &head, false, large).await?;
        let excluded_patch = String::from_utf8_lossy(&excluded.patch.bytes()?).into_owned();
        assert!(!excluded_patch.contains("kept-out.txt"));
        assert!(excluded_patch.contains("+Unsaved in Git"));
        drop(excluded);
        fs::remove_file(worker.join("kept-out.txt"))?;

        // More than an older home takes: said, with what to do, and the changes stay.
        // Bytes Git can't pack smaller, as a build's output is.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let noise: Vec<u8> = (0..17 * 1024 * 1024)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 32) as u8
            })
            .collect();
        fs::write(worker.join("large.bin"), noise)?;
        let refused = match workspace_patch(
            &worker,
            "older",
            &tree,
            &head,
            false,
            CheckpointLimits::of(false),
        )
        .await
        {
            Ok(_) => panic!("An older home takes at most 16 MB of uncommitted changes"),
            Err(error) => error,
        };
        assert_eq!(refused.kind(), io::ErrorKind::FileTooLarge);
        assert!(refused.to_string().contains("Update Althar on the home"));
        assert!(worker.join("large.bin").exists());
        let taken = workspace_patch(&worker, "newer", &tree, &head, false, large).await?;
        assert!(taken.patch.size > 16 * 1024 * 1024);
        Ok(())
    }

    /// A task's checkout from a real code host, with this computer's own git sign-in, as a worker makes one with nothing
    /// sent from its home. Run where it's signed in, naming the repository:
    /// `ALTHAR_REMOTE_URL=https://github.com/owner/repo.git cargo test -p althar-worker real_code_host -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "reaches a real code host with this computer's own sign-in"]
    async fn makes_a_checkout_from_a_real_code_host() -> io::Result<()> {
        let url = std::env::var("ALTHAR_REMOTE_URL")
            .map_err(|_| io::Error::other("Name the repository in ALTHAR_REMOTE_URL."))?;
        if let Err(problem) = crate::agent_remote::check(&url, "").await {
            println!("check: can't fetch {url}: {problem}");
            return Err(io::Error::other(problem));
        }
        println!("check: fetches {url}");
        let listed = Command::new("git")
            .args(["ls-remote", "--", &url, "HEAD"])
            .output()
            .await?;
        let head = String::from_utf8_lossy(&listed.stdout)
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        let fixture = tempfile::tempdir()?;
        let project = fixture.path().join("project");
        private_directory(&project)?;
        let source = AgentWorkspaceSource {
            size: 0,
            sha256: Vec::new(),
            head: head.clone(),
            index: String::new(),
            remote: Some(crate::wire::AgentRepositoryRemote {
                url: url.clone(),
                have: vec![head.clone()],
                header: String::new(),
            }),
        };
        let started = std::time::Instant::now();
        let transfer = WorkspaceTransfer::create(project.join("task"), "task", &source, &project)?;
        let checkout = transfer.install(&source).await?;
        println!(
            "checkout: {} in {:?}",
            checkout.display(),
            started.elapsed()
        );
        assert_eq!(
            run_git(&checkout, &["rev-parse", "HEAD"]).await?.trim(),
            head
        );
        println!(
            "HEAD {head}, origin {}",
            run_git(&checkout, &["remote", "get-url", "origin"])
                .await?
                .trim()
        );
        println!(
            "{} files",
            run_git(&checkout, &["ls-files"]).await?.lines().count()
        );
        Ok(())
    }
}
