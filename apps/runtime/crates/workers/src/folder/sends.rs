//! What goes: a task's checkout as a git bundle, without what the worker holds or fetches itself; and refs the workspace fetched for
//! it.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_git::{Git, GitFailed};
use bytes::Bytes;
use futures_util::StreamExt;
use ring::digest::{Context, SHA256};
use tempfile::TempDir;
use tokio::io::AsyncReadExt;

use super::{BUNDLES_WITHIN, refused, said};
use crate::runs::checkout::{Checkout, Contents, Remote, is_object_id, size_words};
use crate::runs::files::{Bundle, Ref};

const SNAPSHOT_REF: &str = "refs/althar/worker-snapshot";
const INDEX_REF: &str = "refs/althar/worker-index";
/// As many commits the worker holds as a send's commit takes as parents, beside HEAD.
const MOST_PARENTS: usize = 16;
/// The most commits a send names as what it builds on of the host's.
const MOST_HAVE: usize = 64;
/// Who Althar commits a send as, with no date of its own: the same each time.
const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "Althar"),
    ("GIT_AUTHOR_EMAIL", "althar@localhost"),
    ("GIT_COMMITTER_NAME", "Althar"),
    ("GIT_COMMITTER_EMAIL", "althar@localhost"),
];
const BASIS_DATE: &str = "1700000000 +0000";
const BUNDLE: [&str; 2] = ["bundle", "create"];

/// Where a worker fetches a repository from first, with its own sign-in or the one lent it: its code host's address, and the remote
/// here whose branches say what the host has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct From {
    pub url: String,
    pub name: String,
    pub header: Option<String>,
}

/// What a send to a worker may leave out and how large it may be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    pub most: u64,
    /// The worker keeps the project's history: it took a send that carries only what its copy lacks.
    pub keeps: bool,
    /// Commits its copy holds, with all their history: the send leaves those out.
    pub known: Vec<String>,
    /// The send then leaves out all the host has, and is nothing at all where it has the task's commit and nothing changed since.
    pub remote: Option<From>,
    /// It fetches a repository from its code host itself, where the workspace names one.
    pub fetches: bool,
}

impl Limits {
    /// Of a worker that takes a whole send each time.
    pub fn whole(most: u64) -> Self {
        Self {
            most,
            keeps: false,
            known: Vec::new(),
            remote: None,
            fetches: false,
        }
    }
}

/// A task's checkout ready to go. Its bytes are kept until it, and all that reads them, is let go of.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub checkout: Checkout,
    /// What it holds, tracked and untracked files alike.
    pub tree: String,
    /// What it has staged, where that was asked.
    pub index: Option<String>,
    /// It leaves out history the worker holds: it carries only what's new to it.
    pub is_thin: bool,
    file: Option<Arc<Kept>>,
}

/// A bundle in a folder of its own, which goes with it.
#[derive(Debug)]
struct Kept {
    path: PathBuf,
    _folder: TempDir,
}

impl Prepared {
    /// Some of its bytes. It waits on the disk.
    pub fn range(&self, offset: u64, length: usize) -> std::io::Result<Vec<u8>> {
        let Some(kept) = &self.file else {
            return Ok(Vec::new());
        };
        let mut file = std::fs::File::open(&kept.path)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; length];
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

fn contents_of(kept: Arc<Kept>) -> Contents {
    Arc::new(move || {
        let kept = kept.clone();
        let opened = async move { (tokio::fs::File::open(&kept.path).await, kept) };
        let read = futures_util::stream::once(opened).flat_map(|(file, kept)| {
            futures_util::stream::unfold(Some((file, kept)), |held| async move {
                let (file, kept) = held?;
                let mut file = match file {
                    Ok(file) => file,
                    Err(error) => return Some((Err(error), None)),
                };
                let mut bytes = vec![0; 64 * 1024];
                match file.read(&mut bytes).await {
                    Ok(0) => None,
                    Ok(count) => {
                        bytes.truncate(count);
                        Some((Ok(Bytes::from(bytes)), Some((Ok(file), kept))))
                    }
                    Err(error) => Some((Err(error), None)),
                }
            })
        });
        read.boxed()
    })
}

/// A file's size and SHA-256.
async fn measured(path: &Path) -> std::io::Result<(u64, [u8; 32])> {
    let path = path.to_owned();
    let read = tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(path)?;
        let (mut hash, mut size) = (Context::new(&SHA256), 0);
        let mut bytes = vec![0; 64 * 1024];
        loop {
            let count = file.read(&mut bytes)?;
            if count == 0 {
                let mut sha256 = [0; 32];
                sha256.copy_from_slice(hash.finish().as_ref());
                return Ok((size, sha256));
            }
            size += count as u64;
            hash.update(&bytes[..count]);
        }
    });
    read.await.map_err(std::io::Error::other)?
}

/// Of `head`'s history, the newest commits the code host has, as this repository last fetched its branches (`remote`'s): `head`
/// itself where the host has it, else the published parents of the task's own commits. Those are what the worker fetches, and the
/// send builds on.
pub async fn published_of(git: &Git, worktree: &Path, head: &str, remote: &str) -> Vec<String> {
    let remotes = format!("--remotes={remote}");
    let asked = ["rev-list", "--boundary", head, "--not", &remotes, "--"];
    let Ok(listed) = git.exactly(worktree, asked).await else {
        return Vec::new();
    };
    let mut lines = listed
        .split('\n')
        .filter(|line| !line.is_empty())
        .peekable();
    if lines.peek().is_none() {
        return vec![head.to_owned()];
    }
    let boundary = lines.filter_map(|line| line.strip_prefix('-'));
    boundary.map(str::to_owned).take(MOST_HAVE).collect()
}

/// Of `commits`, those this repository has, so a bundle can leave them out: asked of git on its input, never as arguments.
async fn commits_here(git: &Git, worktree: &Path, commits: &[String]) -> Vec<String> {
    let asked: Vec<&String> = commits.iter().filter(|one| is_object_id(one)).collect();
    if asked.is_empty() {
        return Vec::new();
    }
    let input: String = asked
        .iter()
        .map(|one| format!("{one}^{{commit}}\n"))
        .collect();
    let check = ["cat-file", "--batch-check=%(objectname)"];
    let Ok(output) = git.with_input(worktree, input, check).await else {
        return Vec::new();
    };
    let found: std::collections::HashSet<&str> = output.split('\n').map(str::trim).collect();
    let here = asked.into_iter().filter(|one| found.contains(one.as_str()));
    here.cloned().collect()
}

/// The largest file the task changed and hasn't committed: one HEAD tracks, or one new since.
struct Uncommitted {
    path: String,
    size: u64,
    is_tracked: bool,
}

/// The files the task changed and hasn't committed, by size: their total, and the largest.
async fn uncommitted(
    git: &Git,
    worktree: &Path,
    head: &str,
    snapshot: &str,
) -> (u64, Option<Uncommitted>) {
    let read = async {
        let mut asked = vec!["diff-tree", "-r", "-z", "--no-renames", "--diff-filter=AMT"];
        asked.extend([head, snapshot]);
        let raw = git.exactly(worktree, asked).await.ok()?;
        // `:<mode> <mode> <old> <new> <status>` then the path, each ending in NUL.
        let fields: Vec<&str> = raw.split('\0').collect();
        let changed: Vec<(&str, &str, bool)> = fields
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| {
                let mut about = pair[0].split(' ').skip(3);
                let (blob, status) = (about.next()?, about.next()?);
                // A file new since HEAD (`A`), or one HEAD tracks whose contents changed (`M`, `T`).
                is_object_id(blob).then_some((pair[1], blob, status != "A"))
            })
            .collect();
        if changed.is_empty() {
            return None;
        }
        let input: String = changed
            .iter()
            .map(|(_, blob, _)| format!("{blob}\n"))
            .collect();
        let check = ["cat-file", "--batch-check=%(objectsize)"];
        let sizes = git.with_input(worktree, input, check).await.ok()?;
        let sizes = sizes
            .split('\n')
            .map(|size| size.trim().parse().unwrap_or(0_u64));
        let mut total = 0;
        let mut largest: Option<Uncommitted> = None;
        for ((path, _, is_tracked), size) in changed.into_iter().zip(sizes) {
            total += size;
            if largest.as_ref().is_none_or(|largest| size > largest.size) {
                let path = path.to_owned();
                largest = Some(Uncommitted {
                    path,
                    size,
                    is_tracked,
                });
            }
        }
        Some((total, largest))
    };
    read.await.unwrap_or_default()
}

/// Why a send is too large for the worker, and what to do: the file that makes it so, an update, or running it on the workspace.
fn too_large(size: u64, limits: &Limits, (total, largest): (u64, Option<Uncommitted>)) -> String {
    let said = format!(
        "The task’s Git history and changes come to {}; the worker takes at most {} in one send.",
        size_words(size),
        size_words(limits.most)
    );
    if let Some(largest) = largest.filter(|_| total * 2 >= size) {
        let (path, its) = (largest.path, size_words(largest.size));
        return if largest.is_tracked {
            // Ignoring a file Git tracks changes nothing: the change itself is what goes.
            format!(
                "{said} Most of it is an uncommitted change to {path} ({its}), which Git tracks: undo it with git restore {path}, commit the file with Git LFS, or run this task on the workspace."
            )
        } else {
            format!(
                "{said} Most of it is {path} ({its}), which isn’t committed or ignored: add it to .gitignore, or move it out of the task’s folder."
            )
        };
    }
    if limits.keeps {
        format!("{said} Run this task on the workspace instead.")
    } else {
        format!(
            "{said} Update the worker: it then keeps the project’s history, takes up to 4 GB the first time, and later sends carry only what’s new."
        )
    }
}

/// A tree's basis: a commit of it with no parent, author, date or message of its own, so the workspace and the worker make the same
/// one (apps/worker/src/agent_history.rs, `basis_of`). The worker keeps one for each send's files.
async fn basis_of(git: &Git, worktree: &Path, tree: &str) -> Result<String, GitFailed> {
    let dates = [
        ("GIT_AUTHOR_DATE", BASIS_DATE),
        ("GIT_COMMITTER_DATE", BASIS_DATE),
    ];
    let env = IDENTITY.iter().copied().chain(dates);
    let env = env.map(|(name, value)| (name.to_owned(), value.to_owned()));
    // Signed by the person's own Git it would be another commit than the worker's.
    let made = [
        "commit-tree",
        "--no-gpg-sign",
        tree,
        "-m",
        "Althar worker basis",
    ];
    git.git_with(env.collect(), worktree, made).await
}

/// A private bare repository over the worktree's objects, so nothing of the task's own refs, index, configuration or files changes.
async fn aside(
    git: &Git,
    worktree: &Path,
    commit: &str,
    prefix: &str,
) -> Result<TempDir, GitFailed> {
    let fails = |why: &str| refused(worktree, &BUNDLE, why);
    let find = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "objects",
    ];
    let objects = git.git(worktree, find).await?;
    if objects.contains(['\n', '\r']) {
        let why =
            "Git object storage with a line break in its path cannot be transferred to a worker.";
        return Err(fails(why));
    }
    let folder = tempfile::Builder::new().prefix(prefix).tempdir();
    let folder = folder.map_err(|_| fails("Could not create a private folder transfer folder."))?;
    let format = match commit.len() {
        64 => "--object-format=sha256",
        _ => "--object-format=sha1",
    };
    let init = ["init", "--quiet", "--bare", "--template=", format];
    git.git(folder.path(), init).await?;
    let info = folder.path().join("objects").join("info");
    let written = std::fs::create_dir_all(&info)
        .and_then(|()| std::fs::write(info.join("alternates"), format!("{objects}\n")));
    written.map_err(|_| fails("Could not read the worktree’s Git objects for transfer."))?;
    Ok(folder)
}

/// Builds a portable Git view of one task worktree: a commit whose first parent is its HEAD, with its tracked and unignored changes,
/// and, with `staged` or an index already verified, what it has staged. A worker that keeps the project's history gets only what its
/// copy lacks.
pub async fn prepare_folder(
    git: &Git,
    worktree: &Path,
    limits: &Limits,
    staged: bool,
    verified: Option<String>,
) -> Result<Prepared, GitFailed> {
    let fails = |why: &str| refused(worktree, &BUNDLE, why);
    let head_now = || git.git(worktree, ["rev-parse", "--verify", "HEAD"]);
    let head = head_now().await?;
    let index = match verified {
        Some(verified) => Some(verified),
        None if staged => Some(git.git(worktree, ["write-tree"]).await?),
        None => None,
    };
    let tree = git.tree_of(worktree).await?;
    // Refuse to project a tree read across a concurrent checkout or commit.
    if head_now().await? != head {
        let why = "The task changed while making its worker checkout. Try again when it settles.";
        return Err(fails(why));
    }
    // What the code host has, which the worker fetches from there itself: nothing of it goes from here.
    let have = match &limits.remote {
        Some(from) => published_of(git, worktree, &head, &from.name).await,
        None => Vec::new(),
    };
    let remote = limits.remote.as_ref().map(|from| Remote {
        url: from.url.clone(),
        have: have.clone(),
        header: from.header.clone(),
    });
    if remote.is_some() && have == [head.clone()] {
        let head_tree = git
            .git(worktree, ["rev-parse", "--verify", "HEAD^{tree}"])
            .await?;
        // The host has the task's commit, and nothing changed since, staged or not: nothing to send.
        if tree == head_tree && index.as_ref().is_none_or(|index| *index == head_tree) {
            let mut sha256 = [0; 32];
            sha256.copy_from_slice(Context::new(&SHA256).finish().as_ref());
            return Ok(Prepared {
                checkout: Checkout {
                    size: 0,
                    sha256,
                    head,
                    // The worker keeps its files' basis as it takes the commit in, as it does a send's: made alike here.
                    basis: Some(basis_of(git, worktree, &tree).await?),
                    staged: None,
                    remote,
                    known: None,
                    contents: Arc::new(|| futures_util::stream::empty().boxed()),
                },
                tree,
                index,
                is_thin: true,
                file: None,
            });
        }
    }
    // What the worker's copy holds goes no further: its commits and all before them, and the files it was sent before. Git leaves
    // out only what the commit sent reaches through its parents, so those it holds become its parents too, after HEAD, which stays its
    // first: the worker checks it is.
    let basis = commits_here(git, worktree, &limits.known).await;
    let mut makes = vec!["commit-tree", tree.as_str(), "-p", &head];
    let parents = basis
        .iter()
        .filter(|commit| **commit != head)
        .take(MOST_PARENTS);
    makes.extend(parents.flat_map(|commit| ["-p", commit.as_str()]));
    makes.extend(["-m", "Althar worker folder"]);
    let env = IDENTITY.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let snapshot = git.git_with(env.into(), worktree, makes).await?;
    // The files this send carries, as a commit both sides make alike: the worker keeps it, and a later send leaves them out.
    let sent_files = basis_of(git, worktree, &tree).await?;
    let folder = aside(git, worktree, &head, "althar-worker-bundle-").await?;
    let target = folder.path().to_owned();
    git.git(&target, ["update-ref", SNAPSHOT_REF, &snapshot])
        .await?;
    let bundle = target.join("folder.bundle");
    let mut args: Vec<String> = BUNDLE.map(str::to_owned).into();
    args.extend([said(&bundle), SNAPSHOT_REF.to_owned()]);
    let mut staged = None;
    if let Some(index) = &index {
        let commit = git
            .commit_tree(worktree, index, &[&head], "Althar folder index")
            .await?;
        git.git(&target, ["update-ref", INDEX_REF, &commit]).await?;
        args.push(INDEX_REF.to_owned());
        staged = Some(commit);
    }
    // The bundle builds on what the worker holds and what it fetches from the host.
    let mut builds_on = basis;
    for commit in have {
        if !builds_on.contains(&commit) {
            builds_on.push(commit);
        }
    }
    args.extend(builds_on.iter().map(|commit| format!("^{commit}")));
    git.git_within(BUNDLES_WITHIN, &target, &args).await?;
    let unwritten = |_| fails("The worker bundle was not written.");
    let (size, sha256) = measured(&bundle).await.map_err(unwritten)?;
    if size == 0 {
        return Err(fails("The worker bundle was not written."));
    }
    if size > limits.most {
        let by = uncommitted(git, worktree, &head, &snapshot).await;
        return Err(fails(&too_large(size, limits, by)));
    }
    let kept = Arc::new(Kept {
        path: bundle,
        _folder: folder,
    });
    Ok(Prepared {
        checkout: Checkout {
            size,
            sha256,
            head,
            basis: Some(sent_files),
            staged,
            remote,
            known: None,
            contents: contents_of(kept.clone()),
        },
        tree,
        index,
        is_thin: !builds_on.is_empty(),
        file: Some(kept),
    })
}

/// A bundle of refs the workspace fetched for a task, to bring into its checkout on a worker as its start went there: thin against
/// commits the checkout holds (`have`), so it carries only what is new to it. With the refs it carries: those asked for whose commits
/// the workspace still has.
pub async fn prepare_refs(
    git: &Git,
    worktree: &Path,
    refs: &[Ref],
    have: &[String],
) -> Result<(Vec<Ref>, Bundle), GitFailed> {
    let fails = |why: &str| refused(worktree, &BUNDLE, why);
    let first = refs
        .first()
        .ok_or_else(|| fails("There are no refs to send."))?;
    let folder = aside(git, worktree, &first.commit, "althar-worker-refs-").await?;
    let target = folder.path().to_owned();
    // Each by its own name at the commit asked for: as the worktree has it there where it is there still (a tag as itself), else at
    // that commit, as a ref fetched again since has moved. One whose commit the workspace no longer has is left out, so it keeps none
    // of the others from going.
    let mut sent: Vec<Ref> = Vec::new();
    for one in refs {
        let commit = format!("{}^{{commit}}", one.name);
        let here = git
            .outcome(worktree, ["rev-parse", "--verify", "--quiet", &commit])
            .await;
        let object = if here.is_ok() && here.stdout.trim() == one.commit {
            let object = format!("{}^{{object}}", one.name);
            git.git(worktree, ["rev-parse", "--verify", &object])
                .await?
        } else {
            let commit = format!("{}^{{commit}}", one.commit);
            if !git
                .outcome(worktree, ["cat-file", "-e", &commit])
                .await
                .is_ok()
            {
                continue;
            }
            one.commit.clone()
        };
        git.git(&target, ["update-ref", &one.name, &object]).await?;
        sent.push(one.clone());
    }
    if sent.is_empty() {
        let names: Vec<&str> = refs.iter().map(|one| one.name.as_str()).collect();
        let why = format!(
            "The workspace no longer has {} as it was fetched.",
            names.join(", ")
        );
        return Err(fails(&why));
    }
    let bundle = target.join("refs.bundle");
    let known = commits_here(git, worktree, have).await;
    let make = async |not: Vec<String>| {
        let mut args: Vec<String> = BUNDLE.map(str::to_owned).into();
        args.push(said(&bundle));
        args.extend(sent.iter().map(|one| one.name.clone()));
        args.extend(not);
        git.git_within(BUNDLES_WITHIN, &target, &args).await
    };
    // Where the checkout holds them all already, Git makes no bundle of nothing: one of their tips alone, on their parents, which it
    // holds too, still sets them.
    if make(known.iter().map(|commit| format!("^{commit}")).collect())
        .await
        .is_err()
    {
        make(
            sent.iter()
                .map(|one| format!("^{}^@", one.commit))
                .collect(),
        )
        .await?;
    }
    // Git leaves out a ref whose commit the bundle builds on (bundle.c): the checkout holds it already, and the worker sets it there at
    // that commit. Any other left out, it couldn't, and the bundle isn't sent.
    let heads = git
        .git(&target, ["bundle", "list-heads", &said(&bundle)])
        .await?;
    let heads: Vec<&str> = heads
        .split('\n')
        .map(|line| line.split_once(' ').map_or(line, |(_, name)| name))
        .collect();
    for one in &sent {
        if heads.contains(&one.name.as_str()) {
            continue;
        }
        let mut is_held = false;
        for commit in &known {
            let after = ["merge-base", "--is-ancestor", &one.commit, commit];
            is_held |= git.outcome(worktree, after).await.is_ok();
        }
        if !is_held {
            let why = format!(
                "The refs’ bundle left out {}, which the worker lacks.",
                one.name
            );
            return Err(fails(&why));
        }
    }
    let unread = |_| fails("Could not read the refs’ bundle.");
    let (size, sha256) = measured(&bundle).await.map_err(unread)?;
    let kept = Arc::new(Kept {
        path: bundle,
        _folder: folder,
    });
    let bundle = Bundle {
        size,
        sha256,
        contents: contents_of(kept),
    };
    Ok((sent, bundle))
}
