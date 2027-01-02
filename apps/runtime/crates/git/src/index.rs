//! What a worktree holds, read without touching it (packages/runtime/src/kit/git/git.ts, `untouched` and `treeOf`): on a
//! copy of its index, so the agent's own staging, or the person's, stays as it was.

use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};

use crate::environment::Variables;
use crate::failure::GitFailed;
use crate::files::{Aside, copy_with_time};
use crate::paths;
use crate::runner::{Git, Run};

/// Althar's own folder in a worktree, `.althar/`: its scratch, canvases, evidence and saved CI logs, whether or not the
/// repository ignores it. Never the work itself.
pub const ALTHAR_FOLDER: &str = ".althar";

/// A copy of a worktree's index, in a folder of its own, which goes with it.
struct IndexCopy {
    folder: Aside,
    index: PathBuf,
}

impl IndexCopy {
    /// Git's environment on this index.
    fn env(&self) -> Variables {
        Variables::from([(
            "GIT_INDEX_FILE".to_owned(),
            self.index.to_string_lossy().into_owned(),
        )])
    }
}

impl Git {
    /// A copy of a worktree's index, in a folder of its own: git may refresh the copy as it reads, never the worktree's
    /// own. It keeps the index's own time. Git trusts a file whose size and times match what the index recorded, unless
    /// it was written in the same moment as the index (racily clean), when it reads it again: a copy made now would
    /// trust a file changed in that moment to the same size, as a checkout and an edit just after it do, and leave the
    /// edit out. A failure is said as `args`', which it was made for.
    async fn index_copy(&self, cwd: &Path, args: &[&str]) -> Result<IndexCopy, GitFailed> {
        let named = self.git(cwd, ["rev-parse", "--git-path", "index"]).await?;
        let index = paths::resolve(cwd, named);
        let temporary = self.environment().temporary();
        // Copied off the thread that asks: an index can be megabytes, and the disk busy.
        let copied = tokio::task::spawn_blocking(move || {
            let folder = Aside::new(&temporary, "althar-index-")?;
            let copy = folder.path().join("index");
            // No index yet, as in a repository nothing was ever staged in: git reads none.
            copy_with_time(&index, &copy)?;
            Ok(IndexCopy {
                folder,
                index: copy,
            })
        });
        copied
            .await
            .unwrap_or_else(|gone| Err(gone.to_string()))
            .map_err(|said: String| GitFailed::telling(args, cwd, said))
    }

    /// Runs `work`'s git commands in a folder someone else is working in, another task's worktree or the person's
    /// checkout, without touching it: on a copy of its index, which `git diff` would otherwise refresh and write back
    /// under its lock, and with git's optional locks off. What it reads of the files themselves it only reads. The copy
    /// goes once the work ends.
    pub async fn untouched<Fut: Future>(
        &self,
        cwd: &Path,
        work: impl FnOnce(Self) -> Fut,
    ) -> Result<Fut::Output, GitFailed> {
        let copy = self.index_copy(cwd, &["diff"]).await?;
        let mut aside = copy.env();
        aside.insert("GIT_OPTIONAL_LOCKS".to_owned(), "0".to_owned());
        let done = work(self.beside(aside)).await;
        copy.folder
            .clean("where another task's worktree was read")
            .await;
        Ok(done)
    }

    /// Runs git's commands one after another on a copy of a worktree's index: what the last one said.
    async fn staged_aside(&self, cwd: &Path, commands: &[&[&str]]) -> Result<String, GitFailed> {
        let copy = self.index_copy(cwd, &["add", "-A"]).await?;
        let mut said = Ok(String::new());
        for args in commands {
            said = self.run(cwd, Run::new(*args).with(copy.env())).await;
            if said.is_err() {
                break;
            }
        }
        // The index's copy goes as best it can: a folder git still holds a moment after it exits leaves the tree as it
        // was read.
        copy.folder.clean("where a worktree's tree was read").await;
        said
    }

    /// The files of `listed`, as `git update-index -z --index-info` reads them, that a worktree doesn't have as they are there:
    /// as git itself compares them, by an index of their own, so what a file is written through, its line ends or a filter,
    /// is no difference.
    pub async fn unlike(&self, cwd: &Path, listed: String) -> Result<HashSet<String>, GitFailed> {
        let info = ["update-index", "-z", "--index-info"];
        if listed.is_empty() {
            return Ok(HashSet::new());
        }
        let folder = Aside::new(&self.environment().temporary(), "althar-index-")
            .map_err(|said| GitFailed::telling(&info, cwd, said))?;
        let index = folder.path().join("index");
        let copy = IndexCopy { folder, index };
        let read = async {
            let making = Run::new(info).with(copy.env()).reading(listed);
            self.run(cwd, making).await?;
            // It says by its code that a file needs an update, which is what is read next.
            let refresh = Run::new(["update-index", "-q", "--refresh"]).with(copy.env());
            self.run_process(cwd, &refresh).await;
            let differ = ["diff-files", "--name-only", "-z"];
            self.run(cwd, Run::new(differ).with(copy.env()).exactly())
                .await
        };
        let read = read.await;
        copy.folder.clean("where files were compared").await;
        let unlike = read?;
        let unlike = unlike.split('\0').filter(|path| !path.is_empty());
        Ok(unlike.map(str::to_owned).collect())
    }

    /// What a worktree holds, as a tree id: tracked and untracked files alike, ignored ones aside, so any edit changes
    /// it. It stages into a copy of the index, leaving the agent's own staging as it was.
    pub async fn tree_of(&self, cwd: &Path) -> Result<String, GitFailed> {
        self.tree_with(cwd, &[]).await
    }

    /// As `tree_of`, with the files at `paths` in it though they are ignored: each a file, or nothing there.
    pub async fn tree_with(&self, cwd: &Path, paths: &[String]) -> Result<String, GitFailed> {
        let copy = self.index_copy(cwd, &["add", "-A"]).await?;
        let on = |args: &[&str]| Run::new(args).with(copy.env());
        let read = async {
            self.run(cwd, on(&["add", "-A"])).await?;
            if !paths.is_empty() {
                let asked: String = paths.iter().flat_map(|path| [path, "\0"]).collect();
                let update = ["update-index", "--add", "--remove", "-z", "--stdin"];
                self.run(cwd, on(&update).reading(asked)).await?;
            }
            self.run(cwd, on(&["write-tree"])).await
        };
        let read = read.await;
        // The index's copy goes as best it can, as `staged_aside`'s does.
        copy.folder.clean("where a worktree's tree was read").await;
        read
    }

    /// What a worktree holds as its work, as a tree id: as `tree_of`, but Althar's own folder as its head commit has it,
    /// so what a lead keeps there, a screenshot it hands as evidence, say, never counts, in a repository that doesn't
    /// ignore it. Staging never goes into that folder: a clone the lead left there, with or without commits, is never
    /// read.
    pub async fn work_tree_of(&self, cwd: &Path) -> Result<String, GitFailed> {
        self.staged_aside(
            cwd,
            &[
                &["add", "-A", "--", ".", ":(exclude).althar"],
                &["reset", "-q", "HEAD", "--", ALTHAR_FOLDER],
                &["write-tree"],
            ],
        )
        .await
    }

    /// A tree's work, as a tree id: the tree with Althar's own folder taken out of it, or the tree itself where it has
    /// none. Every other entry is as it was, a submodule's commit too, whatever the repository's settings would have a
    /// diff skip.
    async fn work_of(&self, cwd: &Path, tree: &str) -> Result<String, GitFailed> {
        let tree = format!("{tree}^{{tree}}");
        let listed = self.exactly(cwd, ["ls-tree", "-z", &tree]).await?;
        let entries: Vec<&str> = listed
            .split('\0')
            .filter(|entry| !entry.is_empty())
            .collect();
        let kept: Vec<&str> = entries
            .iter()
            .copied()
            // An entry with no tab before its name is all name, as the TypeScript cuts it.
            .filter(|entry| {
                entry.split_once('\t').map_or(*entry, |(_, name)| name) != ALTHAR_FOLDER
            })
            .collect();
        if kept.len() == entries.len() {
            return self.git(cwd, ["rev-parse", &tree]).await;
        }
        let input: String = kept.iter().flat_map(|entry| [*entry, "\0"]).collect();
        let made = self.with_input(cwd, input, ["mktree", "-z"]).await?;
        Ok(crate::js::trim(&made).to_owned())
    }

    /// Whether two trees, or commits, hold the same work: the same tree, Althar's own folder aside (`work_tree_of`).
    /// False where git can't tell.
    pub async fn same_work(&self, cwd: &Path, one: &str, other: &str) -> bool {
        let Ok(one) = self.work_of(cwd, one).await else {
            return false;
        };
        self.work_of(cwd, other)
            .await
            .is_ok_and(|other| one == other)
    }
}
