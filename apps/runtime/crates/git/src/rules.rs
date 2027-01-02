//! What a repository's ignore rules said at a commit (packages/runtime/src/sessions/turns/snapshots.ts, `leftOut`), whatever
//! the folder's say now.

use std::collections::BTreeSet;
use std::path::Path;

use crate::environment::Variables;
use crate::failure::GitFailed;
use crate::files::Aside;
use crate::runner::Git;

/// How many paths go to one git command.
const BATCH: usize = 100;

/// Each `.gitignore` that may say something of `paths`: in their folders, and those above.
fn rules_over(paths: &[String]) -> BTreeSet<String> {
    let mut rules = BTreeSet::new();
    for path in paths {
        let mut folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        loop {
            let rule = match folder {
                "" => ".gitignore".to_owned(),
                folder => format!("{folder}/.gitignore"),
            };
            if !rules.insert(rule) || folder.is_empty() {
                break;
            }
            folder = folder.rsplit_once('/').map_or("", |(above, _)| above);
        }
    }
    rules
}

impl Git {
    /// Of `paths`, those that `tree`'s own ignore rules leave out of it, with the repository's info/exclude and the
    /// person's global ignores.
    pub async fn ignored_at(
        &self,
        cwd: &Path,
        tree: &str,
        paths: &[String],
    ) -> Result<Vec<String>, GitFailed> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut held = Vec::new();
        let rules: Vec<String> = rules_over(paths).into_iter().collect();
        for batch in rules.chunks(BATCH) {
            let args = ["--literal-pathspecs", "ls-tree", "-r", "-z", tree, "--"].into_iter();
            let listed = self.exactly(cwd, args.chain(batch.iter().map(String::as_str)));
            let listed = listed.await?;
            // A rule kept as a link is none: git reads no link as one.
            let plain = listed
                .split('\0')
                .filter(|entry| entry.starts_with("100"))
                .filter_map(|entry| entry.split_once('\t'));
            held.extend(plain.map(|(_, path)| path.to_owned()));
        }
        let git_dir = self.git(cwd, ["rev-parse", "--absolute-git-dir"]).await?;
        let failed =
            |said: String| GitFailed::telling(&["check-ignore", "-z", "--stdin"], cwd, said);
        let temporary = self.environment().temporary();
        let aside = Aside::new(&temporary, "althar-rules-").map_err(failed)?;
        let folder = aside.path().join("tree");
        std::fs::create_dir(&folder).map_err(|error| failed(error.to_string()))?;
        // The rules alone, in a worktree and an index of their own: the folder's have changed since.
        let own = self.beside(Variables::from([
            ("GIT_DIR".to_owned(), git_dir),
            (
                "GIT_WORK_TREE".to_owned(),
                folder.to_string_lossy().into_owned(),
            ),
            (
                "GIT_INDEX_FILE".to_owned(),
                aside.path().join("index").to_string_lossy().into_owned(),
            ),
        ]));
        let ignored = async {
            own.git(&folder, ["read-tree", tree]).await?;
            for batch in held.chunks(BATCH) {
                let args = ["checkout-index", "--"].into_iter();
                own.git(&folder, args.chain(batch.iter().map(String::as_str)))
                    .await?;
            }
            own.ignored_among(&folder, paths).await
        };
        let ignored = ignored.await;
        aside.clean("where a turn's ignore rules were read").await;
        ignored
    }
}
