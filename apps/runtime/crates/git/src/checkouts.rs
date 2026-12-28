//! Repositories and worktrees made, put back and looked at (packages/runtime/src/kit/git/git.ts).

use std::fs;
use std::path::Path;

use crate::commits::althar_identity;
use crate::environment::{READ_COPY, Variables};
use crate::failure::GitFailed;
use crate::files::{Making, clean_up, node_says, quoted};
use crate::js;
use crate::paths;
use crate::remotes::once_each;
use crate::runner::{Git, Run};

/// What a status says of submodules: never one from inside them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Submodules {
    /// Their state is left out.
    #[default]
    LeftOut,
    /// Only whether each is at the commit recorded for it.
    AtTheirCommit,
}

impl Git {
    /// The top of the repository a path is in.
    pub async fn top_level(&self, path: &Path) -> Result<String, GitFailed> {
        self.git(path, ["rev-parse", "--show-toplevel"]).await
    }

    /// The commit a ref points at.
    pub async fn commit_of(&self, cwd: &Path, name: &str) -> Result<String, GitFailed> {
        let commit = format!("{name}^{{commit}}");
        self.git(cwd, ["rev-parse", "--verify", "--quiet", &commit])
            .await
    }

    /// Makes a new repository in the empty folder `path`, on `main`, with a first commit and nothing in it, so a task has
    /// a commit to branch from. The commit is the person's, as git knows them; where git doesn't, Althar's. It is never
    /// signed, as signing could wait on a passphrase nobody is asked for.
    pub async fn start_repository(&self, path: &Path) -> Result<(), GitFailed> {
        self.git(path, ["init", "--quiet", "--initial-branch=main"])
            .await?;
        self.commit_first(path).await
    }

    /// A repository's first commit, of what is staged: the person's, as git knows them, else Althar's, and never signed,
    /// as signing could wait on a passphrase nobody is asked for. Empty where nothing is staged.
    pub async fn commit_first(&self, path: &Path) -> Result<(), GitFailed> {
        let known = self.git(path, ["var", "GIT_COMMITTER_IDENT"]).await.is_ok();
        let run = Run::new([
            "commit",
            "--quiet",
            "--allow-empty",
            "--no-gpg-sign",
            "--no-verify",
            "--message",
            "Initial commit",
        ]);
        let who = if known {
            Variables::new()
        } else {
            althar_identity()
        };
        self.run(path, run.with(who)).await.map(drop)
    }

    /// Whether a local branch exists.
    pub async fn branch_exists(&self, cwd: &Path, branch: &str) -> bool {
        let named = format!("refs/heads/{branch}");
        self.git(cwd, ["show-ref", "--verify", "--quiet", &named])
            .await
            .is_ok()
    }

    /// The branch checked out, or none when HEAD is detached.
    pub async fn current_branch(&self, cwd: &Path) -> Option<String> {
        self.git(cwd, ["symbolic-ref", "--quiet", "--short", "HEAD"])
            .await
            .ok()
    }

    /// Adds a worktree on a new branch from a base.
    pub async fn add_worktree(
        &self,
        repository: &Path,
        path: &Path,
        branch: &str,
        base: &str,
    ) -> Result<String, GitFailed> {
        let path = path.to_string_lossy();
        self.git(repository, ["worktree", "add", "-b", branch, &path, base])
            .await
    }

    /// Adds a worktree with no branch, detached at a commit: a plain task's, until its lead first changes the repository.
    pub async fn add_detached_worktree(
        &self,
        repository: &Path,
        path: &Path,
        commit: &str,
    ) -> Result<String, GitFailed> {
        let path = path.to_string_lossy();
        self.git(repository, ["worktree", "add", "--detach", &path, commit])
            .await
    }

    /// Puts back a worktree whose folder is gone, on the branch it had: git forgets the missing one first.
    pub async fn restore_worktree(
        &self,
        repository: &Path,
        path: &Path,
        branch: &str,
    ) -> Result<String, GitFailed> {
        self.git(repository, ["worktree", "prune"]).await?;
        let path = path.to_string_lossy();
        self.git(repository, ["worktree", "add", &path, branch])
            .await
    }

    /// Puts back a worktree whose folder is gone that never had a branch, detached where it started.
    pub async fn restore_detached_worktree(
        &self,
        repository: &Path,
        path: &Path,
        commit: &str,
    ) -> Result<String, GitFailed> {
        self.git(repository, ["worktree", "prune"]).await?;
        self.add_detached_worktree(repository, path, commit).await
    }

    /// Has git repair the link between a worktree and its repository, from the repository's main checkout (`git worktree
    /// repair`): both sides, the worktree's `.git` file and the repository's record of it. Nothing is moved, removed or
    /// reset. What git said of it, or its failure.
    pub async fn repair_worktree(&self, root: &Path, folder: &Path) -> Result<String, GitFailed> {
        let folder = folder.to_string_lossy();
        let run = Run::new(["worktree", "repair", &folder]);
        let answer = self.run_process(root, &run).await;
        if answer.failure.is_some() {
            return Err(self.failed_with(&run.args, root, answer));
        }
        let said = format!("{}\n{}", answer.stdout, answer.stderr);
        Ok(js::trim(&said).to_owned())
    }

    /// Changes not committed in a checkout, its own files only, so git never runs a status inside a submodule. That one
    /// runs from the submodule's folder, where in the document portal getcwd fails, and a submodule the merge leaves alone
    /// never needs reading. A failed read stays a failure, even when git wrote no status. Untracked files are checked
    /// separately by the merge.
    pub async fn tracked_status(
        &self,
        cwd: &Path,
        submodules: Submodules,
    ) -> Result<String, GitFailed> {
        let ignored = match submodules {
            Submodules::LeftOut => "--ignore-submodules=all",
            Submodules::AtTheirCommit => "--ignore-submodules=dirty",
        };
        let args = ["status", "--porcelain", "--untracked-files=no", ignored];
        self.looking().git(cwd, args).await
    }

    /// Makes a copy to read someone else's code in a new folder, `path`, checked out detached at `commit`, with `refs` of
    /// its own: a repository of its own that borrows the person's repository's objects (`objects/info/alternates`), never
    /// a worktree of it, so none of its config applies. It is marked a copy before git first runs in it, and git runs
    /// there without the person's config or the system's (`environment::is_read_copy`): no filter, diff or merge driver is
    /// defined, so none that the code's `.gitattributes` chooses runs, as checking it out, reading its status or its diff
    /// would otherwise run it, in the copy, where a program it starts finds the code's own modules first. A copy git
    /// couldn't finish, or was stopped in making, is removed.
    pub async fn add_read_copy(
        &self,
        repository: &Path,
        path: &Path,
        commit: &str,
        refs: &[(&str, &str)],
    ) -> Result<(), GitFailed> {
        if path.exists() {
            return Err(GitFailed::telling(
                &["init"],
                path,
                "The copy’s folder is taken.",
            ));
        }
        let objects = self
            .git(repository, ["rev-parse", "--git-path", "objects"])
            .await?;
        let objects = paths::resolve(repository, objects);
        let making = Making::new(path);
        let made = self.make_read_copy(&objects, path, commit, refs).await;
        if made.is_err() {
            clean_up(path.to_owned(), "a read copy that was never finished").await;
        }
        making.done();
        made
    }

    async fn make_read_copy(
        &self,
        objects: &Path,
        path: &Path,
        commit: &str,
        refs: &[(&str, &str)],
    ) -> Result<(), GitFailed> {
        let own = path.join(".git");
        write_new(path, &own.join(READ_COPY), "")?;
        let format = (js::length(commit) == 64).then_some("--object-format=sha256");
        self.git(path, ["init", "--quiet"].into_iter().chain(format))
            .await?;
        let alternates = own.join("objects").join("info").join("alternates");
        write_new(path, &alternates, &format!("{}\n", objects.display()))?;
        for (name, at) in refs {
            self.git(path, ["update-ref", name, at]).await?;
        }
        self.git(path, ["checkout", "--quiet", "--detach", commit])
            .await
            .map(drop)
    }

    /// Of `paths`, those git leaves out of a worktree for its ignore rules (its own .gitignore files, its info/exclude,
    /// the person's global ignores): a file it doesn't track that one of them matches. Asked on its input, never in its
    /// arguments.
    pub async fn ignored_among<S: AsRef<str>>(
        &self,
        cwd: &Path,
        paths: &[S],
    ) -> Result<Vec<String>, GitFailed> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let args = ["check-ignore", "-z", "--stdin"];
        let asked: String = paths
            .iter()
            .flat_map(|path| [path.as_ref(), "\0"])
            .collect();
        let answer = self.run_process(cwd, &Run::new(args).reading(asked)).await;
        match answer.code() {
            0 => Ok(listed_paths(&answer.stdout).map(str::to_owned).collect()),
            // None of them is ignored.
            1 => Ok(Vec::new()),
            _ => Err(GitFailed::telling(&args, cwd, js::trim(&answer.stderr))),
        }
    }

    /// The files git tracks that the worktree hasn't committed: changed, staged or deleted; by path, sorted.
    pub async fn changed_files(&self, cwd: &Path) -> Result<Vec<String>, GitFailed> {
        let args = ["diff", "--name-only", "-z", "HEAD"];
        Ok(paths_of(&self.exactly(cwd, args).await?))
    }

    /// The files git doesn't track in the worktree, ignored files aside; by path, sorted.
    pub async fn untracked_files(&self, cwd: &Path) -> Result<Vec<String>, GitFailed> {
        let args = ["ls-files", "-z", "--others", "--exclude-standard"];
        Ok(paths_of(&self.exactly(cwd, args).await?))
    }

    /// The files the worktree hasn't committed, changed, new or deleted, ignored files aside; by path, sorted.
    pub async fn uncommitted_files(&self, cwd: &Path) -> Result<Vec<String>, GitFailed> {
        let mut all = self.changed_files(cwd).await?;
        all.extend(self.untracked_files(cwd).await?);
        let mut all = once_each(all);
        all.sort_by(|a, b| js::by_units(a, b));
        Ok(all)
    }
}

/// Writes a file of a read copy, its folders with it. A failure is said as the copy's.
fn write_new(copy: &Path, file: &Path, text: &str) -> Result<(), GitFailed> {
    let failed = |error: &std::io::Error, call: &str, at: &Path| {
        GitFailed::telling(&["init"], copy, node_says(error, call, &quoted(at)))
    };
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(|error| failed(&error, "mkdir", folder))?;
    }
    fs::write(file, text).map_err(|error| failed(&error, "open", file))
}

/// Each path git listed with `-z`, as it is, never quoted, whatever characters it has.
fn listed_paths(said: &str) -> impl Iterator<Item = &str> {
    said.split('\0').filter(|path| !path.is_empty())
}

/// Paths as git lists them with `-z`, sorted.
pub fn paths_of(said: &str) -> Vec<String> {
    let mut paths: Vec<String> = listed_paths(said).map(str::to_owned).collect();
    paths.sort_by(|a, b| js::by_units(a, b));
    paths
}
