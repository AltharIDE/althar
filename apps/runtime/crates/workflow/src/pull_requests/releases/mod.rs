//! What the coordinator and a lead do in a release (ADR-081, "A release"; packages/runtime/src/workflow/pullRequests/
//! coordinatorReleases.ts): read a tag's release and its runs, run a run's failed jobs again, and read how another repository
//! is released, in any turn; tag a commit, approve what a run waits on, publish, and make a branch or a pull request between
//! two of the repository's, on the person's word alone. Each of those reads its host before it acts and skips what is done,
//! so a lost answer, or a stop in the middle of a release, is read back and never done twice.

mod approving;
mod asked;
mod branching;
mod opening;
mod publishing;
mod reading;
mod steps;
mod tagging;
pub(super) mod tools;

use althar_kit::js::{patterns, slice_to, trim};

use super::acting::refused;
use crate::failed::Failed;

pub(crate) use self::asked::Wanted;
pub(crate) use self::tagging::TagAsked;

patterns! {
    TAG = new(r"^[A-Za-z0-9][A-Za-z0-9._/+-]*$");
}

/// A name git takes for a tag, and never one read as an option or a path out.
fn tag_name(asked: &str) -> Result<String, Failed> {
    let name = trim(asked);
    let name = name.strip_prefix("refs/tags/").unwrap_or(name);
    let is_out = name.contains("..") || name.contains("//");
    let is_cut = ["/", ".", ".lock"].iter().any(|end| name.ends_with(end));
    if TAG.test(name) && !is_out && !is_cut {
        return Ok(name.to_owned());
    }
    refused(format!("`{asked}` isn't a name git takes for a tag."))
}

/// A commit, as the tools say it.
fn sha(commit: &str) -> String {
    slice_to(commit, 8)
}
