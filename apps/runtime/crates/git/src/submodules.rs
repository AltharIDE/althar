//! What a checkout and its submodules hold that is nowhere else (packages/runtime/src/kit/git/submodules.ts), asked before the
//! folder goes.
//!
//! Git's own answers leave a submodule's out in more ways than one: a diff says nothing of new files in one, `.gitmodules` or
//! a config can have it ignored whole, and files put where one isn't checked out are named by nothing. So each is asked for
//! itself, those inside it too, each a repository like any other.

use std::fs;
use std::path::{Path, PathBuf};

use crate::checkouts::paths_of;
use crate::failure::GitFailed;
use crate::js;
use crate::remotes::once_each;
use crate::runner::Git;

/// A submodule, as an index or a commit names it.
struct Link {
    /// The commit recorded for it.
    commit: String,
    /// Where it is, from the root of the repository it is in.
    path: String,
}

/// The submodules in what `ls-files -s -z` and `ls-tree -r -z` list: `<mode> …<commit>…\t<path>`.
fn links_in(listed: &str) -> Vec<Link> {
    let link = |line: &str| {
        let (said, path) = line.strip_prefix("160000 ")?.split_once('\t')?;
        let is_commit = |word: &&str| word.len() >= 40;
        let commit = said.split(' ').find(is_commit)?.to_owned();
        let path = path.to_owned();
        Some(Link { commit, path })
    };
    listed.split('\0').filter_map(link).collect()
}

/// What there is where a submodule goes.
enum There {
    /// A repository, checked out.
    CheckedOut,
    /// None: only these files, by their paths in it.
    Files(Vec<String>),
}

fn there_at(path: &Path) -> std::io::Result<There> {
    let missing = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
    match fs::symlink_metadata(path.join(".git")) {
        Ok(_) => return Ok(There::CheckedOut),
        Err(error) if missing(&error) => {}
        // A file in its place, which the repository it is in names itself.
        Err(_) if !path.is_dir() => return Ok(There::Files(Vec::new())),
        Err(error) => return Err(error),
    }
    let (mut files, mut left) = (Vec::new(), vec![path.to_owned()]);
    while let Some(next) = left.pop() {
        let entries = match fs::read_dir(&next) {
            Ok(entries) => entries,
            Err(error) if missing(&error) => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                left.push(entry.path());
            } else if let Ok(inside) = entry.path().strip_prefix(path) {
                files.push(inside.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(There::Files(files))
}

/// The repositories of its submodules a checkout's git folder keeps, those inside them too, checked out now or not.
fn kept_in(git_folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut left = vec![git_folder.join("modules")];
    while let Some(next) = left.pop() {
        let entries = match fs::read_dir(&next) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if next.join("HEAD").is_file() {
            left.push(next.join("modules"));
            found.push(next);
            continue;
        }
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                left.push(entry.path());
            }
        }
    }
    Ok(found)
}

async fn on_disk<T: Send + 'static>(
    cwd: &Path,
    look: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, GitFailed> {
    let failed = |error: String| GitFailed::telling(&["submodule"], cwd, error);
    match tokio::task::spawn_blocking(look).await {
        Ok(looked) => looked.map_err(|error| failed(error.to_string())),
        Err(error) => Err(failed(error.to_string())),
    }
}

fn sorted(files: Vec<String>) -> Vec<String> {
    let mut all = once_each(files);
    all.sort_by(|a, b| js::by_units(a, b));
    all
}

impl Git {
    async fn links(&self, cwd: &Path) -> Result<Vec<Link>, GitFailed> {
        let listed = self.exactly(cwd, ["ls-files", "-s", "-z"]).await?;
        let mut links = links_in(&listed);
        // One a merge left in conflict is listed once for each side.
        links.dedup_by(|a, b| a.path == b.path);
        Ok(links)
    }

    /// Whether git answers for `cwd` as a repository of its own, not for one it is in.
    async fn at_a_top(&self, cwd: &Path) -> Result<(), GitFailed> {
        let args = ["rev-parse", "--show-cdup"];
        if self.git(cwd, args).await?.is_empty() {
            return Ok(());
        }
        let not = "fatal: not a repository of its own".to_owned();
        Err(GitFailed::telling(&args, cwd, not))
    }

    /// The files a checkout hasn't committed, and those its submodules haven't, each by its path from the checkout's root.
    async fn uncommitted_in(&self, cwd: &Path) -> Result<(Vec<String>, Vec<String>), GitFailed> {
        let (mut own, mut in_submodules) = (Vec::new(), Vec::new());
        let mut left = vec![(cwd.to_owned(), String::new())];
        while let Some((at, inside)) = left.pop() {
            self.at_a_top(&at).await?;
            // A submodule's own files are asked of it; here, only whether it is where its repository says.
            let changed = [
                "diff",
                "--name-only",
                "-z",
                "--ignore-submodules=dirty",
                "HEAD",
            ];
            let changed = paths_of(&self.exactly(&at, changed).await?);
            let new = self.untracked_files(&at).await?;
            let named = changed.iter().chain(&new);
            let all = if inside.is_empty() {
                &mut own
            } else {
                &mut in_submodules
            };
            all.extend(named.map(|file| format!("{inside}{file}")));
            for link in self.links(&at).await? {
                let (there, within) = (at.join(&link.path), format!("{inside}{}/", link.path));
                let look = there.clone();
                match on_disk(&at, move || there_at(&look)).await? {
                    There::CheckedOut => left.push((there, within)),
                    There::Files(files) => {
                        in_submodules.extend(files.iter().map(|file| format!("{within}{file}")));
                    }
                }
            }
        }
        Ok((own, in_submodules))
    }

    /// The files a checkout and its submodules haven't committed, changed, new or deleted, ignored files aside, whatever its
    /// config leaves out: by path from its root, sorted. A submodule at another commit than the one recorded is one of them.
    /// So is every file where one isn't checked out, ignored or not.
    pub async fn uncommitted_whole(&self, cwd: &Path) -> Result<Vec<String>, GitFailed> {
        let (mut all, in_submodules) = self.uncommitted_in(cwd).await?;
        all.extend(in_submodules);
        Ok(sorted(all))
    }

    /// Those of them in its submodules, which a commit in it doesn't take.
    pub async fn uncommitted_in_submodules(&self, cwd: &Path) -> Result<Vec<String>, GitFailed> {
        Ok(sorted(self.uncommitted_in(cwd).await?.1))
    }

    /// How many commits in a checkout's submodules, those inside them too, no remote is known to have: a worktree keeps their
    /// repositories for itself, so they go with it. Those its repository recorded at `from`, where its work started, came from
    /// elsewhere, as one fetched alone does, which no branch of the remote's names. A tag says nothing: a clone brings those
    /// of commits on no branch.
    pub async fn commits_in_submodules(
        &self,
        cwd: &Path,
        from: Option<&str>,
    ) -> Result<u64, GitFailed> {
        let git_folder = self.git(cwd, ["rev-parse", "--absolute-git-dir"]).await?;
        let git_folder = PathBuf::from(git_folder);
        let mut repositories = on_disk(cwd, move || kept_in(&git_folder)).await?;
        let mut came = Vec::new();
        let mut left = vec![(cwd.to_owned(), from.map(str::to_owned))];
        while let Some((at, from)) = left.pop() {
            let was = match &from {
                Some(from) => self.exactly(&at, ["ls-tree", "-r", "-z", from]).await,
                None => Ok(String::new()),
            };
            // Not known there, nothing is said of where it came from.
            let was = links_in(&was.unwrap_or_default());
            came.extend(was.iter().map(|link| link.commit.clone()));
            for link in self.links(&at).await? {
                let there = at.join(&link.path);
                let dot_git = there.join(".git");
                let kind = on_disk(&at, move || Ok(fs::symlink_metadata(dot_git).ok())).await?;
                let Some(kind) = kind else { continue };
                // One that keeps its repository in it, as one made there before it was added.
                if kind.is_dir() {
                    let own = there.join(".git");
                    let inside = own.clone();
                    repositories.push(own);
                    repositories.extend(on_disk(&at, move || kept_in(&inside)).await?);
                }
                let was = was.iter().find(|was| was.path == link.path);
                left.push((there, was.map(|was| was.commit.clone())));
            }
        }
        let mut commits = 0;
        for repository in repositories {
            // Said where its files are, as those of one not checked out now are at no place git can go to.
            let itself = repository.to_string_lossy();
            let files = format!("--work-tree={itself}");
            let args = [
                "--git-dir=.",
                &files,
                "rev-list",
                "--count",
                "HEAD",
                "--exclude=refs/tags/*",
                "--all",
                "--not",
                "--remotes",
                "--ignore-missing",
            ];
            let came = came.iter().map(String::as_str);
            let args = args.into_iter().chain(came).chain(["--"]);
            let count = self.git(&repository, args).await?;
            commits += count.parse::<u64>().unwrap_or(1);
        }
        Ok(commits)
    }
}
