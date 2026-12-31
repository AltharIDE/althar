//! What a repository's remotes are, and what is asked of them, fetched from them and pushed to them
//! (packages/runtime/src/kit/git/git.ts).

use std::path::Path;
use std::time::Duration;

use althar_domain::ChangeTarget;

use crate::address::redact_url;
use crate::failure::GitFailed;
use crate::forks::Remote;
use crate::js;
use crate::runner::{Git, MINUTE, Run};
use crate::said::git_fields;
use crate::sign_in::{Target, signed_in};

/// Where Althar keeps, by branch, the commit it last pushed of it: evidence the branch is published that git's own refs
/// don't have.
pub const PUSHED: &str = "refs/althar/pushed/";

/// Said with every push: what is named goes, and nothing the person's own config adds to theirs, their tags or their
/// submodules' commits.
pub const PUSH_ALONE: [&str; 2] = ["--no-follow-tags", "--recurse-submodules=no"];

/// Where Althar keeps, by branch, the head publishing found wholly in the branch it goes into, here or as its destination
/// had it: that head has nothing of its own to merge, and a commit after it does.
pub const IN_TARGET: &str = "refs/althar/in-target/";

/// How long a clone may take: a large repository on a slow line takes minutes.
pub const CLONE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// How long a fetch or a push to a remote by URL may take.
const TWO_MINUTES: Duration = Duration::from_secs(120);

/// How long a remote may take to answer what is only looked at, such as its default branch.
const SOON: Duration = Duration::from_secs(15);

/// The names default branches usually have, the likeliest first.
const COMMON_DEFAULTS: [&str; 4] = ["main", "master", "trunk", "develop"];

/// What every fetch is given first: tags come only where a refspec names them, and nothing is written to FETCH_HEAD, as
/// these run in the person's own repository too, where theirs is. A submodule that moved isn't fetched from its own remote
/// after it, as git does where one is checked out: that remote not answering would fail, or hold up, the whole fetch.
const FETCH: [&str; 5] = [
    "fetch",
    "--quiet",
    "--no-tags",
    "--no-write-fetch-head",
    "--recurse-submodules=no",
];

/// Which of a remote's addresses: what it fetches from, or what it pushes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Its one fetch URL.
    Fetch,
    /// The URLs it pushes to.
    Push,
}

/// A branch of a remote's, and the commit it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// The branch's name.
    pub name: String,
    /// The commit's id.
    pub commit: String,
}

/// Where a remote's branch is, as it said when asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchOn {
    /// On this commit.
    At(String),
    /// The remote has no such branch.
    NotThere,
    /// It can't be asked, as offline.
    Unasked,
}

/// A ref to fetch, and the ref here it goes into.
#[derive(Clone, Copy, Debug)]
pub struct RefInto<'a> {
    /// The ref on the remote.
    pub from: &'a str,
    /// The ref here.
    pub into: &'a str,
}

/// What `git push` is given besides the branch and where it goes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Push<'a> {
    /// What is pushed: a commit the person saw, or the worktree's head where there is none.
    pub commit: Option<&'a str>,
    /// The commit the branch must still be on there: then the push replaces what the branch has, and only that.
    pub lease: Option<&'a str>,
    /// The branch's name there, where it isn't the one here: the head of a pull request the task was attached to
    /// (ADR-052).
    pub onto: Option<&'a str>,
}

/// The id a text starts with, `^[0-9a-f]{40,64}`.
fn leading_id(text: &str) -> Option<&str> {
    let (id, _) = js::run(text, is_hex);
    (id.len() >= 40).then(|| id.get(..64).unwrap_or(id))
}

fn is_hex(c: char) -> bool {
    matches!(c, '0'..='9' | 'a'..='f')
}

/// Each branch `git ls-remote --heads` lists.
pub fn heads_of(listed: &str) -> Vec<Head> {
    let head = |line: &str| {
        let (id, rest) = js::run(line, is_hex);
        let name = rest.strip_prefix("\trefs/heads/")?;
        let whole = !name.is_empty() && js::line(name) == name;
        ((40..=64).contains(&id.len()) && whole).then(|| Head {
            name: name.to_owned(),
            commit: id.to_owned(),
        })
    };
    listed.split('\n').filter_map(head).collect()
}

/// Where the branch is, by what `git ls-remote --heads` listed: that very branch, as git lists each whose name ends in the
/// one asked for (`refs/heads/refs/heads/x` for `refs/heads/x`).
pub fn branch_in(listed: &str, branch: &str) -> BranchOn {
    let named = format!("\trefs/heads/{branch}");
    listed
        .split('\n')
        .find(|line| line.ends_with(&named))
        .and_then(leading_id)
        .map_or(BranchOn::NotThere, |id| BranchOn::At(id.to_owned()))
}

/// The branch HEAD is on, by `git ls-remote --symref`'s answer: `^ref: refs\/heads\/(\S+)\s+HEAD$`, line by line.
pub fn head_branch(said: &str) -> Option<&str> {
    js::lines(said).find_map(|line| {
        let rest = line.strip_prefix("ref: refs/heads/")?;
        let (branch, rest) = js::run(rest, |c| !js::is_space(c));
        let after = js::trim_start(rest);
        let spaced = !branch.is_empty() && after.len() < rest.len();
        (spaced && js::line(after) == "HEAD").then_some(branch)
    })
}

/// Whether a line of `git remote -v` is a remote's URL to fetch from, or to push to. A partial clone's to fetch from ends
/// in its filter, `(fetch) [blob:none]`: `\(fetch\)(?: \[.*\])?$`.
fn listed_for(which: Which, line: &str) -> bool {
    match which {
        Which::Push => line.ends_with("(push)"),
        Which::Fetch => {
            line.ends_with("(fetch)")
                || line
                    .rsplit_once("(fetch) [")
                    .and_then(|(_, filter)| filter.strip_suffix(']'))
                    .is_some_and(|filter| js::line(filter) == filter)
        }
    }
}

/// Each remote `git remote -v` lists, with its URL of that kind, without credentials, in the order git lists them.
pub fn remotes_in(listed: &str, which: Which) -> Vec<Remote> {
    listed
        .split('\n')
        .filter(|line| listed_for(which, line))
        .map(|line| {
            let (name, rest) = js::run(line, |c| !js::is_space(c));
            let (url, _) = js::run(js::trim_start(rest), |c| !js::is_space(c));
            Remote {
                name: name.to_owned(),
                url: redact_url(url),
            }
        })
        .collect()
}

/// The text without any that came before in it.
pub(crate) fn once_each(all: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    all.into_iter()
        .filter(|one| seen.insert(one.clone()))
        .collect()
}

/// A fetch that failed, kept in the debug log with all git said where its caller goes on without it: some ask for what
/// may not be there, as a branch before a tag, and a miss is no failure. A caller to which it is one uses
/// `Git::fetched_into`, and has git's reason.
fn logged_fetch(what: &str, failed: &GitFailed) {
    let fields = git_fields(failed);
    let field = |name: &str| {
        fields
            .iter()
            .find(|(field, _)| *field == name)
            .map(|(_, value)| value.as_str())
    };
    tracing::debug!(
        git_args = field("git_args"),
        git_cwd = field("git_cwd"),
        git_stderr = field("git_stderr"),
        git_code = field("git_code"),
        "Althar couldn't fetch {what}; going on without it: {failed}"
    );
}

impl Git {
    /// The commit a remote's branch is on, asked of the remote by URL, as a push would be: none where it has no such
    /// branch, or can't be asked.
    pub async fn remote_tip(&self, cwd: &Path, target: &Target, branch: &str) -> Option<String> {
        self.asked_remote_tip(cwd, target, branch)
            .await
            .ok()
            .flatten()
    }

    /// As `remote_tip`, but a remote that doesn't answer fails, rather than looking as if it hasn't the branch.
    pub async fn asked_remote_tip(
        &self,
        cwd: &Path,
        target: &Target,
        branch: &str,
    ) -> Result<Option<String>, GitFailed> {
        let named = format!("refs/heads/{branch}");
        let run = Run::new(["ls-remote", "--heads", &target.url, &named]);
        let listed = self.run(cwd, run.with(signed_in(target))).await?;
        Ok(match branch_in(&listed, branch) {
            BranchOn::At(commit) => Some(commit),
            BranchOn::NotThere | BranchOn::Unasked => None,
        })
    }

    /// Whether a remote, by URL, advertises any ref at all, a branch, a tag or any other: a repository just made on its
    /// host, with no commits yet, advertises none.
    pub async fn remote_has_refs(&self, cwd: &Path, target: &Target) -> Result<bool, GitFailed> {
        let run = Run::new(["ls-remote", &target.url]).with(signed_in(target));
        Ok(!self.run(cwd, run).await?.is_empty())
    }

    /// Fetches a remote's branch by URL into a ref here, as a push is signed in: the commit it is at, or git's failure
    /// where it can't be fetched.
    pub async fn fetched_into(
        &self,
        cwd: &Path,
        target: &Target,
        branch: &str,
        into: &str,
    ) -> Result<String, GitFailed> {
        let from = format!("refs/heads/{branch}");
        self.fetched_refs(cwd, target, &[RefInto { from: &from, into }])
            .await?;
        self.commit_of(cwd, into).await
    }

    /// As `fetched_into`, but none where it can't be fetched, the reason only in the log.
    pub async fn fetch_into(
        &self,
        cwd: &Path,
        target: &Target,
        branch: &str,
        into: &str,
    ) -> Option<String> {
        self.fetched_into(cwd, target, branch, into)
            .await
            .inspect_err(|failed| logged_fetch(&format!("a branch, {branch}"), failed))
            .ok()
    }

    /// Fetches refs from a remote by URL into refs here, as a push is signed in, each `from` into its `into`, forced, or
    /// git's failure. Tags aren't fetched, and nothing is written to FETCH_HEAD.
    pub async fn fetched_refs(
        &self,
        cwd: &Path,
        target: &Target,
        refs: &[RefInto<'_>],
    ) -> Result<(), GitFailed> {
        let specs: Vec<String> = refs
            .iter()
            .map(|RefInto { from, into }| format!("+{from}:{into}"))
            .collect();
        self.fetched(cwd, target, &specs).await
    }

    async fn fetched<S: AsRef<str>>(
        &self,
        cwd: &Path,
        source: &Target,
        specs: &[S],
    ) -> Result<(), GitFailed> {
        let args = FETCH
            .into_iter()
            .chain([source.url.as_str()])
            .chain(specs.iter().map(AsRef::as_ref));
        let run = Run::new(args).with(signed_in(source)).within(TWO_MINUTES);
        self.run(cwd, run).await.map(drop)
    }

    /// The branches a remote has, each with its commit, as it says now: none where it can't be asked.
    pub async fn remote_heads(&self, cwd: &Path, source: &Target) -> Option<Vec<Head>> {
        let run = Run::new(["ls-remote", "--heads", &source.url]).with(signed_in(source));
        Some(heads_of(&self.run(cwd, run).await.ok()?))
    }

    /// Where a remote's branch is, asked of it now.
    pub async fn branch_on(&self, cwd: &Path, source: &Target, branch: &str) -> BranchOn {
        let named = format!("refs/heads/{branch}");
        let run = Run::new(["ls-remote", "--heads", &source.url, &named])
            .with(signed_in(source))
            .within(SOON);
        match self.run(cwd, run).await {
            Ok(listed) => branch_in(&listed, branch),
            Err(_) => BranchOn::Unasked,
        }
    }

    /// Fetches refspecs as written, a `+` before one that may move however it likes: whether git could. Tags come only
    /// where a refspec names them, and nothing is written to FETCH_HEAD.
    pub async fn fetch_specs<S: AsRef<str>>(
        &self,
        cwd: &Path,
        source: &Target,
        refspecs: &[S],
    ) -> bool {
        self.fetched(cwd, source, refspecs).await.is_ok()
    }

    /// Clones a repository by URL into `folder`, a folder in `parent` not there yet, signed in as a push is: the header
    /// goes through git's environment, so it is in no process's arguments, nor in the clone's config after. Its `origin`
    /// is the URL. The person's own sign-in is used where there is no header.
    pub async fn clone_into(
        &self,
        parent: &Path,
        folder: &str,
        target: &Target,
    ) -> Result<String, GitFailed> {
        let run = Run::new(["clone", "--quiet", "--", &target.url, folder]);
        self.run(parent, run.with(signed_in(target)).within(CLONE_TIMEOUT))
            .await
    }

    /// The repository's default branch: what `remote` says (as git last saw it, or by asking it), else the first of the
    /// usual names that exists here, else `main`. Never the branch the person happens to have checked out, which may be a
    /// feature branch the push rules would then protect instead. A repository without that remote, as the place for chats
    /// with no project is, isn't asked over the network: an `ls-remote` waits for the window to open, and a project made
    /// at startup would wait for it forever.
    pub async fn default_branch(&self, cwd: &Path, remote: &str) -> String {
        let its = format!("refs/remotes/{remote}/");
        let head = format!("{its}HEAD");
        if let Ok(named) = self.git(cwd, ["symbolic-ref", "--quiet", &head]).await {
            return js::slice_from(&named, js::length(&its));
        }
        if let Some(branch) = self.asked_default_branch(cwd, remote).await {
            return branch;
        }
        for branch in COMMON_DEFAULTS {
            if self.branch_exists(cwd, branch).await {
                return branch.to_owned();
            }
        }
        "main".to_owned()
    }

    /// The branch a remote's HEAD is on, asked of it where the clone has it.
    async fn asked_default_branch(&self, cwd: &Path, remote: &str) -> Option<String> {
        let remotes = self.git(cwd, ["remote"]).await.ok()?;
        remotes.split('\n').find(|name| *name == remote)?;
        let said = self
            .git_within(SOON, cwd, ["ls-remote", "--symref", remote, "HEAD"])
            .await
            .ok()?;
        head_branch(&said).map(str::to_owned)
    }

    /// Brings a remote branch up to date locally, as `refs/remotes/<remote>/<branch>`; false when that can't be done, as
    /// offline. Named whole, so a branch the clone has never fetched lands there too, cut on the host a minute ago or
    /// outside what the clone's own fetch takes (a clone of one branch, or a remote added with one).
    pub async fn fetch_branch(&self, cwd: &Path, branch: &str, remote: &str) -> bool {
        let spec = format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}");
        let args = FETCH.into_iter().chain([remote, &spec]);
        self.git_within(MINUTE, cwd, args).await.is_ok()
    }

    /// Fetches every branch of a remote, quietly: false where it couldn't be reached.
    pub async fn fetch_remote(&self, cwd: &Path, remote: &str) -> bool {
        let args = FETCH.into_iter().chain([remote]);
        self.git_within(MINUTE, cwd, args).await.is_ok()
    }

    /// Every remote's fetch URL, without credentials, each once.
    pub async fn remote_urls(&self, cwd: &Path) -> Result<Vec<String>, GitFailed> {
        let listed = self.git(cwd, ["remote", "-v"]).await?;
        let urls = remotes_in(&listed, Which::Fetch)
            .into_iter()
            .map(|remote| remote.url)
            .filter(|url| !url.is_empty());
        Ok(once_each(urls))
    }

    /// Each remote by name, with its fetch URL (or the URLs it pushes to) without credentials, in the order git lists
    /// them.
    pub async fn named_remotes(&self, cwd: &Path, which: Which) -> Result<Vec<Remote>, GitFailed> {
        let listed = self.git(cwd, ["remote", "-v"]).await?;
        let mut remotes = remotes_in(&listed, which);
        remotes.retain(|remote| !remote.name.is_empty() && !remote.url.is_empty());
        Ok(remotes)
    }

    /// The remote a task's branch goes to with the person's own git. A fork's go to the fork, or the repository it was
    /// forked from, by whatever name the clone has it, where the person chose that, whichever its default branch follows:
    /// a fork's usually follows its parent, as that is where it comes from; none where that repository is among none of
    /// the clone's remotes, rather than the fork the person chose against, until they add it. Any other's goes where its
    /// work goes.
    pub async fn branch_remote_in(
        &self,
        cwd: &Path,
        base: &str,
        target: Option<ChangeTarget>,
    ) -> Option<String> {
        let remotes = self
            .named_remotes(cwd, Which::Fetch)
            .await
            .unwrap_or_default();
        let Some(fork) = self.forks().fork_of(&remotes) else {
            return self.remote_of(cwd, base).await;
        };
        if target == Some(ChangeTarget::UpstreamBranch) {
            fork.upstream.remote
        } else {
            Some(fork.fork.remote)
        }
    }

    /// The remote a repository's work goes to, as the person's own git would send it: the one its default branch follows,
    /// else `origin`, else its only remote; none where it has none, or several and no way to tell. A default branch that
    /// follows a branch here (`.`), or a bare URL, follows no remote.
    pub async fn remote_of(&self, cwd: &Path, base: &str) -> Option<String> {
        let remotes = self
            .named_remotes(cwd, Which::Fetch)
            .await
            .unwrap_or_default();
        let names = once_each(remotes.into_iter().map(|remote| remote.name));
        let named = format!("refs/heads/{base}");
        let followed = self
            .outcome(
                cwd,
                ["for-each-ref", "--format=%(upstream:remotename)", &named],
            )
            .await;
        if followed.is_ok() && names.contains(&followed.stdout) {
            return Some(followed.stdout);
        }
        if names.iter().any(|name| name == "origin") {
            return Some("origin".to_owned());
        }
        match <[String; 1]>::try_from(names) {
            Ok([only]) => Some(only),
            Err(_) => None,
        }
    }

    /// A repository's branches on a remote, as this computer last fetched them, `first` first and the rest by name: what
    /// Work toward and the plan card offer. `first` alone where git can't say.
    pub async fn remote_branches(
        &self,
        repository: &Path,
        remote: &str,
        first: &str,
    ) -> Vec<String> {
        let refs = format!("refs/remotes/{remote}");
        let args = ["for-each-ref", "--format=%(refname:lstrip=3)", &refs];
        let listed = self.git(repository, args).await.unwrap_or_default();
        branches_after(first, &listed)
    }

    /// Pushes HEAD, or a commit, to a branch of a remote by URL, never forced, unless a lease names the commit the branch
    /// must still be on there: then it replaces what the branch has, and only that (`--force-with-lease`), so commits
    /// someone else pushed meanwhile are never lost. Pushed, the branch is kept under `PUSHED`. The header that signs the
    /// push in goes to git through its environment, so it is in no process's arguments.
    pub async fn push_to(
        &self,
        cwd: &Path,
        target: &Target,
        branch: &str,
        push: Push<'_>,
    ) -> Result<String, GitFailed> {
        let commit = push.commit.unwrap_or("HEAD");
        let onto = push.onto.unwrap_or(branch);
        let lease = push
            .lease
            .map(|lease| format!("--force-with-lease=refs/heads/{onto}:{lease}"));
        let spec = format!("{commit}:refs/heads/{onto}");
        let args = ["push", "--quiet", "--no-verify"]
            .into_iter()
            .chain(PUSH_ALONE)
            .chain(lease.as_deref())
            .chain([target.url.as_str(), &spec]);
        let run = Run::new(args).with(signed_in(target)).within(TWO_MINUTES);
        let said = self.run(cwd, run).await?;
        // A push by URL moves no remote-tracking ref: Althar keeps its own, so the branch is known here to be published.
        let kept = format!("{PUSHED}{branch}");
        let _ = self.git(cwd, ["update-ref", &kept, commit]).await;
        Ok(said)
    }
}

/// The branches a remote's refs name, `first` first and the rest by name, each once.
pub fn branches_after(first: &str, listed: &str) -> Vec<String> {
    let names = listed
        .split('\n')
        .filter(|name| !name.is_empty() && *name != "HEAD" && *name != first);
    let mut names = once_each(names.map(str::to_owned));
    names.sort_by(|a, b| js::by_language(a, b));
    names.insert(0, first.to_owned());
    names
}
