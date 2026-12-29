//! Whether a change's folder is on the change's own branch (packages/runtime/src/workflow/changes/itsBranch.ts). What its lead
//! or the person switched it to is another change's, or no one's to send: a colleague's branch checked out to look at it
//! never goes up as the task's.

use std::path::Path;

use althar_kit::errors::{ErrorCode, OpenRefusal};
use althar_rt_place::worktrees::checkouts::{Midway, midway_in};

use super::next_branch::no_change;
use super::turns::Listening;
use crate::failed::Failed;

const HEADS: &str = "refs/heads/";

impl Listening {
    /// The step of git's a folder is in the middle of.
    pub(super) async fn midway_of(&self, path: &Path) -> Result<Option<Midway>, Failed> {
        let folder = ["rev-parse", "--absolute-git-dir"];
        let folder = self.git.git(path, folder).await?;
        Ok(midway_in(Path::new(&folder)))
    }

    /// The branch a folder is on; none on none, as in the middle of a rebase.
    pub(super) async fn branch_in(&self, path: &Path) -> Result<Option<String>, Failed> {
        let args = ["symbolic-ref", "--quiet", "HEAD"];
        let head = self.git.outcome(path, args).await;
        // On none git says nothing and ends with 1; anything else is git failing, which its own words say.
        let on = match head.code {
            0 | 1 => head.stdout,
            _ => self.git.git(path, args).await?,
        };
        let on = on.trim();
        let on = on.strip_prefix(HEADS).unwrap_or(on);
        Ok((!on.is_empty()).then(|| on.to_owned()))
    }

    /// Refuses a change whose folder is on another branch than its own, naming both; one that isn't there is left to what reads
    /// it next.
    pub(super) async fn on_its_branch(&self, path: &Path, branch: &str) -> Result<(), Failed> {
        if !path.exists() {
            return Ok(());
        }
        let on = self.branch_in(path).await?;
        if on.as_deref() == Some(branch) {
            return Ok(());
        }
        if on.is_none() && self.midway_of(path).await?.is_some() {
            return Err(no_change(OpenRefusal::Working, Vec::new()));
        }
        Err(ErrorCode::NoChangeToOpen {
            why: OpenRefusal::Elsewhere,
            files: None,
            paths: None,
            branch: Some(branch.to_owned()),
            on,
        }
        .into())
    }
}
