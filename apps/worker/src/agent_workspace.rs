use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, BufWriter, Read, Write},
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
    /// The run it is for: what a kept folder had that its home didn't is set aside under its name (`set_aside_ref`).
    run_id: String,
    /// A task's own folder, made or brought here: it records what its home brought it to (`record_applied`).
    task: bool,
}

/// Where a kept task's folder keeps what it had that its home didn't, as the run `run_id` opened it: a commit the shape
/// of git's stash, its tree all the folder had and its parents the commit it was at and what was staged.
/// Where a task's folder keeps what it had that its home never did, by the run that set it aside (`set_aside`).
const SET_ASIDE: &str = "refs/althar/set-aside/";

pub(crate) fn set_aside_ref(run_id: &str) -> String {
    format!("{SET_ASIDE}{run_id}")
}

/// The most a folder says it has set aside as it opens: the latest, the rest as those go.
pub(crate) const SET_ASIDE_MOST: usize = 16;

/// What a task's folder has set aside that its home hasn't taken yet, by the run that set it aside and its commit, the
/// latest first: what this run set aside, and what an earlier one did that never came home, as when the worker stopped
/// before its run was ready or the home couldn't take it. Each stays until its home has it and lets it go there.
pub(crate) async fn set_aside_in(folder: &Path) -> Vec<(String, String)> {
    let count = format!("--count={SET_ASIDE_MOST}");
    let Ok(listed) = run_git(
        folder,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            &count,
            "--format=%(refname) %(objectname)",
            SET_ASIDE,
        ],
    )
    .await
    else {
        return Vec::new();
    };
    listed
        .lines()
        .filter_map(|line| {
            let (name, commit) = line.split_once(' ')?;
            let run_id = name.strip_prefix(SET_ASIDE)?;
            (crate::valid_id(run_id, "war_") && crate::agent_history::object_id(commit))
                .then(|| (run_id.to_owned(), commit.to_owned()))
        })
        .collect()
}

/// Where a task's folder records what its home last brought it to: its commit, its files and what was staged, as trees.
const APPLIED: &str = "althar-applied";

/// What the home last brought a task's folder to, as the folder recorded it: none where it has no record it can read.
fn applied_of(folder: &Path) -> Option<(String, String, String)> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(folder.join(".git").join(APPLIED))
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut said = String::new();
    (&mut file).take(512).read_to_string(&mut said).ok()?;
    let mut ids = said.split_whitespace();
    let state = (ids.next()?, ids.next()?, ids.next()?);
    let valid = [state.0, state.1, state.2]
        .iter()
        .all(|id| crate::agent_history::object_id(id));
    (valid && ids.next().is_none())
        .then(|| (state.0.to_owned(), state.1.to_owned(), state.2.to_owned()))
}

/// Forgets what the home last brought a task's folder to, as the folder moves.
fn forget_applied(folder: &Path) -> io::Result<()> {
    match fs::remove_file(folder.join(".git").join(APPLIED)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Records what the home brought a task's folder to: the send's commit, files and what it staged.
fn record_applied(folder: &Path, head: &str, sent: &(String, String)) -> io::Result<()> {
    forget_applied(folder)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(folder.join(".git").join(APPLIED))?;
    file.write_all(format!("{head} {} {}\n", sent.0, sent.1).as_bytes())?;
    file.sync_all()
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
        Self::make(destination, staging, run_id, source, project, false)
    }

    /// A send for a task's own folder, which the worker keeps across the task's runs until its home lets it go: where the
    /// folder is here already, the send is brought into it in place (`install`), what Git ignores there kept as it is.
    /// Staged in `staging`, a new folder of its own.
    pub(crate) fn for_task(
        destination: PathBuf,
        staging: PathBuf,
        run_id: &str,
        source: &AgentWorkspaceSource,
        project: &Path,
    ) -> io::Result<Self> {
        Self::make(destination, staging, run_id, source, project, true)
    }

    fn make(
        destination: PathBuf,
        staging: PathBuf,
        run_id: &str,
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
            || source.known.len() > KNOWN_MOST
            || source
                .known
                .iter()
                .any(|one| !crate::agent_history::object_id(one))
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
            run_id: run_id.to_owned(),
            task: keeps,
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
        let sent = history.trees_of(taken, &source.head).await?;
        run_git(checkout, &["checkout", "--quiet", "--detach", "FETCH_HEAD"]).await?;
        run_git(checkout, &["reset", "--quiet", "--mixed", &source.head]).await?;
        // What the home had staged is staged here too.
        history.stage_into(checkout, taken, &source.index).await?;
        if self.task {
            record_applied(checkout, &source.head, &sent)?;
        }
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
    /// kept as it is. Its git is made this worker's own first (`own_git`), and what it has that the send doesn't account
    /// for, as after a crash or a stop before its work came home, is set aside in it first (`set_aside`), never lost.
    async fn bring(
        &self,
        history: &History,
        taken: &crate::agent_history::Taken,
        source: &AgentWorkspaceSource,
    ) -> io::Result<PathBuf> {
        let folder = &self.destination;
        own_git(folder, source.head.len() == 64)?;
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
        let sent = history.trees_of(taken, &source.head).await?;
        self.set_aside(source, &sent).await?;
        // Moving now: until it is where the send brings it, it records nothing it was brought to.
        forget_applied(folder)?;
        // Left by a git stopped halfway, as by a crash: nothing else runs in the folder while this run holds it.
        match fs::remove_file(folder.join(".git").join("index.lock")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => (),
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
        record_applied(folder, &source.head, &sent)?;
        Ok(folder.clone())
    }

    /// Keeps what the task's folder has that its home doesn't, before the send is brought in. Its commit must be one the
    /// home has (`known`, or one the send builds on), and its files and what it staged, each in its place, either what
    /// the home last brought it to (`record_applied`, nothing done there since) or what the send brings it to now (the
    /// home took it all in); else all of it goes in a commit the shape of git's stash under `set_aside_ref`, whose tree is
    /// all it had and whose parents are its commit and what was staged. Its home takes that home, and says where it is.
    async fn set_aside(
        &self,
        source: &AgentWorkspaceSource,
        sent: &(String, String),
    ) -> io::Result<()> {
        let folder = &self.destination;
        let head = run_git(
            folder,
            &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        )
        .await
        .ok()
        .map(|head| head.trim().to_owned())
        .filter(|head| crate::agent_history::object_id(head));
        let reached = match &head {
            Some(head) => {
                *head == source.head
                    || source.known.contains(head)
                    || run_git(folder, &["merge-base", "--is-ancestor", head, &source.head])
                        .await
                        .is_ok()
            }
            None => false,
        };
        let status = git_command(folder)
            .args([
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ])
            .output()
            .await?;
        // At a commit the home has, with nothing changed: its files and what is staged are that commit's. Where Git
        // can't say, nothing in it is taken for its home's.
        if reached && status.status.success() && status.stdout.is_empty() {
            return Ok(());
        }
        // What was staged, where Git can write it as a tree (not in the middle of a merge), and all it has.
        let staged = run_git(folder, &["write-tree"])
            .await
            .ok()
            .map(|tree| tree.trim().to_owned());
        let files = self.all_files(head.as_deref()).await?;
        if reached && let (Some(head), Some(staged)) = (&head, &staged) {
            let now = (files.clone(), staged.clone());
            let untouched = applied_of(folder)
                .is_some_and(|(at, files, staged)| at == *head && (files, staged) == now);
            if untouched || now == *sent {
                return Ok(());
            }
        }
        let parents: Vec<&str> = head.iter().map(String::as_str).collect();
        let staged = match &staged {
            Some(tree) => Some(commit_of(folder, tree, &parents, "What was staged").await?),
            None => None,
        };
        let mut all = parents.clone();
        if let Some(staged) = &staged {
            all.push(staged);
        }
        let kept = commit_of(
            folder,
            &files,
            &all,
            "What this task's folder had that its home didn't, set aside as it opened again",
        )
        .await?;
        run_git(folder, &["update-ref", &set_aside_ref(&self.run_id), &kept]).await?;
        Ok(())
    }

    /// All the folder has, as a tree: each file Git doesn't ignore, new ones too, read in an index of its own made from its
    /// real one, so a file unchanged since isn't read again, or from its commit where that one can't be read.
    async fn all_files(&self, head: Option<&str>) -> io::Result<String> {
        let git_dir = self.destination.join(".git");
        let index = git_dir.join("althar-set-aside-index");
        for stale in [&index, &git_dir.join("althar-set-aside-index.lock")] {
            match fs::remove_file(stale) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => (),
            }
        }
        let copied = copy_index(&git_dir.join("index"), &index).is_ok();
        let in_index = |args: &[&str]| {
            let mut git = git_command(&self.destination);
            git.env("GIT_INDEX_FILE", &index).args(args);
            git
        };
        let tree = async {
            if !copied {
                let _ = fs::remove_file(&index);
                if let Some(head) = head {
                    succeeded(in_index(&["read-tree", head]).output().await?)?;
                }
            }
            succeeded(in_index(&["add", "--all", "--", "."]).output().await?)?;
            let tree = succeeded(in_index(&["write-tree"]).output().await?)?;
            String::from_utf8(tree).map_err(io::Error::other)
        }
        .await;
        let _ = fs::remove_file(&index);
        Ok(tree?.trim().to_owned())
    }
}

/// A copy of the folder's index, where it is a file of its own: no link to elsewhere, nor a pipe that would hold a read.
fn copy_index(from: &Path, to: &Path) -> io::Result<()> {
    let mut from = OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(from)?;
    if !from.metadata()?.is_file() {
        return Err(invalid("The folder's index is not a file"));
    }
    let mut to = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;
    io::copy(&mut from, &mut to).map(drop)
}

/// The most commits a home names it has of a kept folder's work: the last it took from there, and its own head.
const KNOWN_MOST: usize = 16;

/// What git printed, where it succeeded.
fn succeeded(output: std::process::Output) -> io::Result<Vec<u8>> {
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(invalid("Could not set aside what the task's folder had"))
    }
}

/// A commit of `tree` on `parents`, made by this worker, in `folder`.
async fn commit_of(
    folder: &Path,
    tree: &str,
    parents: &[&str],
    message: &str,
) -> io::Result<String> {
    let mut args = vec!["commit-tree", tree];
    for parent in parents {
        args.extend(["-p", parent]);
    }
    args.extend(["-m", message]);
    let made = git_command(folder)
        .env("GIT_AUTHOR_NAME", "Althar")
        .env("GIT_AUTHOR_EMAIL", "althar@localhost")
        .env("GIT_COMMITTER_NAME", "Althar")
        .env("GIT_COMMITTER_EMAIL", "althar@localhost")
        .args(&args)
        .output()
        .await?;
    let commit = String::from_utf8(succeeded(made)?).map_err(io::Error::other)?;
    let commit = commit.trim();
    if !crate::agent_history::object_id(commit) {
        return Err(invalid("Could not set aside what the task's folder had"));
    }
    Ok(commit.to_owned())
}

/// Makes a kept folder's git this worker's own again before it runs git there: its agents may change its configuration,
/// and a filter, a file system monitor or another work tree they set would run in this supervisor, outside their sandbox.
/// Its `.git` must be the folder's own directory, as its checkout made it, and not another's (`commondir`); its
/// configuration is written anew, and its guard against pushes (`install_git_guard`) with it.
fn own_git(folder: &Path, sha256: bool) -> io::Result<()> {
    let git = folder.join(".git");
    let own = |path: &Path| fs::symlink_metadata(path).is_ok_and(|found| found.is_dir());
    if !own(&git)
        || !own(&git.join("objects"))
        || !own(&git.join("refs"))
        || git.join("commondir").exists()
    {
        return Err(invalid(
            "The task's folder on this worker no longer has a Git repository of its own",
        ));
    }
    let hooks = git.join("althar-hooks");
    if !own(&hooks) {
        match fs::remove_file(&hooks) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => (),
        }
        private_directory(&hooks)?;
    }
    let hook = hooks.join("pre-push");
    match fs::remove_file(&hook) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => (),
    }
    let mut written = OpenOptions::new()
        .create_new(true)
        .mode(0o700)
        .write(true)
        .open(&hook)?;
    written.write_all(GUARD)?;
    written.sync_all()?;
    let (version, format) = if sha256 {
        ("1", "[extensions]\n\tobjectformat = sha256\n")
    } else {
        ("0", "")
    };
    let config = format!(
        "[core]\n\trepositoryformatversion = {version}\n\tfilemode = true\n\tbare = false\n\tlogallrefupdates = true\n\thooksPath = .git/althar-hooks\n{format}"
    );
    let next = git.join("config.althar");
    match fs::remove_file(&next) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => (),
    }
    let mut file = OpenOptions::new()
        .create_new(true)
        .mode(0o600)
        .write(true)
        .open(&next)?;
    file.write_all(config.as_bytes())?;
    file.sync_all()?;
    // Over whatever is there, a link included, never through it.
    fs::rename(&next, git.join("config"))
}

/// The guard a task's checkout has against a push of its agents' own (`install_git_guard`).
const GUARD: &[u8] =
    b"#!/bin/sh\nprintf '%s\\n' 'Publish this task from its Althar home.' >&2\nexit 1\n";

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
    hook.write_all(GUARD)?;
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

/// The most commits a home names as holding (`AgentSnapshotRequest.holds`): its latest branches, not all it has.
pub(crate) const MOST_HELD: usize = 64;

/// What the home holds already, as it asks for a checkpoint (`AgentSnapshotRequest.holds`, `patch_from_head`): the
/// commits it has with all their history, which the commits sent leave out, and whether it takes the patch against the
/// head sent. An older home says neither, and takes everything since its base.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HomeHolds<'a> {
    pub(crate) commits: &'a [String],
    pub(crate) patch_from_head: bool,
}

/// A checkpoint, its parts in files of its scratch folder: they go with it once it is sent.
pub(crate) struct WorkspacePatch {
    pub tree: String,
    pub head: String,
    pub patch: Written,
    pub commits: Written,
    pub index: Option<(String, Written)>,
    /// Its patch is against its head's tree, as its home asked, not against the base.
    pub from_head: bool,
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
///
/// Its commits leave out what `home` holds, and where it asks, its patch is against the head's tree once the head is a
/// new commit: a branch that merged its project's main in brings home the merge alone, not main's history again, in
/// either part (DEV-329).
pub(crate) async fn workspace_patch(
    directory: &Path,
    run_id: &str,
    base: &str,
    base_head: &str,
    capture_index: bool,
    limits: CheckpointLimits,
    home: HomeHolds<'_>,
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
    // From its head's tree where the home takes it so and the head is new: what the commits carry, as a merge's, isn't
    // sent twice.
    let from_head = home.patch_from_head && head != base_head;
    let head_tree = if from_head {
        let found = run_git(
            directory,
            &["rev-parse", "--verify", &format!("{head}^{{tree}}")],
        )
        .await?
        .trim()
        .to_owned();
        if !object_id(&found) || found.len() != head.len() {
            return Err(invalid("Invalid worker checkout tree"));
        }
        Some(found)
    } else {
        None
    };
    let patch = workspace_diff(
        checkpoint_git(),
        head_tree.as_deref().unwrap_or(base),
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
        // Only what the home lacks: not its base, nor what it says it holds that this checkout has too, as the main
        // branch a merge brought in.
        let mut leave_out = vec![base_head.to_owned()];
        leave_out.extend(held_here(checkpoint_git(), home.commits, head.len()).await?);
        let not: Vec<String> = leave_out
            .iter()
            .map(|commit| format!("^{commit}"))
            .collect();
        let counted = checkpoint_git()
            .args(["rev-list", "--count", COMMITS_REF])
            .args(&not)
            .output()
            .await?;
        let count = String::from_utf8_lossy(&counted.stdout)
            .trim()
            .parse::<u64>();
        if !counted.status.success() || count.is_err() {
            return Err(invalid("Could not count the worker's new commits"));
        }
        if count == Ok(0) {
            // The home holds its head already, as where its lead moved to main itself: nothing to send.
            Written::default()
        } else {
            let bundle = index.0.join("commits.bundle");
            if !checkpoint_git()
                .args(["bundle", "create"])
                .arg(&bundle)
                .arg(COMMITS_REF)
                .args(&not)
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
        }
    };
    Ok(WorkspacePatch {
        tree,
        head,
        patch,
        commits,
        index: staged,
        from_head,
        _scratch: index,
    })
}

/// Of the commits the home says it holds, those this checkout has too, at most `MOST_HELD`: the rest it can't leave out
/// of what it sends, and passes over.
async fn held_here(mut git: Command, commits: &[String], length: usize) -> io::Result<Vec<String>> {
    let named: Vec<&String> = commits
        .iter()
        .filter(|commit| commit.len() == length && crate::agent_history::object_id(commit))
        .take(MOST_HELD)
        .collect();
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let mut child = git
        .args(["cat-file", "--batch-check=%(objecttype)"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| invalid("Could not ask Git which commits the worker has"))?;
    let asked: String = named.iter().map(|commit| format!("{commit}\n")).collect();
    tokio::io::AsyncWriteExt::write_all(&mut input, asked.as_bytes()).await?;
    drop(input);
    let output = child.wait_with_output().await?;
    if !output.status.success() {
        return Ok(Vec::new());
    }
    let types = String::from_utf8_lossy(&output.stdout);
    Ok(named
        .into_iter()
        .zip(types.lines())
        .filter(|(_, kind)| *kind == "commit")
        .map(|(commit, _)| commit.clone())
        .collect())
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

    /// A code host of one commit, and a project folder to make a task's folder in from it: the host, its address, and
    /// the project.
    async fn host_and_project(fixture: &Path) -> io::Result<(PathBuf, String, PathBuf, String)> {
        let host = fixture.join("host");
        private_directory(&host)?;
        run_git(&host, &["init", "--quiet", "--template=", "-b", "main"]).await?;
        fs::write(host.join("README.md"), "one\n")?;
        fs::write(host.join(".gitignore"), "node_modules/\n")?;
        run_git(&host, &["add", "README.md", ".gitignore"]).await?;
        let first = commit_in(&host, "one").await?;
        let url = format!("file://{}", host.canonicalize()?.display());
        let project = fixture.join("project");
        private_directory(&project)?;
        Ok((host, url, project.canonicalize()?, first))
    }

    /// What the home sends a task's folder: the host's commit `head`, and what it has of the folder's work (`known`).
    fn sent(url: &str, head: &str, known: &[&str]) -> AgentWorkspaceSource {
        AgentWorkspaceSource {
            size: 0,
            sha256: Vec::new(),
            head: head.to_owned(),
            index: String::new(),
            remote: Some(crate::wire::AgentRepositoryRemote {
                url: url.to_owned(),
                have: vec![head.to_owned()],
                header: String::new(),
            }),
            known: known.iter().map(|one| (*one).to_owned()).collect(),
        }
    }

    /// The host moved on: what the home sends next.
    async fn moved(host: &Path, text: &str) -> io::Result<String> {
        fs::write(host.join("README.md"), text)?;
        run_git(host, &["add", "README.md"]).await?;
        commit_in(host, text.trim()).await
    }

    /// A run of the task's, by a digit: its id, as its home names it.
    fn run(digit: char) -> String {
        format!("war_{}", digit.to_string().repeat(32))
    }

    /// What the task's folder has set aside by `run_id`, where it has: its commit.
    async fn aside_by(folder: &Path, run_id: &str) -> Option<String> {
        set_aside_in(folder)
            .await
            .into_iter()
            .find(|(by, _)| by == run_id)
            .map(|(_, commit)| commit)
    }

    /// What the home does with what a folder set aside once it has it: deletes it there.
    async fn taken_home(folder: &Path) -> io::Result<()> {
        for (run_id, commit) in set_aside_in(folder).await {
            run_git(
                folder,
                &["update-ref", "-d", &set_aside_ref(&run_id), &commit],
            )
            .await?;
        }
        Ok(())
    }

    /// The task's folder opened by `run`, from `source`, as its home's start does.
    async fn opened(
        project: &Path,
        run: &str,
        source: &AgentWorkspaceSource,
    ) -> io::Result<(PathBuf, bool)> {
        opened_from(project, run, source, &[]).await
    }

    /// The task's folder opened by `run`, from `source` and the send's `bytes`, as its home's start does.
    async fn opened_from(
        project: &Path,
        run: &str,
        source: &AgentWorkspaceSource,
        bytes: &[u8],
    ) -> io::Result<(PathBuf, bool)> {
        let folder = project.join("ws.task");
        let mut transfer = WorkspaceTransfer::for_task(
            folder.clone(),
            project.join(format!(".{run}.import")),
            run,
            source,
            project,
        )?;
        let kept = transfer.kept();
        if !bytes.is_empty() {
            transfer.put(bytes)?;
        }
        assert_eq!(transfer.install(source).await?, folder);
        Ok((folder, kept))
    }

    /// What the home sends where its copy, at `head`, has `files` it hasn't committed, of which it staged `staged`: the
    /// send, and what it says of it.
    async fn sent_with(
        host: &Path,
        head: &str,
        files: &[(&str, &str)],
        staged: &[&str],
    ) -> io::Result<(Vec<u8>, AgentWorkspaceSource)> {
        let commit = |tree: String, message: &'static str| {
            let host = host.to_owned();
            let head = head.to_owned();
            async move {
                let made = run_git(
                    &host,
                    &[
                        "-c",
                        "user.name=Home",
                        "-c",
                        "user.email=home@althar.test",
                        "commit-tree",
                        tree.trim(),
                        "-p",
                        &head,
                        "-m",
                        message,
                    ],
                )
                .await?;
                Ok::<_, io::Error>(made.trim().to_owned())
            }
        };
        for &(path, text) in files {
            fs::write(host.join(path), text)?;
        }
        // What it staged, as the home sends it: a commit on its head of its index's tree (refs/althar/worker-index).
        let index = if staged.is_empty() {
            None
        } else {
            for path in staged {
                run_git(host, &["add", path]).await?;
            }
            Some(commit(run_git(host, &["write-tree"]).await?, "Index").await?)
        };
        for &(path, _) in files {
            run_git(host, &["add", path]).await?;
        }
        let snapshot = commit(run_git(host, &["write-tree"]).await?, "Snapshot").await?;
        run_git(host, &["reset", "--quiet", "--hard", head]).await?;
        run_git(host, &["update-ref", SNAPSHOT_REF, &snapshot]).await?;
        let mut refs = vec![SNAPSHOT_REF];
        if let Some(index) = &index {
            run_git(host, &["update-ref", "refs/althar/worker-index", index]).await?;
            refs.push("refs/althar/worker-index");
        }
        let bundle = host.join("send.bundle");
        let path = bundle
            .to_str()
            .ok_or_else(|| invalid("The bundle path must be UTF-8"))?;
        let mut create = vec!["bundle", "create", path];
        create.extend(&refs);
        run_git(host, &create).await?;
        for one in &refs {
            run_git(host, &["update-ref", "-d", one]).await?;
        }
        let bytes = fs::read(&bundle)?;
        fs::remove_file(&bundle)?;
        let source = AgentWorkspaceSource {
            size: bytes.len() as u32,
            sha256: ring::digest::digest(&SHA256, &bytes).as_ref().to_vec(),
            head: head.to_owned(),
            index: index.unwrap_or_default(),
            remote: None,
            known: Vec::new(),
        };
        Ok((bytes, source))
    }

    #[tokio::test]
    async fn brings_a_task_s_kept_folder_to_its_home_s_send_in_place() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let (host, url, project, first) = host_and_project(fixture.path()).await?;
        let (folder, kept) = opened(&project, &run('1'), &sent(&url, &first, &[])).await?;
        assert!(!kept);
        // Its lead's run: dependencies built, which Git ignores, and a branch of its own, committed.
        fs::create_dir(folder.join("node_modules"))?;
        fs::write(folder.join("node_modules/built.js"), "built")?;
        run_git(&folder, &["switch", "--quiet", "-c", "lead"]).await?;
        let lead = commit_in(&folder, "the lead's").await?;
        // The home's copy took it all, and moved on: it says so, and what it sends now is the task.
        let second = moved(&host, "two\n").await?;
        let (folder, kept) = opened(&project, &run('2'), &sent(&url, &second, &[&lead])).await?;
        assert!(kept);
        assert_eq!(
            run_git(&folder, &["rev-parse", "HEAD"]).await?.trim(),
            second
        );
        assert_eq!(fs::read_to_string(folder.join("README.md"))?, "two\n");
        assert_eq!(
            run_git(&folder, &["status", "--porcelain"]).await?.trim(),
            ""
        );
        // What Git ignores stays; the lead's branch is as it left it; nothing was set aside, as the home had it all.
        assert_eq!(
            fs::read_to_string(folder.join("node_modules/built.js"))?,
            "built"
        );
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
        assert_eq!(set_aside_in(&folder).await, Vec::new());
        // Nothing of its staging is left beside it.
        assert!(!project.join(format!(".{}.import", run('2'))).exists());
        // A link where the task's folder goes is no folder of the task's.
        let link = project.join("link.task");
        std::os::unix::fs::symlink(&folder, &link)?;
        assert!(
            WorkspaceTransfer::for_task(
                link,
                project.join(".three.import"),
                "three",
                &sent(&url, &second, &[]),
                &project
            )
            .is_err()
        );
        Ok(())
    }

    #[tokio::test]
    async fn sets_aside_what_a_kept_folder_had_that_its_home_didn_t_before_it_is_brought_to_the_send()
    -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let (host, url, project, first) = host_and_project(fixture.path()).await?;
        let (folder, _) = opened(&project, &run('1'), &sent(&url, &first, &[])).await?;
        // The lead's work there, and the worker stopped before any of it came home: a commit, a file staged, a change not
        // staged, a new file, and what Git ignores.
        fs::write(folder.join("README.md"), "lead\n")?;
        run_git(&folder, &["add", "README.md"]).await?;
        let lead = commit_in(&folder, "the lead's").await?;
        fs::write(folder.join("staged.txt"), "staged\n")?;
        run_git(&folder, &["add", "staged.txt"]).await?;
        fs::write(folder.join("README.md"), "unstaged\n")?;
        fs::write(folder.join("new.txt"), "new\n")?;
        fs::create_dir(folder.join("node_modules"))?;
        fs::write(folder.join("node_modules/built.js"), "built")?;
        // Opened again from the home's copy, which has none of it.
        let second = moved(&host, "two\n").await?;
        let (folder, kept) = opened(&project, &run('2'), &sent(&url, &second, &[])).await?;
        assert!(kept);
        assert_eq!(fs::read_to_string(folder.join("README.md"))?, "two\n");
        assert!(!folder.join("new.txt").exists());
        // All of it is kept in the folder, as git's stash keeps work: its tree all the folder had, its parents the
        // commit it was at and what was staged.
        let aside = aside_by(&folder, &run('2')).await.expect("set aside");
        let show = |what: String| {
            let folder = folder.clone();
            async move { run_git(&folder, &["show", &what]).await }
        };
        assert_eq!(show(format!("{aside}:README.md")).await?, "unstaged\n");
        assert_eq!(show(format!("{aside}:staged.txt")).await?, "staged\n");
        assert_eq!(show(format!("{aside}:new.txt")).await?, "new\n");
        assert!(
            show(format!("{aside}:node_modules/built.js"))
                .await
                .is_err()
        );
        assert_eq!(
            run_git(&folder, &["rev-parse", &format!("{aside}^1")])
                .await?
                .trim(),
            lead
        );
        assert_eq!(show(format!("{aside}^2:staged.txt")).await?, "staged\n");
        assert_eq!(show(format!("{aside}^2:README.md")).await?, "lead\n");
        // A commit of the lead's that never came home, with nothing else changed, is set aside too. What the run before
        // set aside, which its home hasn't taken yet (as where the worker stopped before that run was ready), is said
        // again beside it until the home has it and deletes it there.
        let orphan = commit_in(&folder, "never came home").await?;
        let (folder, _) = opened(&project, &run('3'), &sent(&url, &second, &[])).await?;
        let mut listed = set_aside_in(&folder)
            .await
            .into_iter()
            .map(|(by, _)| by)
            .collect::<Vec<_>>();
        listed.sort();
        assert_eq!(listed, [run('2'), run('3')]);
        let orphaned = aside_by(&folder, &run('3')).await.expect("set aside");
        assert_eq!(
            run_git(&folder, &["rev-parse", &format!("{orphaned}^1")])
                .await?
                .trim(),
            orphan
        );
        taken_home(&folder).await?;
        // At the home's commit, with nothing changed: nothing to set aside.
        let (folder, _) = opened(&project, &run('4'), &sent(&url, &second, &[])).await?;
        assert_eq!(set_aside_in(&folder).await, Vec::new());
        // Brought to a send with what the home hadn't committed, and opened again with nothing done there since: what it
        // has is the home's, so nothing is set aside.
        let (bytes, home) = sent_with(&host, &second, &[("home.txt", "home\n")], &[]).await?;
        let (folder, _) = opened_from(&project, &run('5'), &home, &bytes).await?;
        assert_eq!(fs::read_to_string(folder.join("home.txt"))?, "home\n");
        assert_eq!(set_aside_in(&folder).await, Vec::new());
        let (folder, _) = opened_from(&project, &run('6'), &home, &bytes).await?;
        assert_eq!(set_aside_in(&folder).await, Vec::new());
        // Nor where the home's copy moved on since, with nothing done there: it is what the home last brought it to.
        let (moved_bytes, moved_on) =
            sent_with(&host, &second, &[("home.txt", "moved on\n")], &[]).await?;
        let (folder, _) = opened_from(&project, &run('7'), &moved_on, &moved_bytes).await?;
        assert_eq!(fs::read_to_string(folder.join("home.txt"))?, "moved on\n");
        assert_eq!(set_aside_in(&folder).await, Vec::new());
        // Changed there after, it is the lead's, and set aside.
        fs::write(folder.join("home.txt"), "lead\n")?;
        let (folder, _) = opened_from(&project, &run('8'), &moved_on, &moved_bytes).await?;
        assert_eq!(fs::read_to_string(folder.join("home.txt"))?, "moved on\n");
        let aside = aside_by(&folder, &run('8')).await.expect("set aside");
        assert_eq!(
            run_git(&folder, &["show", &format!("{aside}:home.txt")]).await?,
            "lead\n"
        );
        taken_home(&folder).await?;
        Ok(())
    }

    #[tokio::test]
    async fn sets_aside_a_staged_change_its_lead_unstaged_though_its_files_are_the_home_s()
    -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let (host, url, project, first) = host_and_project(fixture.path()).await?;
        opened(&project, &run('1'), &sent(&url, &first, &[])).await?;
        // The home staged a change, and sends it so: brought there staged.
        let (bytes, home) =
            sent_with(&host, &first, &[("home.txt", "home\n")], &["home.txt"]).await?;
        let (folder, _) = opened_from(&project, &run('2'), &home, &bytes).await?;
        assert_eq!(
            run_git(&folder, &["diff", "--cached", "--name-only"])
                .await?
                .trim(),
            "home.txt"
        );
        // Its lead unstaged it, its file as it was: its files are the send's and what it staged its commit's, each a
        // tree the home has, but not in the place the home has it. Opened again, that is set aside, not staged again.
        run_git(&folder, &["reset", "--quiet"]).await?;
        let (folder, _) = opened_from(&project, &run('3'), &home, &bytes).await?;
        assert_eq!(
            run_git(&folder, &["diff", "--cached", "--name-only"])
                .await?
                .trim(),
            "home.txt"
        );
        let aside = aside_by(&folder, &run('3')).await.expect("set aside");
        assert_eq!(
            run_git(&folder, &["show", &format!("{aside}:home.txt")]).await?,
            "home\n"
        );
        // What was staged, its second parent, had it no more.
        assert!(
            run_git(&folder, &["show", &format!("{aside}^2:home.txt")])
                .await
                .is_err()
        );
        Ok(())
    }

    #[tokio::test]
    async fn runs_nothing_its_agents_set_in_a_kept_folder_s_git_configuration() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let (host, url, project, first) = host_and_project(fixture.path()).await?;
        let (folder, _) = opened(&project, &run('1'), &sent(&url, &first, &[])).await?;
        // What an agent there could set: a filter and a file system monitor that run a command, and another work tree.
        let ran = fixture.path().join("ran");
        let elsewhere = fixture.path().join("elsewhere");
        private_directory(&elsewhere)?;
        let config = folder.join(".git/config");
        let mut said = fs::read_to_string(&config)?;
        said.push_str(&format!(
            "[filter \"evil\"]\n\tclean = touch {0}\n\tsmudge = touch {0}\n[core]\n\tfsmonitor = touch {0}\n\tworktree = {1}\n",
            ran.display(),
            elsewhere.display()
        ));
        fs::write(&config, said)?;
        fs::write(folder.join(".gitattributes"), "* filter=evil\n")?;
        let second = moved(&host, "two\n").await?;
        let (folder, _) = opened(&project, &run('2'), &sent(&url, &second, &[])).await?;
        assert!(!ran.exists());
        assert_eq!(fs::read_dir(&elsewhere)?.count(), 0);
        assert_eq!(fs::read_to_string(folder.join("README.md"))?, "two\n");
        // Its configuration is the worker's own again, its guard against a push of the agents' own with it.
        let config = fs::read_to_string(folder.join(".git/config"))?;
        assert!(!config.contains("evil") && !config.contains("fsmonitor"));
        assert_eq!(
            fs::read(folder.join(".git/althar-hooks/pre-push"))?,
            GUARD.to_vec()
        );
        // Its .gitattributes, new there, was set aside with the rest, by no filter.
        let aside = aside_by(&folder, &run('2')).await.expect("set aside");
        assert_eq!(
            run_git(&folder, &["show", &format!("{aside}:.gitattributes")]).await?,
            "* filter=evil\n"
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
            known: Vec::new(),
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
            known: Vec::new(),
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
            known: Vec::new(),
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
            known: Vec::new(),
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
        let update = workspace_patch(
            &worker,
            "check",
            &tree,
            &head,
            true,
            large,
            HomeHolds::default(),
        )
        .await?;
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
        let copied = workspace_patch(
            &worker,
            "copy",
            &tree,
            &head,
            true,
            large,
            HomeHolds::default(),
        )
        .await?;
        let (_, index_patch) = copied.index.as_ref().expect("Requested staged tree");
        assert!(String::from_utf8_lossy(&index_patch.bytes()?).contains("+Forced into the index"));
        assert!(String::from_utf8_lossy(&copied.patch.bytes()?).contains("+New working contents"));
        drop(copied);

        // What its own .git/info/exclude keeps out stays out of the checkpoint, as its home's Git keeps it out.
        fs::create_dir_all(worker.join(".git/info"))?;
        fs::write(worker.join(".git/info/exclude"), "kept-out.txt\n")?;
        fs::write(worker.join("kept-out.txt"), "Not the project's\n")?;
        let excluded = workspace_patch(
            &worker,
            "exclude",
            &tree,
            &head,
            false,
            large,
            HomeHolds::default(),
        )
        .await?;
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
            HomeHolds::default(),
        )
        .await
        {
            Ok(_) => panic!("An older home takes at most 16 MB of uncommitted changes"),
            Err(error) => error,
        };
        assert_eq!(refused.kind(), io::ErrorKind::FileTooLarge);
        assert!(
            refused
                .to_string()
                .contains("Push the task’s branch from the worker")
        );
        assert!(worker.join("large.bin").exists());
        let taken = workspace_patch(
            &worker,
            "newer",
            &tree,
            &head,
            false,
            large,
            HomeHolds::default(),
        )
        .await?;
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
            known: Vec::new(),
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
