//! What git says of a task's worktrees for its card: what it changed, and what of it merges here (`gitOf`,
//! packages/runtime/src/read/queries/worktrees.ts), and how a branch stands against its pull request
//! (`againstPullRequest` there, `aheadOf` in workflow/changes/changeHost.ts).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_domain::ChangeTarget;
use althar_git::address::parse_remote;
use althar_git::remotes::Which;
use althar_git::{Git, GitFailed};
use althar_kit::js::patterns;
use althar_rt_place::worktrees::diffs::{changed_between, changed_files};
use althar_rt_store::ReadError;
use althar_rt_store::evidence::{Handed, handed_as};
use althar_wire::generated::{ChangedFile, ChangedFileStatus};
use serde_json::{Value, json};

use super::keeping::{Owner, Trees};
use super::pull_page::new_pull_request_link;
use crate::worktrees::{Worktree, fork_of, removed};

/// Where Althar keeps the commit it last pushed of a branch with no connection.
const PUSHED: &str = "refs/althar/pushed/";
/// Where publishing keeps a head it found wholly in the branch it goes into, as its host had it.
pub const IN_TARGET: &str = "refs/althar/in-target/";

patterns! {
    /// A commit's whole id.
    WHOLE_ID = new(r"^[0-9a-f]{40,64}$");
}

/// Whether a commit is in a branch's history; an error where git can't tell.
pub async fn in_history(git: &Git, cwd: &Path, commit: &str, tip: &str) -> Result<bool, GitFailed> {
    let args = ["merge-base", "--is-ancestor", commit, tip];
    match git.outcome(cwd, args).await.code {
        0 => Ok(true),
        1 => Ok(false),
        code => Err(GitFailed::telling(&args, cwd, format!("exit {code}"))),
    }
}

/// A task's worktree as what git says of it is read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Tree {
    pub slug: String,
    pub name: String,
    pub default_branch: String,
    pub path: PathBuf,
    pub branch: String,
    pub base_ref: Option<String>,
    pub base_commit: Option<String>,
    pub branched: bool,
    pub root: Option<PathBuf>,
    pub opened: bool,
    pub folder_id: String,
    pub state: String,
    pub change_target: Option<ChangeTarget>,
    pub owner: Owner,
}

impl Tree {
    /// What it is kept by.
    fn held(&self) -> (&Path, &Owner) {
        (&self.path, &self.owner)
    }
}

/// What git is asked of a task's worktrees.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AskedOfTrees {
    pub trees: Vec<Tree>,
    pub pictures: Vec<Handed>,
    /// What it changed is wanted; and what merges here.
    pub changed: bool,
    pub here: bool,
    /// The lead's tool calls: another start or end of one, and the files are read again.
    pub calls: String,
    /// The files are read again whatever is kept.
    pub fresh: bool,
}

/// What git said of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnTrees {
    /// What it changed, each file under its repository's name where it is in several.
    pub files: Arc<Vec<ChangedFile>>,
    pub add: i64,
    pub del: i64,
    pub commits: u64,
    /// Its repositories that merge here, as the contract has each.
    pub here: Vec<Value>,
    /// Those merged here, with whether the branch each went into is on its remote yet.
    pub merged: Vec<Value>,
    /// Git isn't asked yet, or won't be.
    pub unasked: bool,
}

impl OnTrees {
    /// Whether git said they hold nothing: what waits on that isn't asked before it is said.
    pub fn is_nothing(&self) -> bool {
        !self.unasked && self.commits == 0 && self.files.is_empty()
    }
}

/// What a task changed in its worktrees, committed or not, and in how many commits, from where its change starts; and
/// those with no pull request whose branch isn't in their default branch yet. A plain task's worktree with no branch yet
/// has nothing of its own.
pub async fn on_trees(git: &Git, kept: &Trees, asked: &AskedOfTrees) -> OnTrees {
    let each = (asked.trees.iter().filter(|tree| tree.branched))
        .map(|tree| on_tree(git, kept, tree, asked))
        .collect::<Vec<_>>();
    let mut all = OnTrees::default();
    let mut shown = Vec::new();
    let several = asked.trees.len() > 1;
    for (tree, (files, commits, stands)) in (asked.trees.iter().filter(|tree| tree.branched))
        .zip(futures_util::future::join_all(each).await)
    {
        for file in files.iter() {
            // A screenshot the lead handed as evidence, left uncommitted, isn't part of what it changed.
            if file.uncommitted
                && file.status == ChangedFileStatus::Added
                && handed_as(&asked.pictures, &tree.path, &file.path)
            {
                continue;
            }
            let mut file = file.clone();
            all.add += file.add.get() as i64;
            all.del += file.del.get() as i64;
            if several {
                file.path = format!("{}/{}", tree.slug, file.path);
                file.from = file.from.map(|from| format!("{}/{from}", tree.slug));
            }
            shown.push(file);
        }
        all.commits += commits;
        match stands {
            Stands::Nowhere => {}
            Stands::ToMerge(here) => all.here.push(here),
            Stands::Merged(merged) => all.merged.push(merged),
        }
    }
    all.files = Arc::new(shown);
    all
}

/// How a task's repository stands to the branch it merges into here.
enum Stands {
    /// Nothing to say: it goes by a pull request, or there is nothing of its own to merge.
    Nowhere,
    ToMerge(Value),
    Merged(Value),
}

async fn on_tree(
    git: &Git,
    kept: &Trees,
    tree: &Tree,
    asked: &AskedOfTrees,
) -> (Arc<Vec<ChangedFile>>, u64, Stands) {
    let nothing: (Arc<Vec<ChangedFile>>, u64) = Default::default();
    if !git.notes().there(&tree.path).await {
        // Its folder removed once it finished, what it changed is read in its repository, from the commit kept as it went.
        let gone = tree.state == "cleaned";
        let (files, commits) = if gone && asked.changed {
            match of_removed(git, tree).await {
                Ok((files, commits)) => (Arc::new(files), commits),
                Err(error) => {
                    // Read as nothing changed, which the window shows until a later read: said, so a failure isn't hidden.
                    tracing::warn!(error = %error, "Could not read what a task whose folder was removed changed");
                    nothing
                }
            }
        } else {
            nothing
        };
        // No head to read, whatever merges here says so without one.
        let here = !gone && asked.here && !tree.opened;
        let stands = if here {
            Stands::ToMerge(merges_here(tree, None, None))
        } else {
            Stands::Nowhere
        };
        return (files, commits, stands);
    }
    let branch = format!("refs/heads/{}", tree.default_branch);
    let in_target = format!("{IN_TARGET}{}", tree.branch);
    let base_ref = tree.base_ref.as_deref().unwrap_or_default();
    let base_commit = tree.base_commit.as_deref().unwrap_or_default();
    let revisions = ["HEAD", base_ref, &branch, &in_target, base_commit];
    let (found, index) = tokio::join!(
        git.commits_of(&tree.path, &revisions),
        git.index_stamp(&tree.path)
    );
    let mut found = found.into_iter();
    let mut next = || found.next().flatten();
    let (head, base, tip, in_target, began) = (next(), next(), next(), next(), next());
    // A Local task not begun yet has the person's checkout as they have it: nothing there is its own, to merge or merged.
    let unbegun = tree.state == "preparing" && tree.base_commit.is_none();
    let merges = asked.here && !tree.opened && !unbegun;
    // The default branch as its remote has it, as last fetched, where the task started from it (`origin/main`): where a
    // task's work is merged is the remote's to say, not this computer's copy, behind whenever the person hasn't pulled.
    let theirs = (tree.base_ref.as_deref())
        .filter(|from| {
            *from != tree.default_branch && from.ends_with(&format!("/{}", tree.default_branch))
        })
        .and(base.as_deref());
    let (files, commits) = match (&head, &tree.base_commit) {
        (Some(head), Some(started)) if asked.changed => {
            // A head publishing found wholly in the branch it goes into, as its host had it, changed nothing of its own.
            let base = if in_target.as_ref() == Some(head) {
                Some(head.as_str())
            } else {
                base.as_deref()
            };
            let look = Look {
                head,
                base,
                started,
            };
            let said = changed_in(git, kept, tree, look, &index, asked).await;
            said.unwrap_or(nothing)
        }
        _ => nothing,
    };
    if !merges {
        return (files, commits, Stands::Nowhere);
    }
    let landed = match (&head, &tip, &tree.root) {
        (Some(head), Some(tip), Some(root)) => {
            let key = format!("{head} {tip} {}", theirs.unwrap_or_default());
            let work = async |git: &Git| landed_in(git, root, head, tip, theirs).await;
            let found = kept.landed.of(git, tree.held(), key, false, work).await;
            found.unwrap_or(None)
        }
        _ => None,
    };
    let stands = match (landed, &tree.root) {
        (None, root) => {
            let remote = match (&head, root) {
                (Some(head), Some(root)) => {
                    let asked = kept.remote_asked(git, &tree.path, &tree.branch, head);
                    branch_remote_of(git, root, tree, (head, asked)).await
                }
                _ => None,
            };
            Stands::ToMerge(merges_here(tree, head.as_deref(), remote))
        }
        // Once it holds work of its own, past a base still here: one a history rewrite pruned says nothing of what is its
        // own, and an empty branch moved onto the new history would read as merged (DEV-312).
        (Some(Landed::Here), Some(root))
            if tree.base_commit.is_none() || (began.is_some() && head != began) =>
        {
            Stands::Merged(merged_here(git, root, tree).await)
        }
        _ => Stands::Nowhere,
    };
    (files, commits, stands)
}

/// A repository merged here: the branch its default branch follows on its remote (origin/main), how many commits the remote
/// doesn't have, none without one, and the commit they are counted to.
async fn merged_here(git: &Git, root: &Path, tree: &Tree) -> Value {
    let branch = format!("refs/heads/{}", tree.default_branch);
    let args = ["for-each-ref", "--format=%(upstream:short)", &branch];
    let followed = git.outcome(root, args).await;
    let remote = Some(followed.stdout.as_str()).filter(|one| followed.is_ok() && !one.is_empty());
    let tip = match remote {
        Some(_) => git.commits_of(root, &[&branch]).await.into_iter().next(),
        None => None,
    };
    let tip = tip.flatten();
    let mut ahead = 0;
    if let (Some(remote), Some(tip)) = (remote, &tip) {
        let range = format!("{remote}..{tip}");
        let counted = git.outcome(root, ["rev-list", "--count", &range]).await;
        if counted.is_ok() {
            ahead = counted.stdout.parse::<i64>().unwrap_or(0);
        }
    }
    let mut merged = json!({
        "repository": &tree.slug,
        "name": &tree.name,
        "branch": &tree.default_branch,
        "remote": remote,
        "ahead": ahead,
    });
    if let Some(tip) = tip {
        merged["tip"] = tip.into();
    }
    merged
}

fn merges_here(tree: &Tree, head: Option<&str>, remote: Option<Value>) -> Value {
    json!({
        "repository": &tree.slug,
        "name": &tree.name,
        "branch": &tree.default_branch,
        "head": head,
        "remote": remote,
    })
}

/// The commits a worktree's change is told by: its head, the branch it goes into, and where it started.
#[derive(Clone, Copy)]
struct Look<'a> {
    head: &'a str,
    base: Option<&'a str>,
    started: &'a str,
}

/// What a task changed in one worktree, committed or not, and in how many commits, from where its change starts.
async fn changed_in(
    git: &Git,
    kept: &Trees,
    tree: &Tree,
    look: Look<'_>,
    index: &str,
    asked: &AskedOfTrees,
) -> Result<(Arc<Vec<ChangedFile>>, u64), ReadError> {
    let cwd = tree.path.as_path();
    let Look {
        head,
        base,
        started,
    } = look;
    let key = format!("{started} {} {head}", base.unwrap_or_default());
    let forked = async |git: &Git| {
        let fork = fork_of(git, cwd, head, base, started).await?;
        let commits = git.commits_ahead(cwd, &fork, head).await?;
        Ok::<_, ReadError>((fork, commits))
    };
    let forked = kept.forks.of(git, tree.held(), key, false, forked).await;
    let (fork, commits) = forked?;
    let key = format!("{fork} {head} {index} {}", asked.calls);
    let changed = async |git: &Git| {
        let files = changed_files(git, cwd, &fork).await?;
        Ok::<_, ReadError>(Arc::new(files))
    };
    let files = kept.files.of(git, tree.held(), key, asked.fresh, changed);
    Ok((files.await?, commits))
}

async fn of_removed(git: &Git, tree: &Tree) -> Result<(Vec<ChangedFile>, u64), ReadError> {
    let worktree = Worktree {
        slug: tree.slug.clone(),
        name: tree.name.clone(),
        path: tree.path.clone(),
        branch: tree.branch.clone(),
        base_ref: tree.base_ref.clone(),
        base_commit: tree.base_commit.clone(),
        root: tree.root.clone(),
        folder_id: tree.folder_id.clone(),
        state: tree.state.clone(),
    };
    let (Some(started), Some(left)) = (&tree.base_commit, removed(git, &worktree).await) else {
        return Ok((Vec::new(), 0));
    };
    let fork = left.fork(git, started).await?;
    let files = changed_between(git, left.root, &fork, &left.head).await?;
    let commits = git.commits_ahead(left.root, &fork, &left.head).await?;
    Ok((files, commits))
}

/// Where a head landed: in its default branch here, or only in it as its remote has it, as when it merged on its host and
/// this computer hasn't pulled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landed {
    Here,
    There,
}

/// Where a head landed; none where it is still to merge.
async fn landed_in(
    git: &Git,
    root: &Path,
    head: &str,
    tip: &str,
    theirs: Option<&str>,
) -> Result<Option<Landed>, GitFailed> {
    if in_history(git, root, head, tip).await? {
        return Ok(Some(Landed::Here));
    }
    Ok(match theirs {
        Some(theirs) if theirs != tip && in_history(git, root, head, theirs).await? => {
            Some(Landed::There)
        }
        _ => None,
    })
}

/// Where a task's branch stands on its repository's remote, for pushing it without a connection: the remote it goes to,
/// whether that has the branch, how many commits of it it doesn't have, and the host's page for a new pull request from
/// it. None without a remote. What it has is what it said when last asked at this commit (`asked`, [`Keeping::remote_said`]);
/// not asked, only what git or Althar's own push noted here, which can miss a push made elsewhere: so then a count above none
/// isn't known.
///
/// [`Keeping::remote_said`]: super::keeping::Keeping::remote_said
async fn branch_remote_of(
    git: &Git,
    root: &Path,
    tree: &Tree,
    (head, asked): (&str, bool),
) -> Option<Value> {
    let remote = git
        .branch_remote_in(root, &tree.default_branch, tree.change_target)
        .await?;
    let on_remote = format!("refs/remotes/{remote}/{}", tree.branch);
    let noted = format!("{PUSHED}{}", tree.branch);
    let mut found = git
        .commits_of(root, &[&on_remote, &noted])
        .await
        .into_iter();
    let (there, pushed) = (found.next().flatten(), found.next().flatten());
    let pushed = pushed.filter(|_| !asked);
    let same = |commit: &Option<String>| commit.as_deref() == Some(head);
    // Its own commits, since it started, on nothing the remote is known to have: what a default branch merged in brought,
    // the remote has already.
    let counted = if same(&there) || same(&pushed) {
        Some(0)
    } else {
        let theirs = format!("--remotes={remote}");
        let mut args = vec!["rev-list", "--count", head, "--not"];
        args.extend(tree.base_commit.as_deref());
        args.push(&theirs);
        args.extend(pushed.as_deref());
        let said = git.outcome(&tree.path, args).await;
        said.is_ok()
            .then(|| said.stdout.parse::<i64>().unwrap_or(0))
    };
    // Where the branch goes: the remote's push URL, which can be a fork of the one it fetches from.
    let remotes = git
        .named_remotes(root, Which::Push)
        .await
        .unwrap_or_default();
    let url = remotes.into_iter().find(|one| one.name == remote);
    let page = match url {
        Some(one) => {
            let reached = git
                .reached_remote(&one.url, super::pull_page::is_hosted)
                .await;
            parse_remote(&reached).and_then(|at| {
                new_pull_request_link(&reached, &at, &tree.branch, &tree.default_branch)
            })
        }
        None => None,
    };
    Some(json!({
        "name": remote,
        "branch": &tree.branch,
        "pushed": there.is_some() || pushed.is_some(),
        "ahead": counted.filter(|counted| asked || *counted == 0),
        "newPullRequest": page,
    }))
}

/// A worktree's head against its pull request's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Against {
    pub local_head: Option<String>,
    pub unpushed: u64,
    /// How they parted, as the contract has it.
    pub diverged: Option<Value>,
}

/// What is known of a pull request's head, to look at a worktree against.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AskedAgainst {
    pub path: PathBuf,
    /// Its head as its host has it, the commit Althar last pushed to it, and the branch it goes into.
    pub head: Option<String>,
    pub sent: Option<String>,
    pub base: Option<String>,
    /// What crediting made each of those commits from: a push sends the branch's commits made again, and the branch stays
    /// on them as the lead made them where it couldn't be moved onto what went.
    pub made_from: Vec<(String, String)>,
    pub owner: Owner,
}

fn diverged(kind: &str, local: u64, on_pull_request: Option<u64>) -> Value {
    json!({ "kind": kind, "local": local, "onPullRequest": on_pull_request })
}

/// How many commits on a worktree's head its pull request doesn't have, what is still the person's to push; or, where the
/// branch no longer adds to it, how they parted. None where its folder isn't there.
pub async fn against(git: &Git, kept: &Trees, asked: &AskedAgainst) -> Option<Against> {
    if !git.notes().there(&asked.path).await {
        return None;
    }
    let cwd = asked.path.as_path();
    let known = |commit: &Option<String>| commit.clone().unwrap_or_default();
    let (head, sent, base) = (known(&asked.head), known(&asked.sent), known(&asked.base));
    let mut found = (git.commits_of(cwd, &["HEAD", &head, &sent, &base]).await).into_iter();
    let mut next = || found.next().flatten();
    let (local, on_host, ours, tip) = (next(), next(), next(), next());
    let Some(local) = local else {
        return Some(Against::default());
    };
    let none = Against {
        local_head: Some(local.clone()),
        ..Against::default()
    };
    // Its head a commit unknown here, and not what Althar pushed: someone else pushed to it.
    if WHOLE_ID.test(&head) && on_host.is_none() && head != sent {
        return Some(Against {
            diverged: Some(diverged("moved", 0, None)),
            ..none
        });
    }
    let Some(from) = on_host.or_else(|| ours.clone()) else {
        return Some(none);
    };
    // What follows from the commits is kept by them.
    let key = [Some(&from), ours.as_ref(), tip.as_ref(), Some(&local)];
    let key = key.map(|one| one.map_or("", String::as_str)).join(" ");
    let work =
        async |git: &Git| counted_against(git, asked, &local, &from, &ours, tip.as_deref()).await;
    let of = (cwd, &asked.owner);
    let said = kept.against.of(git, of, key, false, work).await;
    Some(said.unwrap_or(none))
}

async fn counted_against(
    git: &Git,
    asked: &AskedAgainst,
    local: &str,
    from: &str,
    ours: &Option<String>,
    tip: Option<&str>,
) -> Result<Against, GitFailed> {
    let cwd = asked.path.as_path();
    let ahead = |unpushed| Against {
        local_head: Some(local.to_owned()),
        unpushed,
        diverged: None,
    };
    let made = (asked.made_from.iter())
        .filter(|(credited, original)| credited == from && original != credited);
    for counted in std::iter::once(from).chain(made.map(|(_, original)| original.as_str())) {
        if in_history(git, cwd, counted, local).await? {
            return Ok(ahead(git.commits_ahead(cwd, counted, local).await?));
        }
    }
    let others: Vec<&str> = tip.into_iter().collect();
    // The same work on another history, as a branch left on what a squash-merge replaced holds it: only what it adds is the
    // person's to push, as a push makes it again on the pull request's head.
    if let Some(onto) = git.made_onto(cwd, from, local, &others).await {
        return Ok(ahead(onto.after.len() as u64));
    }
    let only = async |of: &str, not: &str| -> Result<u64, GitFailed> {
        let mut args = vec!["rev-list", "--count", of, "--not", not];
        args.extend(&others);
        let said = git.git(cwd, args.clone()).await?;
        (said.parse())
            .map_err(|_| GitFailed::telling(&args, cwd, format!("a count git wrote: {said}")))
    };
    let kind = if ours.as_deref() == Some(from) {
        "rewritten"
    } else {
        "moved"
    };
    Ok(Against {
        diverged: Some(diverged(
            kind,
            only(local, from).await?,
            Some(only(from, local).await?),
        )),
        ..ahead(0)
    })
}

/// How a branch stands to what its pull request is known to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ahead {
    /// Its folder isn't there.
    Gone,
    /// The worktree knows none of it.
    Unknown,
    /// The branch no longer has it, so a push would need forcing.
    Rewritten,
    /// By so many commits.
    By(u64),
}

/// `known`: the commits a pull request is known to have, the best word first, with what crediting made each from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AskedAhead {
    pub path: PathBuf,
    pub known: Vec<String>,
    pub made_from: Vec<(String, String)>,
}

pub async fn ahead(git: &Git, asked: &AskedAhead) -> Result<Ahead, GitFailed> {
    let cwd = asked.path.as_path();
    if !git.notes().there(cwd).await {
        return Ok(Ahead::Gone);
    }
    let mut revisions = vec!["HEAD"];
    revisions.extend(asked.known.iter().map(String::as_str));
    let mut found = git.commits_of(cwd, &revisions).await.into_iter();
    let head = match found.next().flatten() {
        Some(head) => head,
        None => git.commit_of(cwd, "HEAD").await?,
    };
    let Some(latest) = found.flatten().next() else {
        return Ok(Ahead::Unknown);
    };
    let made = (asked.made_from.iter())
        .filter(|(credited, original)| *credited == latest && *original != latest);
    for commit in
        std::iter::once(latest.as_str()).chain(made.map(|(_, original)| original.as_str()))
    {
        if git.is_under(cwd, commit, &head).await {
            return Ok(Ahead::By(git.count_between(cwd, commit, &head).await?));
        }
    }
    Ok(Ahead::Rewritten)
}
