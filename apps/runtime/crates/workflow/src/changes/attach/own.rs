//! What of a task's branch goes on top of a pull request's head as it starts from there (`ownBeside`, packages/runtime/src/
//! workflow/changes/changePublishing.ts).

use std::path::Path;

use althar_git::Git;
use althar_git::Target;
use althar_rt_read::standing::LEFT_OUT;
use althar_rt_store::reads::rows;

use super::super::aside::{lines, settled_by_hand};
use super::super::turns::Listening;
use super::Row;
use crate::failed::Failed;

/// Where the branch a pull request goes into is fetched, as one is attached.
const BESIDE: &str = "refs/althar/beside";

/// The task's own commits beside a head, and where they are read from.
pub(super) struct Own {
    /// Oldest first, merges left out.
    pub commits: Vec<String>,
    ranges: Vec<Vec<String>>,
    but: Vec<String>,
}

impl Own {
    /// The files its merges settled by hand, which picking the commits would leave behind.
    pub async fn settled(&self, git: &Git, path: &Path) -> Result<Option<Vec<String>>, Failed> {
        let mut settled: Option<Vec<String>> = None;
        for range in &self.ranges {
            let range: Vec<&str> = range.iter().chain(&self.but).map(String::as_str).collect();
            if let Some(files) = settled_by_hand(git, path, &range).await? {
                let all = settled.get_or_insert_default();
                all.extend(files);
                all.sort();
                all.dedup();
            }
        }
        Ok(settled)
    }
}

impl Listening {
    /// The task's own commits, oldest first, that aren't in the head nor from before its branch started. Not what the person
    /// left out; nor what any other branch of its remotes has, as what its lead merged in from the one the pull request goes
    /// into, which is fetched as it is now from `into`. None where that branch can't be fetched, as whose the commits are can't
    /// be told then.
    pub(super) async fn own_beside(
        &self,
        row: &Row,
        tip: &str,
        (into, target): (&Target, &str),
    ) -> Result<Option<Own>, Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        let folder = row.folder_id.clone();
        let sent = self.read(move |connection| {
            rows(
                connection,
                "SELECT branch, head_commit AS head FROM repository_changes WHERE folder_id = ?1 AND pull_request_url IS NOT NULL
            ORDER BY created_at DESC, rowid DESC",
                [folder],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
            )
        });
        let sent = sent.await?;
        // What was left out is what came after the last that was sent, up to there, while the branch still has it.
        let mut ranges = vec![vec!["HEAD".to_owned()]];
        let left = format!("{LEFT_OUT}{}", row.folder_id);
        if let Some(left) = self.commit_here(path, &left).await
            && git.on_head(path, &left).await
        {
            ranges.clear();
            let last = sent.first().and_then(|(_, head)| head.as_deref());
            if let Some(last) = last
                && let Some(last) = self.commit_here(path, last).await
                && git.is_under(path, &last, &left).await
            {
                ranges.push(vec![last]);
            }
            ranges.push(vec!["HEAD".to_owned(), format!("^{left}")]);
        }
        let mut branches = vec![row.branch.as_str()];
        branches.extend(sent.iter().map(|(branch, _)| branch.as_str()));
        branches.sort_unstable();
        branches.dedup();
        let without = |also: Option<&str>| -> Vec<String> {
            let base = row.base_commit.as_deref();
            let not = [Some(tip), base, also].into_iter().flatten();
            let not = not.map(|one| format!("^{one}"));
            let its = branches
                .iter()
                .map(|branch| format!("--exclude=*/{branch}"));
            let not = not.chain(["--not".to_owned()]).chain(its);
            not.chain(["--remotes".to_owned()]).collect()
        };
        let mut but = without(None);
        if !self.listed(path, &[], (&ranges, &but)).await?.is_empty() {
            let Some(into) = git.fetch_into(path, into, target, BESIDE).await else {
                return Ok(None);
            };
            but = without(Some(&into));
        }
        let commits = self.listed(path, &["--no-merges"], (&ranges, &but)).await?;
        Ok(Some(Own {
            commits,
            ranges,
            but,
        }))
    }

    async fn listed(
        &self,
        path: &Path,
        flags: &[&str],
        (ranges, but): (&[Vec<String>], &[String]),
    ) -> Result<Vec<String>, Failed> {
        let mut all = Vec::new();
        for range in ranges {
            let listing = ["rev-list", "--reverse"].iter().chain(flags).copied();
            let listing = listing.chain(range.iter().chain(but).map(String::as_str));
            all.extend(lines(&self.git.git(path, listing).await?));
        }
        Ok(all)
    }

    /// A commit as the clone has it, by its id or a ref; none where it hasn't.
    async fn commit_here(&self, path: &Path, of: &str) -> Option<String> {
        let of = format!("{of}^{{commit}}");
        let kept = ["rev-parse", "--verify", "-q", &of];
        let kept = self.git.outcome(path, kept).await;
        kept.is_ok().then(|| kept.stdout.trim().to_owned())
    }
}
