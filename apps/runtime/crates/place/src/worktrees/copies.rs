//! Copies of a project's repositories Althar keeps for an agent that only reads them, the coordinator's first
//! (packages/runtime/src/workspace/worktrees/coordinatorFolder.ts; ADR-058).
//!
//! A copy is a repository of its own: its git folder, made again each time, borrows the person's repository's objects to
//! read, and its only remote is a bare mirror Althar keeps beside the folder, out of the agent's reach, of the code
//! host's branches as that repository last fetched them, and this computer's tags. So the agent's `git fetch` and `git
//! tag` write only the copy, and reach no network, nor the person's checkout. Nothing it left in the git folder, its
//! config, hooks or refs, is ever read by Althar's own git.
//!
//! What a refresh removes is only the copy's own: a link or a file in its place, by itself; the `.git` in it, a link as
//! a link; and, of the person's repository, the record of a worktree that names the copy, and that the copy names.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_agents::paths::normalize;
use althar_agents::processes::remove_fully;
use althar_agents::system::System;
use althar_git::files::{node_says, quoted};
use althar_git::{Git, GitFailed, Target};
use althar_kit::background::KeyedLock;
use althar_kit::clock::SharedClock;
use althar_kit::files::real_path;
use althar_kit::js::{self, patterns};
use futures_util::future::BoxFuture;

use super::on_disk;

/// How long a copy's remote has to answer: what waits for the copy waits for it.
pub const REMOTE_WITHIN: Duration = Duration::from_secs(15);

/// What a copy's fetch brings from where it fetches: its branches, each remote's as last fetched, and its tags.
const MIRRORED: [&str; 3] = [
    "+refs/heads/*:refs/heads/*",
    "+refs/remotes/*:refs/remotes/*",
    "+refs/tags/*:refs/tags/*",
];

patterns! {
    NAMED = new(r"(?:^|\n)gitdir: ([^\n\r\u2028\u2029]+)(?:$|[\n\r\u2028\u2029])");
}

/// How much of a copy's remote was fetched as it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// All its host's branches.
    All,
    /// Only the one it is checked out at, with Althar's own sign-in, where the person's git couldn't reach the host.
    Base,
    /// None, so it is as Althar last fetched them.
    None,
}

impl Fetched {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Base => "base",
            Self::None => "none",
        }
    }
}

/// How a copy's remote was brought up to date as it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyFetched {
    pub fetched: Fetched,
    /// When Althar last fetched all of it: none where it never did, or now.
    pub last_fetched: Option<i64>,
    /// A repository with no remote isn't, and its copy's remote shows this computer's branches.
    pub hosted: bool,
}

/// Why Althar's own sign-in to a remote couldn't be found.
pub type NotSigned = Box<dyn std::error::Error + Send + Sync>;

/// How Althar's own sign-in reaches a remote of a repository, where a connection does: none where none does.
pub trait SignIns: Send + Sync {
    fn reaches<'a>(
        &'a self,
        repository: &'a Path,
        remote: &'a str,
    ) -> BoxFuture<'a, Result<Option<Target>, NotSigned>>;
}

/// Where a copy comes from and goes to.
#[derive(Clone, Copy, Debug)]
pub struct CopyOf<'a> {
    /// The person's repository.
    pub repository: &'a Path,
    /// Where the copy is.
    pub path: &'a Path,
    /// What the copy fetches from: a mirror of the repository's, or the repository itself, its own branches and all.
    pub from: &'a Path,
    /// The remote its tasks start from: a fork's upstream, where its work goes there.
    pub remote: &'a str,
}

/// What a path is now, without following a link: an agent may have left anything there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    None,
    Folder,
    File,
    Other,
}

pub(super) fn kind_of(path: &Path) -> Kind {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => Kind::Folder,
        Ok(found) if found.is_file() => Kind::File,
        Ok(_) => Kind::Other,
        Err(_) => Kind::None,
    }
}

/// A path git named from a folder, whole.
fn resolved(from: &Path, named: &str) -> PathBuf {
    let system = System::here();
    normalize(system, &from.join(named).to_string_lossy()).into()
}

/// A path without the `.git` it ends in, and `end`: what Althar keeps of a mirror beside it.
fn beside(mirror: &Path, end: &str) -> PathBuf {
    let named = mirror.to_string_lossy();
    format!("{}{end}", named.strip_suffix(".git").unwrap_or(&named)).into()
}

/// A failure to make a repository's folder, as the TypeScript says it.
fn not_made(cwd: &Path, said: impl Into<String>) -> GitFailed {
    GitFailed::telling(&["init"], cwd, said)
}

/// What the system said of a call on a path, as the TypeScript says it.
fn said_of<'a>(call: &'a str, path: &'a Path) -> impl FnOnce(io::Error) -> String + 'a {
    move |error| node_says(&error, call, &quoted(path))
}

/// Work on a repository's own folder, off the threads that answer.
async fn made<T: Send + 'static>(
    cwd: &Path,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, GitFailed> {
    let done = on_disk(work).await;
    done.unwrap_or_else(|| Err("Error: it was stopped".to_owned()))
        .map_err(|said| not_made(cwd, said))
}

/// The repository's record of the worktree a copy was made as before, where the copy's git file names one that names the
/// copy back: its folder in the repository's `worktrees`. Any other it names, a task's worktree's or the repository's own
/// git folder, is none of the copy's.
fn former_worktree(common: &Path, path: &Path, dot_git: &Path) -> Result<Option<PathBuf>, String> {
    if kind_of(dot_git) != Kind::File {
        return Ok(None);
    }
    let text = |file: &Path| fs::read(file).map(|held| String::from_utf8_lossy(&held).into_owned());
    let said = text(dot_git).map_err(said_of("open", dot_git))?;
    let Some([_, Some(named)]) = NAMED.exec::<2>(&said) else {
        return Ok(None);
    };
    let record = resolved(path, js::trim(named));
    let back = record.join("gitdir");
    if record.parent() != Some(&*common.join("worktrees")) || kind_of(&back) != Kind::File {
        return Ok(None);
    }
    let back = text(&back).map_err(said_of("open", &back))?;
    let back = PathBuf::from(js::trim(&back));
    let back = back.parent().unwrap_or(&back);
    let real = |path: &Path| real_path(path).map_err(said_of("lstat", path));
    Ok((real(back)? == real(path)?).then_some(record))
}

/// A folder of its own at `path`, and no git folder in it: a link or a file left there goes (only it, never what it
/// points at), and so does the git folder, whatever it is. One a worktree of the repository's left behind, as copies were
/// made before, is dropped from the repository's worktrees too, and no other worktree's record is touched.
fn cleared(common: &Path, path: &Path) -> Result<(), String> {
    let common = real_path(common).map_err(said_of("lstat", common))?;
    // A link or a file alone, never what is in a folder, so nothing it points at goes.
    if matches!(kind_of(path), Kind::File | Kind::Other) {
        remove_fully(path).map_err(|failed| failed.reason)?;
    }
    fs::create_dir_all(path).map_err(said_of("mkdir", path))?;
    let dot_git = path.join(".git");
    let former = former_worktree(&common, path, &dot_git)?;
    remove_fully(&dot_git).map_err(|failed| failed.reason)?;
    if let Some(former) = former {
        remove_fully(&former).map_err(|failed| failed.reason)?;
    }
    Ok(())
}

/// Has a repository borrow `objects`, to read, rather than holding them.
async fn borrow(git_folder: &Path, objects: &Path) -> Result<(), GitFailed> {
    let info = git_folder.join("objects").join("info");
    let objects = format!("{}\n", objects.display());
    let work = move || {
        fs::create_dir_all(&info).map_err(said_of("mkdir", &info))?;
        let alternates = info.join("alternates");
        fs::write(&alternates, objects).map_err(said_of("open", &alternates))
    };
    made(git_folder, work).await
}

/// The folder of the person's repository's objects, which a copy and its mirror borrow.
pub(super) async fn objects_of(git: &Git, repository: &Path) -> Result<PathBuf, GitFailed> {
    let args = ["rev-parse", "--git-path", "objects"];
    Ok(resolved(repository, &git.git(repository, args).await?))
}

/// Whether the repository has a remote at all: one with none has no code host.
async fn has_remote(git: &Git, repository: &Path) -> Result<bool, GitFailed> {
    let remotes = git.git(repository, ["remote"]).await?;
    Ok(!js::trim(&remotes).is_empty())
}

/// What a mirror takes of the person's repository: the branches of `remote`, the code host its work starts from, as its
/// own, as the repository last fetched them, but its HEAD, which would be a branch named HEAD; each remote's; and its
/// tags, this computer's, some perhaps never pushed. Never the person's own branches, which the host may not have, or
/// have moved past, as after a merge or a history rewrite (DEV-324), but in a repository with no remote: there is no host
/// to show.
async fn mirrored_from(
    git: &Git,
    repository: &Path,
    remote: &str,
) -> Result<Vec<String>, GitFailed> {
    let mut specs = if has_remote(git, repository).await? {
        vec![
            format!("+refs/remotes/{remote}/*:refs/heads/*"),
            format!("^refs/remotes/{remote}/HEAD"),
        ]
    } else {
        vec![MIRRORED[0].to_owned()]
    };
    specs.extend(MIRRORED[1..].iter().map(|&spec| spec.to_owned()));
    Ok(specs)
}

/// A bare mirror of `repository`'s refs at `path`, which a copy fetches from rather than the person's checkout: made if it
/// isn't there, borrowing the repository's objects, and brought up to date with what it last fetched of `remote`'s
/// branches, as its own, each remote's and its tags. Only Althar writes it, out of the agent's folder.
pub async fn fresh_mirror(
    git: &Git,
    repository: &Path,
    path: &Path,
    remote: &str,
) -> Result<(), GitFailed> {
    if !path.join("HEAD").exists() {
        let folder = path.to_owned();
        let work = move || fs::create_dir_all(&folder).map_err(said_of("mkdir", &folder));
        made(path, work).await?;
        let args = ["init", "--quiet", "--bare", "--template="];
        git.git(path, args).await?;
    }
    borrow(path, &objects_of(git, repository).await?).await?;
    let named = repository.to_string_lossy();
    let mut args = vec!["fetch".to_owned(), "--quiet".to_owned()];
    args.extend(["--prune".to_owned(), named.into_owned()]);
    args.extend(mirrored_from(git, repository, remote).await?);
    git.git(path, args).await?;
    Ok(())
}

/// The copies a runtime keeps, each refreshed by one at a time: a turn ending and a replacement session starting can
/// refresh the same one, and neither may remove the other's git folder.
pub struct Copies {
    git: Git,
    clock: SharedClock,
    refreshing: KeyedLock,
}

impl Copies {
    pub fn new(git: Git, clock: SharedClock) -> Arc<Self> {
        Arc::new(Self {
            git,
            clock,
            refreshing: KeyedLock::new(),
        })
    }

    pub(super) fn git(&self) -> &Git {
        &self.git
    }

    /// Reads a copy while no refresh of it is under way, so what is read is the copy as checked out, never half of one.
    pub async fn while_held<F: Future>(&self, root: &Path, read: F) -> F::Output {
        let key = resolved(root, "").to_string_lossy().into_owned();
        self.refreshing
            .with_lock(key.trim_end_matches('/'), read)
            .await
    }

    /// A copy at `path`, detached at `base` as the remote has it, or offline as this computer has it: made if it isn't
    /// there, its git folder made again, and anything written in it since thrown away, but what git ignores, such as
    /// installed packages. An agent answers only once its copies are made, so the remote gets [`REMOTE_WITHIN`]: one slow
    /// or asking for a host key costs that. Where the person's git can't reach it, `base` is fetched with Althar's own
    /// sign-in, where a connection reaches the host; failing that, the copy is made from the last fetch. How it was
    /// fetched, for the agent to be told.
    pub async fn fresh(
        &self,
        copy: CopyOf<'_>,
        base: &str,
        signed_in: Option<&dyn SignIns>,
    ) -> Result<CopyFetched, GitFailed> {
        let (git, repository, remote) = (&self.git, copy.repository, copy.remote);
        let hosted = has_remote(git, repository).await.unwrap_or(false);
        let tracking = format!("refs/remotes/{remote}/{base}");
        // Where Althar keeps when it last fetched all of a copy's remote, beside its mirror, where only Althar writes:
        // git's own FETCH_HEAD can't say, as a fetch that fails writes it too. None for a copy fetched from the
        // repository itself.
        let stamp = (copy.from != repository).then(|| beside(copy.from, ".fetched"));
        let asked = self.clock.now_millis();
        let all = hosted && self.fetched_all(repository, remote).await;
        let signed = match signed_in {
            Some(signed_in) if hosted && !all => {
                let into = (base, &*tracking);
                self.fetched_signed(repository, remote, into, signed_in)
                    .await
            }
            _ => false,
        };
        // Offline, the remote's as last fetched, as the mirror has it, never the person's own branch, which may be behind
        // it or rewritten away (DEV-324); else the branch here, in a repository that never fetched it.
        let commit = match git.commit_of(repository, &tracking).await {
            Ok(commit) => commit,
            Err(_) => {
                let own = format!("refs/heads/{base}");
                git.commit_of(repository, &own).await?
            }
        };
        if let (true, Some(stamp)) = (all, stamp.clone()) {
            let kept = on_disk(move || {
                let folder = stamp.parent().unwrap_or(&stamp);
                fs::create_dir_all(folder)?;
                fs::write(&stamp, asked.to_string())
            });
            // Without it, a copy made offline only can't say how old it is.
            let _ = kept.await;
        }
        self.at(copy, &commit).await?;
        let last_fetched = match stamp {
            Some(stamp) if !all => on_disk(move || last_fetch_of(&stamp)).await.flatten(),
            _ => None,
        };
        let fetched = match (all, signed) {
            (true, _) => Fetched::All,
            (false, true) => Fetched::Base,
            (false, false) => Fetched::None,
        };
        Ok(CopyFetched {
            fetched,
            last_fetched,
            hosted,
        })
    }

    /// Every branch of the remote, so the copy's `git fetch` has them all as of now. Pruned only as the person's own git
    /// prunes (`fetch.prune`): the remote's branches here are theirs, and Althar's own reads go by them too. Their
    /// FETCH_HEAD stays theirs: a fetch of Althar's never rewrites it under a `git checkout FETCH_HEAD` of theirs.
    async fn fetched_all(&self, repository: &Path, remote: &str) -> bool {
        let args = ["fetch", "--quiet", "--no-write-fetch-head", remote];
        let fetched = self.git.git_within(REMOTE_WITHIN, repository, args).await;
        fetched
            .inspect_err(|failed| {
                tracing::warn!(%failed, "Could not fetch {remote} for the coordinator's copy");
            })
            .is_ok()
    }

    /// The branch it is checked out at, with Althar's own sign-in, as the conflict sweep fetches it: the person's git may
    /// not reach the host from here, as with no SSH agent the app can use, where Althar's connection does.
    async fn fetched_signed(
        &self,
        repository: &Path,
        remote: &str,
        (base, tracking): (&str, &str),
        signed_in: &dyn SignIns,
    ) -> bool {
        let signed = async {
            let Some(target) = signed_in.reaches(repository, remote).await? else {
                return Ok(false);
            };
            let fetching = self.git.fetched_into(repository, &target, base, tracking);
            tokio::select! {
                fetched = fetching => fetched.map(|_| true).map_err(NotSigned::from),
                () = self.clock.sleep(REMOTE_WITHIN) => Err("the host didn't answer in time".into()),
            }
        };
        signed.await.unwrap_or_else(|failed| {
            tracing::warn!(
                %failed,
                "Could not fetch {base} for the coordinator's copy with Althar's sign-in"
            );
            false
        })
    }

    /// A copy detached at `commit`, its git folder made again, borrowing the repository's objects, and anything written in
    /// it since thrown away, but what git ignores. A mirror at `from` shows the remote's branches.
    pub async fn at(&self, copy: CopyOf<'_>, commit: &str) -> Result<(), GitFailed> {
        self.while_held(copy.path, self.made_at(copy, commit)).await
    }

    async fn made_at(&self, copy: CopyOf<'_>, commit: &str) -> Result<(), GitFailed> {
        let (git, repository, path) = (&self.git, copy.repository, copy.path);
        let mirrored = copy.from != repository;
        let objects = objects_of(git, repository).await?;
        if mirrored {
            fresh_mirror(git, repository, copy.from, copy.remote).await?;
        }
        let common = git
            .git(repository, ["rev-parse", "--git-common-dir"])
            .await?;
        let (common, at) = (resolved(repository, &common), path.to_owned());
        made(path, move || cleared(&common, &at)).await?;
        // No template: no sample hooks, nothing but what git needs.
        let mut args = vec!["init", "--quiet", "--template="];
        if commit.len() == 64 {
            args.push("--object-format=sha256");
        }
        git.git(path, args).await?;
        borrow(&path.join(".git"), &objects).await?;
        let from = copy.from.to_string_lossy();
        git.git(path, ["config", "remote.origin.url", &from])
            .await?;
        for refspec in MIRRORED {
            let args = ["config", "--add", "remote.origin.fetch", refspec];
            git.git(path, args).await?;
        }
        // A tag made in the copy isn't signed with the person's key, whatever their own config says.
        git.git(path, ["config", "tag.gpgSign", "false"]).await?;
        git.git(path, ["config", "commit.gpgSign", "false"]).await?;
        // Its unborn branch may be one it fetches.
        let args = ["fetch", "--quiet", "--update-head-ok", "origin"];
        git.git(path, args).await?;
        self.checked_out(copy, commit).await
    }

    /// The commit checked out over what is there, and all else that git doesn't ignore removed.
    async fn checked_out(&self, copy: CopyOf<'_>, commit: &str) -> Result<(), GitFailed> {
        let (git, path) = (&self.git, copy.path);
        // The index the last copy ended with, kept beside the mirror, where only Althar writes: with it, checking the copy
        // out again compares each file with what it was, rather than writing every one afresh, which is most of a refresh in
        // a large repository. Only what was written in the copy since is put back. One kept in the copy itself could have
        // been changed there.
        let kept = (copy.from != copy.repository).then(|| beside(copy.from, ".index"));
        let index = path.join(".git").join("index");
        if let (Some(kept), index) = (kept.clone(), index.clone()) {
            let _ = on_disk(move || fs::copy(kept, index)).await;
        }
        let args = ["checkout", "--quiet", "--detach", "--force", commit];
        // An index git can't read is no help: checked out again without it, as before.
        if git.git(path, args).await.is_err() {
            let index = index.clone();
            let _ = on_disk(move || remove_fully(&index)).await;
            git.git(path, args).await?;
        }
        git.git(path, ["clean", "-fdq"]).await?;
        if let Some(kept) = kept {
            let _ = on_disk(move || fs::copy(index, kept)).await;
        }
        Ok(())
    }
}

/// When Althar last fetched all of a copy's remote, as its stamp says: none where it never did.
fn last_fetch_of(stamp: &Path) -> Option<i64> {
    js::trim(&fs::read_to_string(stamp).ok()?).parse().ok()
}
