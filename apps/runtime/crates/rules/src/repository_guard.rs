//! The paths a push would send that the task's own commits changed: what to ask git, and how to read what it says.
//! Skill and OpenSpec paths have no permission of their own any more (ADR-097), so nothing here holds a push; git's own
//! guard ([`crate::push_guard`]) still holds force pushes and protected branches.

use crate::js;

/// Where commits come from that are already off the machine, or came onto it from elsewhere: not the task's to answer for.
const ELSEWHERE: [&str; 4] = [
    "--remotes",
    "--glob=refs/althar/base/*",
    "--glob=refs/althar/pushed/*",
    "--glob=refs/althar/pull-request/*",
];

/// What asks git for the commit a base or a branch names: it is a place to stop at where git finds it, exiting with 0 and
/// printing its commit.
pub fn stop_args(candidate: &str) -> Vec<String> {
    let named = format!("{candidate}^{{commit}}");
    ["rev-parse", "--verify", "--quiet", &named]
        .map(str::to_owned)
        .to_vec()
}

/// What asks git for the paths: those in `head` that no remote, nor the default branch Althar merged in, nor what it
/// pushed before, already has, past the commits of `stops`. A merge counts only for what its resolution changed against
/// every parent, so files that came in with the default branch are not the task's, while a file slipped into a resolution
/// is. With NUL separators and no quoting, a rename as its old and new paths, so a special character or a rename can't
/// hide a path. With nothing found to stop at, every commit in the head counts.
pub fn paths_args(head: &str, stops: &[String]) -> Vec<String> {
    let mut args = [
        "log",
        "-z",
        "--format=",
        "--name-only",
        "--no-renames",
        "--diff-merges=dense-combined",
        head,
        "--not",
    ]
    .map(str::to_owned)
    .to_vec();
    args.extend(ELSEWHERE.map(str::to_owned));
    args.extend_from_slice(stops);
    args
}

/// The paths in what git printed, each once, in the order first met.
pub fn paths_in(printed: &str) -> Vec<String> {
    js::once(
        printed
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(str::to_owned),
    )
}
