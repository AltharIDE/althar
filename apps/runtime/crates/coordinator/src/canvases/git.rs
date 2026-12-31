//! A canvas in one of the project's repositories (packages/runtime/src/coordinator/canvases/canvasGit.ts): its files staged
//! in a worktree of Althar's own at the branch they go to, over nothing it didn't write itself, committed as the person; and
//! what is said where any of it can't be done.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{CodeHost, Repository};
use althar_git::said::git_line;
use althar_git::{Git, GitFailed, Target};
use althar_rt_place::connections::{Connections, HostOf};
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::redact::redact_credentials;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::changes::pushed::git_target;
use althar_rt_workflow::failed::Failed;
use regex::Regex;
use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY, SHA256};

use althar_agents::processes::clean_up;

use super::files::{CopyFile, within, write_copy};
use super::{random_id, safe};

/// Why a save, or a part of it, wasn't done.
#[derive(Debug)]
pub enum Fault {
    /// In the words the person is told.
    Refused(String),
    Host(ConnectorFailed),
    Git(GitFailed),
    /// Something of Althar's own, for the log.
    Other(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(words) | Self::Other(words) => to.write_str(words),
            Self::Host(failed) => failed.fmt(to),
            Self::Git(failed) => failed.fmt(to),
        }
    }
}

impl From<GitFailed> for Fault {
    fn from(failed: GitFailed) -> Self {
        Self::Git(failed)
    }
}

impl From<ConnectorFailed> for Fault {
    fn from(failed: ConnectorFailed) -> Self {
        Self::Host(failed)
    }
}

impl From<ActError> for Fault {
    fn from(error: ActError) -> Self {
        match error {
            ActError::Read(ReadError::Refused { words, .. }) => Self::Refused(words),
            error => Self::Other(error.to_string()),
        }
    }
}

impl From<ReadError> for Fault {
    fn from(error: ReadError) -> Self {
        ActError::from(error).into()
    }
}

impl From<Failed> for Fault {
    fn from(failed: Failed) -> Self {
        match failed {
            Failed::Host(failed) => Self::Host(failed),
            Failed::Git(failed) => Self::Git(failed),
            Failed::Act(error) => error.into(),
            other => Self::Other(other.to_string()),
        }
    }
}

pub fn refuse(words: impl Into<String>) -> Fault {
    Fault::Refused(words.into())
}

macro_rules! patterns {
    ($($name:ident = $pattern:literal;)*) => {
        $(static $name: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new($pattern).ok());)*
    };
}

patterns! {
    PROTECTED = r"(?i)protected branch|branch protection|GH006|required.*pull request|changes must be made through a pull request";
    SIGNED_OUT = r"(?i)authentication failed|access denied|could not read (?:username|password)|permission denied \(publickey\)";
    MOVED_ON = r"(?i)non-fast-forward|fetch first|stale info";
    TURNED_DOWN = r"(?i)remote rejected|pre-receive hook declined|not permitted|permission denied";
    HINT = r"(?im)^[\s\u{FEFF}]*hint:.*$";
    REMOTE = r"(?i)^remote:[\s\u{FEFF}]*";
}

fn says(pattern: &LazyLock<Option<Regex>>, text: &str) -> bool {
    pattern
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(text))
}

/// What git said, in a line ([`git_line`]): its hints left out, credentials and tokens redacted, the home folder as `~`, cut
/// short where long, and without a full stop of its own. Empty where it said nothing.
fn git_said(stderr: &str) -> String {
    let (Some(hint), Some(remote)) = (HINT.as_ref(), REMOTE.as_ref()) else {
        return String::new();
    };
    let shown = redact_credentials(stderr);
    let line = git_line(&hint.replace_all(&shown, ""), None);
    let line = remote.replace(&line, "");
    line.trim_end_matches(|one: char| one == '.' || one == '\u{FEFF}' || one.is_whitespace())
        .to_owned()
}

impl Fault {
    /// What the person is told of it, of a step of a save into a repository, on a branch there.
    pub fn said(self, name: &str, branch: &str, step: &str) -> String {
        let whither = match step {
            "fetch" => "from",
            "push" | "connect" => "to",
            _ => "in",
        };
        let failed = match self {
            Self::Refused(words) => return words,
            Self::Host(failed) if matches!(failed.reason, Reason::Unauthorized) => {
                return format!("Sign in to {name}’s code host again, then try saving.");
            }
            Self::Git(failed) => Some(failed),
            Self::Host(_) | Self::Other(_) => None,
        };
        if let Some(failed) = failed {
            let push = step == "push";
            if push && says(&PROTECTED, &failed.stderr) {
                return format!(
                    "{name}’s {branch} is protected. Save it in a pull request instead."
                );
            }
            if says(&SIGNED_OUT, &failed.stderr) {
                return format!(
                    "Couldn’t {step} {whither} {name}. Check your git sign-in and try again."
                );
            }
            if push && says(&MOVED_ON, &failed.stderr) {
                return format!("{name}’s {branch} changed while Althar was saving. Try again.");
            }
            if push && says(&TURNED_DOWN, &failed.stderr) {
                return format!(
                    "{name} refused the push to {branch}. Check the branch’s rules and your write access, then try again."
                );
            }
            if failed.timed_out.is_some() {
                return format!(
                    "Couldn’t {step} {whither} {name}: git took too long. Check your connection, then try again."
                );
            }
            let mut said = git_said(&failed.stderr);
            if said.is_empty() {
                said = git_said(failed.reason.as_deref().unwrap_or_default());
            }
            if !said.is_empty() {
                return format!("Couldn’t {step} {whither} {name}. Git said: “{said}”.");
            }
        }
        format!(
            "Couldn’t {step} {whither} {name}. Check that the repository is reachable and you can write to it, then try again."
        )
    }

    /// The same, as what stopped it from here on.
    pub fn at(self, name: &str, branch: &str, step: &str) -> Self {
        Self::Refused(self.said(name, branch, step))
    }
}

/// Where a save fetches from and pushes to, and the branch its repository starts from.
pub struct Remote {
    pub branch: String,
    pub fetch: Target,
    pub target: Target,
    /// The repository on its code host, where the person connected it.
    pub hosted: Option<(Arc<dyn CodeHost>, Repository)>,
}

/// A remote's address as a path, where it is one within the checkout.
fn whole_remote(checkout: &Path, url: String) -> String {
    if Path::new(&url).is_absolute() || url.contains(':') {
        return url;
    }
    let paths = althar_rt_store::system::paths();
    paths.resolve(&[&checkout.to_string_lossy(), &url])
}

pub async fn remote_for_save(
    git: &Git,
    connections: &Connections,
    checkout: &Path,
    name: &str,
    in_a_pull: bool,
) -> Result<Remote, Fault> {
    let origin = git.git(checkout, ["remote", "get-url", "origin"]).await;
    let origin = origin.map_err(|_| {
        refuse(format!(
            "Add an origin remote to {name} on this device, then try saving again."
        ))
    })?;
    let from_cli = HostOf { from_cli: true };
    let found = connections
        .host_of(std::slice::from_ref(&origin), from_cli)
        .await?;
    if let Some(found) = found {
        let host = found.host;
        let repository = host.repository(&found.path).await;
        let repository =
            repository.map_err(|failed| Fault::from(failed).at(name, "", "connect"))?;
        let target = host.push_target(&repository).await;
        let target = target.map_err(|failed| {
            Fault::from(failed).at(name, &repository.default_branch, "connect")
        })?;
        let target = git_target(target);
        return Ok(Remote {
            branch: repository.default_branch.clone(),
            fetch: target.clone(),
            target,
            hosted: Some((host, repository)),
        });
    }
    if in_a_pull {
        return Err(refuse(format!(
            "Connect {name}’s code host in Settings, then try saving in a pull request again."
        )));
    }
    let url = git
        .git(checkout, ["remote", "get-url", "--push", "origin"])
        .await;
    let url = url.map_err(|failed| Fault::from(failed).at(name, "", "connect"))?;
    Ok(Remote {
        branch: git.default_branch(checkout, "origin").await,
        fetch: Target::unsigned(whole_remote(checkout, origin)),
        target: Target::unsigned(whole_remote(checkout, url)),
        hosted: None,
    })
}

/// Whether a save's remote has nothing in it at all, where it fetches from and where it pushes to alike: no branch, no tag, no
/// ref of any kind. Where either can't be read, it isn't taken for empty.
pub async fn is_empty(git: &Git, checkout: &Path, remote: &Remote) -> bool {
    let apart = remote.fetch.url != remote.target.url;
    for end in [Some(&remote.fetch), apart.then_some(&remote.target)]
        .into_iter()
        .flatten()
    {
        if git.remote_has_refs(checkout, end).await.unwrap_or(true) {
            return false;
        }
    }
    true
}

/// A commit with nothing in it and no parent, for a save into a repository with no commits yet to start from: its worktree
/// starts there, and the save's own commit leaves it out ([`commit`]'s `root`), so it never reaches the repository.
pub async fn empty_start(git: &Git, checkout: &Path) -> Result<String, GitFailed> {
    let making = ["hash-object", "-w", "-t", "tree", "--stdin"];
    let tree = git.with_input(checkout, "", making).await?;
    let who = git.committer_identity(checkout, git.environment()).await;
    let making = ["commit-tree", tree.trim(), "-m", "Empty"];
    git.git_with(who.env, checkout, making).await
}

/// A worktree of Althar's own, off to the side at a commit, for as long as `within` works in it.
pub async fn in_a_worktree<T>(
    git: &Git,
    checkout: &Path,
    worktree_root: &Path,
    base: &str,
    works: impl AsyncFnOnce(&Path) -> Result<T, Fault>,
) -> Result<T, Fault> {
    let root = worktree_root.to_owned();
    let made = on_disk(move || {
        std::fs::create_dir_all(&root)?;
        let folder = root.join(format!(".canvas-save-{}", random_id()?));
        std::fs::create_dir(&folder)?;
        Ok::<_, std::io::Error>(folder)
    });
    let Some(Ok(folder)) = made.await else {
        return Err(refuse(
            "Althar couldn’t make a temporary folder. Check disk space and try again.",
        ));
    };
    // It goes with whatever stops the save, as Althar closing does.
    let aside = Aside(folder);
    let worktree = aside.0.join("repo");
    let worked = match git.add_detached_worktree(checkout, &worktree, base).await {
        Ok(_) => works(&worktree).await,
        Err(failed) => Err(failed.into()),
    };
    let at = worktree.to_string_lossy();
    let removing = ["worktree", "remove", "--force", "--force", &at];
    let removed = git.outcome(checkout, removing).await.is_ok();
    on_disk(move || drop(aside)).await;
    if !removed {
        let _ = git.git(checkout, removing).await;
    }
    worked
}

/// A temporary folder, removed as it is let go of.
struct Aside(PathBuf);

impl Drop for Aside {
    fn drop(&mut self) {
        clean_up(&self.0, "a temporary canvas worktree");
    }
}

/// Where a canvas's folder is in a worktree: none of its parents a link or a file.
async fn checked_folder(worktree: &Path, path: &str) -> Result<PathBuf, Fault> {
    let (root, named) = (worktree.to_owned(), path.to_owned());
    let looked = on_disk(move || {
        let mut parent = root.clone();
        let parts: Vec<&str> = named.split('/').collect();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            parent.push(part);
            match std::fs::symlink_metadata(&parent) {
                Ok(found) if found.is_dir() => {}
                Ok(_) => return Ok(None),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                Err(error) => return Err(error),
            }
        }
        Ok(Some(within(&root, &named)))
    });
    match looked.await {
        Some(Ok(Some(folder))) => Ok(folder),
        Some(Ok(None)) => Err(refuse(format!(
            "A parent of {path} is a link or a file. Pick another folder."
        ))),
        _ => Err(refuse(format!(
            "Althar couldn’t read the folders for {path}. Pick another folder or try again."
        ))),
    }
}

/// A commit's entries under a folder, in git's order, by their paths inside it, each as git has it: its mode, its type and
/// its object (`100644 blob …`). Every kind counts: a submodule (`160000 commit …`) or a link is someone's as much as a file
/// is.
async fn files_under(
    git: &Git,
    worktree: &Path,
    path: &str,
) -> Result<Vec<(String, String)>, GitFailed> {
    let below = format!("{path}/");
    let listed = git
        .git(worktree, ["ls-tree", "-r", "-z", "HEAD", "--", &below])
        .await?;
    let entries = listed.split('\0').filter_map(|entry| {
        let (entry, file) = entry.split_once('\t')?;
        Some((file.strip_prefix(&below)?.to_owned(), entry.to_owned()))
    });
    Ok(entries.collect())
}

/// The entry a canvas's file is staged as, always a plain file, never executable: the blob git would keep for its bytes,
/// unfiltered, in the repository's own hash.
fn entry_of(format: &str, bytes: &[u8]) -> String {
    let algorithm = match format {
        "sha256" => &SHA256,
        _ => &SHA1_FOR_LEGACY_USE_ONLY,
    };
    let mut digest = Context::new(algorithm);
    digest.update(format!("blob {}\0", bytes.len()).as_bytes());
    digest.update(bytes);
    let mut entry = "100644 blob ".to_owned();
    for byte in digest.finish().as_ref() {
        let _ = write!(entry, "{byte:02x}");
    }
    entry
}

/// A path's folders, the outermost first.
fn folders_of(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').filter_map(|(at, _)| path.get(..at))
}

/// The incoming paths that would land on a file in git that isn't the canvas's own, or that would turn a folder of theirs into
/// a file or a file of theirs into a folder.
fn over_theirs<'a>(incoming: &'a [CopyFile], theirs: &[&str]) -> Vec<&'a str> {
    let files: HashSet<&str> = theirs.iter().copied().collect();
    let folders: HashSet<&str> = theirs.iter().flat_map(|path| folders_of(path)).collect();
    let paths = incoming.iter().map(|file| file.path.as_str());
    let over = |path: &&str| {
        files.contains(path)
            || folders.contains(path)
            || folders_of(path).any(|folder| files.contains(folder))
    };
    paths.filter(over).collect()
}

/// What a save before wrote, and where.
pub struct Wrote {
    pub path: String,
    pub files: Vec<CopyFile>,
}

/// Stages the canvas's files at `path`, with the store's bytes even where git would apply a filter, touching nothing it didn't
/// write itself. A first save, and a move, need a folder that holds nothing yet. A save after that replaces and removes only
/// the files its last save wrote (`previous`: that version's files, where it put them), as long as no one changed them since;
/// files others added beside them stay. Where someone changed one of its files, or a new file of its would land on one someone
/// else added, it refuses rather than overwrite or delete their work.
pub async fn stage(
    git: &Git,
    worktree: &Path,
    path: &str,
    previous: Option<&Wrote>,
    files: Vec<CopyFile>,
) -> Result<(), Fault> {
    let named = previous.is_none_or(|previous| safe(&previous.path));
    if !safe(path) || !named || !files.iter().all(|file| safe(&file.path)) {
        return Err(refuse(
            "A file or folder name can’t be saved safely in git. Rename it and try again.",
        ));
    }
    let folder = checked_folder(worktree, path).await?;
    let moved = previous.is_some_and(|previous| previous.path != path);
    let here = files_under(git, worktree, path).await?;
    if (previous.is_none() || moved) && !here.is_empty() {
        return Err(refuse(format!(
            "{path}/ already holds files in git. Pick a folder of its own for this artifact, or move those files first."
        )));
    }
    let mut removed: Vec<String> = Vec::new();
    if let Some(previous) = previous {
        let format = git
            .git(worktree, ["rev-parse", "--show-object-format"])
            .await?;
        // Its own entries as it staged them: someone changing one's bytes, its mode or its kind changed it.
        let owned: Vec<(&str, String)> = (previous.files.iter())
            .map(|file| (file.path.as_str(), entry_of(&format, &file.bytes)))
            .collect();
        let before = match moved {
            true => files_under(git, worktree, &previous.path).await?,
            false => here.clone(),
        };
        let there: HashMap<&str, &str> = before
            .iter()
            .map(|(path, entry)| (path.as_str(), entry.as_str()))
            .collect();
        let changed: Vec<String> = (owned.iter())
            .filter(|(name, entry)| there.get(name).is_some_and(|there| there != entry))
            .map(|(name, _)| format!("{}/{name}", previous.path))
            .collect();
        if !changed.is_empty() {
            return Err(refuse(format!(
                "Someone changed {} in git since Althar last saved it. Bring those changes into the artifact or move them aside, then save again.",
                changed.join(", ")
            )));
        }
        // Every path this version writes, its old ones and its new, lands only on what is its own: never on what others put
        // there.
        let its: HashSet<&str> = owned.iter().map(|(name, _)| *name).collect();
        let theirs = here.iter().map(|(name, _)| name.as_str());
        let theirs: Vec<&str> = theirs.filter(|name| !its.contains(name)).collect();
        let over = over_theirs(&files, &theirs);
        if !over.is_empty() {
            let it = if over.len() == 1 { "it" } else { "them" };
            let over: Vec<String> = over.iter().map(|name| format!("{path}/{name}")).collect();
            return Err(refuse(format!(
                "This version would write over {}, which someone else put in git. Rename {it} in the artifact, or move theirs aside, then save again.",
                over.join(", ")
            )));
        }
        let kept: HashSet<&str> = files.iter().map(|file| file.path.as_str()).collect();
        let gone = |name: &&str| there.contains_key(name) && (moved || !kept.contains(name));
        let gone = owned.iter().map(|(name, _)| *name).filter(gone);
        removed.extend(gone.map(|name| format!("{}/{name}", previous.path)));
    }
    if !removed.is_empty() {
        let removing = ["--literal-pathspecs", "rm", "-q", "-f", "--cached"];
        let removing = removing.into_iter().chain(["--ignore-unmatch", "--"]);
        let removing = removing.chain(removed.iter().map(String::as_str));
        git.git(worktree, removing).await?;
    }
    let paths: Vec<String> = (files.iter())
        .map(|file| format!("{path}/{}", file.path))
        .collect();
    let written = on_disk(move || write_copy(&folder, &files)).await;
    if !matches!(written, Some(Ok(()))) {
        tracing::debug!(?written, "Could not copy canvas files to its worktree");
        return Err(refuse(format!(
            "Couldn’t write the canvas’s files in {path}. Check disk space and try again."
        )));
    }
    let listed = format!("{}\n", paths.join("\n"));
    let hashing = ["hash-object", "-w", "--stdin-paths", "--no-filters"];
    let objects = git.with_input(worktree, listed, hashing).await?;
    let objects: Vec<&str> = objects.trim_end().split('\n').collect();
    if paths.len() != objects.len() {
        return Err(refuse(
            "Git couldn’t keep all of the canvas’s files. Try again.",
        ));
    }
    let index = paths.iter().zip(objects);
    let index: String = index
        .map(|(file, object)| format!("100644 {object}\t{file}\0"))
        .collect();
    git.with_input(worktree, index, ["update-index", "-z", "--index-info"])
        .await?;
    Ok(())
}

/// Commits what is staged; as the repository's first commit, with no parent, where it starts from [`empty_start`] (`root`),
/// signed there as `git commit` would sign it, where the person has git sign every commit.
pub async fn commit(
    git: &Git,
    worktree: &Path,
    message: &str,
    root: bool,
) -> Result<String, GitFailed> {
    let who = git.committer_identity(worktree, git.environment()).await;
    if root {
        let sign = git.signs_commits(worktree).await.then_some("-S");
        let tree = git.git(worktree, ["write-tree"]).await?;
        let making = ["commit-tree"].into_iter().chain(sign);
        let making = making.chain([tree.as_str(), "-m", message]);
        return git.git_with(who.env, worktree, making).await;
    }
    let making = ["commit", "--allow-empty", "-q", "-m", message];
    git.git_with(who.env, worktree, making).await?;
    git.git(worktree, ["rev-parse", "HEAD"]).await
}
