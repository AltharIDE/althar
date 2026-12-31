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

    /// Why a lead can't resolve a conflict on a change's branch in its folder as it is, in words; none where it can: a folder on
    /// another branch, or in the middle of something, would have it merged into that. A merge under way on the branch itself is
    /// one its lead left, and goes on with.
    pub(super) async fn cant_resolve_in(
        &self,
        path: &Path,
        branch: &str,
    ) -> Result<Option<String>, Failed> {
        let step = match self.midway_of(path).await? {
            Some(Midway::Am) => Some("applying patches"),
            Some(Midway::CherryPick) => Some("a cherry-pick"),
            Some(Midway::Rebase) => Some("a rebase"),
            Some(Midway::Revert) => Some("a revert"),
            Some(Midway::Merge) | None => None,
        };
        if let Some(step) = step {
            return Ok(Some(format!("Its folder is in the middle of {step}.")));
        }
        Ok(match self.branch_in(path).await? {
            Some(on) if on == branch => None,
            Some(on) => Some(format!("Its folder is on {on} now, not {branch}.")),
            None => Some(format!("Its folder isn’t on {branch} now.")),
        })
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
