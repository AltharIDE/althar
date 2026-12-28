//! What a git command that isn't a push does: whether it could lose work, throws away what isn't committed, or only looks.

use super::stashes::own_stash;
use super::{GitCall, flag_value, has_flag};
use crate::context::{Kept, RuleContext, RuleId};
use crate::js::{self, pattern::patterns};
use crate::system::Asked;

patterns! {
    PRUNES_NOW = new(r"^--prune=(now|all)$");
    /// What `git checkout` may take that changes no file, beside the branch it switches to and the name `-b`, `-B` or `--orphan` makes.
    CHECKOUT_SWITCHES = new(r"^(-q|--quiet|--progress|--no-progress|--detach|-t|--track(=.*)?|--no-track|--guess|--no-guess|--recurse-submodules|--no-recurse-submodules)$");
    BRANCH_NAME = new(r"^\w[\w/-]*$");
    READS_CONFIG = new(r"^(--get(?:-all|-regexp|-urlmatch)?|--list|-l|--show-(origin|scope|name-only))$");
    CHANGES_BRANCH = new(r"^-(d|D|m|M|c|C|f)$");
    EDITS_BRANCH = new(r"^--(delete|move|copy|set-upstream-to|unset-upstream|edit-description)$");
    CHANGES_TAG = new(r"^-[adfsm]$");
    EDITS_TAG = new(r"^--(delete|force)$");
}

/// What a git command that isn't a push does that could lose work, here or in every checkout of the repository: deleting
/// a branch that isn't the task's, or moving, renaming or resetting one by force (a worktree shares its repository's
/// branches, so they are the person's too, and their commits may be nowhere else); clearing the stash, which every
/// checkout shares; and throwing away what git keeps to recover lost work (`reflog expire`, `gc --prune=now`, `prune`).
pub(crate) fn git_kinds(git: &GitCall, context: &RuleContext, asked: &Asked<'_>) -> Vec<Kept> {
    let args = git.args.as_slice();
    let has = |flags: &[&str]| has_flag(args, flags);
    let branch_kept = |how: &str, branches: &[Option<&str>]| -> Vec<Kept> {
        branches
            .iter()
            .flatten()
            .find(|branch| !branch.is_empty() && context.task_branch.as_deref() != Some(**branch))
            .map(|branch| {
                Kept::new(
                    format!(
                        "{how} {branch}, which isn't this task's branch, always asks: its commits may be nowhere else."
                    ),
                    RuleId::DeleteBranch,
                )
                .lasting()
            })
            .into_iter()
            .collect()
    };
    let named: Vec<Option<&str>> = args
        .iter()
        .filter(|arg| !arg.starts_with('-'))
        .map(|arg| Some(arg.as_str()))
        .collect();
    let named_at = |at: usize| named.get(at).copied().flatten();
    match git.subcommand.as_str() {
        "branch" => {
            // Git refuses `-d` for a branch whose work isn't merged: only a forced deletion can lose commits.
            if has(&["-D"]) || (has(&["-d", "--delete"]) && has(&["-f", "--force"])) {
                return branch_kept("Deleting the branch", &named);
            }
            // So it doesn't ask, but a project that never allows deleting branches still refuses it.
            if has(&["-d", "--delete"]) {
                let never = context
                    .project
                    .as_ref()
                    .is_some_and(|project| project.never.contains(&RuleId::DeleteBranch));
                if !never {
                    return Vec::new();
                }
                return branch_kept("Deleting the branch", &named)
                    .into_iter()
                    .map(|kept| kept.lasting_if(false))
                    .collect();
            }
            let renames = has(&["-m", "-M", "--move"]);
            let copies = has(&["-c", "-C", "--copy"]);
            let forced = has(&["-f", "--force", "-M", "-C"]);
            if renames || copies {
                let (from, to) = if named.len() >= 2 {
                    (named_at(0), named_at(1))
                } else {
                    (context.current_branch.as_deref(), named_at(0))
                };
                let mut kept = Vec::new();
                if renames {
                    kept.extend(branch_kept("Renaming the branch", &[from]));
                }
                if forced {
                    kept.extend(branch_kept("Replacing the branch", &[to]));
                }
                return kept;
            }
            if forced {
                branch_kept("Moving the branch", &[named_at(0)])
            } else {
                Vec::new()
            }
        }
        "checkout" => branch_kept("Resetting the branch", &[flag_value(args, &["-B"])]),
        "switch" => branch_kept(
            "Resetting the branch",
            &[flag_value(args, &["-C", "--force-create"])],
        ),
        "update-ref" => {
            // What it changes comes in on its input, which isn't read here: deleting or moving any branch, say.
            if args.iter().any(|arg| arg == "--stdin") {
                return vec![
                    Kept::unclear(
                        "Althar can't tell which branches `git update-ref --stdin` changes, so it asks.",
                    )
                    .lasting(),
                ];
            }
            let changed = args
                .iter()
                .enumerate()
                .find(|(at, arg)| {
                    !arg.starts_with('-') && (*at == 0 || js::word(args, at - 1) != "-m")
                })
                .and_then(|(_, arg)| arg.strip_prefix("refs/heads/"));
            let Some(branch) = changed else {
                return Vec::new();
            };
            let how = if args.iter().any(|arg| arg == "-d") {
                "Deleting the branch"
            } else {
                "Moving the branch"
            };
            branch_kept(how, &[Some(branch)])
        }
        "stash" => {
            // Every checkout shares the stash, and an entry may be the person's or another task's: `stash@{0}` is whoever stashed last.
            let how = match js::word(args, 0) {
                "clear" => "Clearing git's stash",
                "drop" => "Dropping a stash entry",
                "pop" => "Popping a stash entry",
                // The TypeScript finds these in the object it looks the others up in.
                other => match js::inherited(other) {
                    Some(found) => found,
                    None => return Vec::new(),
                },
            };
            if own_stash(git, context, asked) {
                return Vec::new();
            }
            vec![Kept::new(
                format!(
                    "{how} always asks: every checkout of the repository shares the stash, the person's too."
                ),
                RuleId::Outside,
            )]
        }
        subcommand @ ("reflog" | "gc" | "prune") => {
            let forgets = match subcommand {
                "reflog" => ["expire", "delete"].contains(&js::word(args, 0)),
                "gc" => args.iter().any(|arg| PRUNES_NOW.test(arg)),
                _ => true,
            };
            if !forgets {
                return Vec::new();
            }
            vec![Kept::new(
                format!(
                    "`git {subcommand}` throws away what git keeps to recover lost work, in every checkout of the repository, so it always asks."
                ),
                RuleId::Outside,
            )]
        }
        _ => Vec::new(),
    }
}

/// Whether `git checkout` only switches branch, which never overwrites a change: to one branch at most, by a name that
/// can't be a file there. A name git could read as a file (`README.md`, `src`, `../../*.ts`), or anything else it takes,
/// could put back files over what the checkout's owner changed.
fn only_switches(args: &[String], is_path: &dyn Fn(&str) -> bool) -> bool {
    let mut names: Vec<&str> = Vec::new();
    let mut words = args.iter().map(String::as_str);
    while let Some(arg) = words.next() {
        if ["-b", "-B", "--orphan"].contains(&arg) {
            words.next();
        } else if arg != "-" && arg.starts_with('-') {
            if !CHECKOUT_SWITCHES.test(arg) {
                return false;
            }
        } else {
            names.push(arg);
        }
    }
    match names.as_slice() {
        [] | ["-"] => true,
        [name] => BRANCH_NAME.test(name) && !is_path(name),
        _ => false,
    }
}

/// Whether a git command throws away work in the checkout it runs in: changes not committed, files it doesn't track, a
/// stash. `is_path` says whether a name is a file or folder there.
pub(crate) fn discards(git: &GitCall, is_path: &dyn Fn(&str) -> bool) -> bool {
    let args = git.args.as_slice();
    match git.subcommand.as_str() {
        "reset" => args.iter().any(|arg| arg == "--hard"),
        "clean" => has_flag(args, &["-f", "--force"]),
        "checkout" => !only_switches(args, is_path),
        "switch" => has_flag(args, &["-f", "--force", "--discard-changes"]),
        "restore" => !has_flag(args, &["-S", "--staged"]) || has_flag(args, &["-W", "--worktree"]),
        "stash" => !["list", "show"].contains(&js::word(args, 0)),
        "rm" => true,
        _ => false,
    }
}

/// Git's subcommands that only look, wherever they run; `branch`, `tag`, `remote`, `worktree` and `stash` also have writing forms.
const READS: [&str; 32] = [
    "status",
    "log",
    "show",
    "diff",
    "grep",
    "ls-files",
    "rev-parse",
    "blame",
    "cat-file",
    "for-each-ref",
    "describe",
    "shortlog",
    "show-ref",
    "ls-tree",
    "ls-remote",
    "name-rev",
    "merge-base",
    "help",
    "version",
    "whatchanged",
    "count-objects",
    "verify-commit",
    "verify-tag",
    "fsck",
    "check-ignore",
    "check-attr",
    "check-ref-format",
    "diff-tree",
    "diff-files",
    "diff-index",
    "rev-list",
    "symbolic-ref",
];

/// Whether a git call in another folder only reads it: the coordinator may do that without asking, and nothing else.
pub(crate) fn reads_elsewhere(git: &GitCall) -> bool {
    let subcommand = git.subcommand.as_str();
    if READS.contains(&subcommand) {
        return true;
    }
    let (flags, words): (Vec<&str>, Vec<&str>) = git
        .args
        .iter()
        .map(String::as_str)
        .partition(|arg| arg.starts_with('-'));
    let first = words.first().copied();
    let first_in = |looks: &[&str]| first.is_some_and(|first| looks.contains(&first));
    let any = |looks: &[&str]| flags.iter().any(|flag| looks.contains(flag));
    match subcommand {
        "config" => first.is_none() || flags.iter().any(|flag| READS_CONFIG.test(flag)),
        "reflog" => first.is_none() || first == Some("show"),
        "worktree" => first == Some("list"),
        // `git stash` with no arguments saves the working tree; only its listing forms read.
        "stash" => first_in(&["list", "show"]),
        "notes" => first.is_none() || first_in(&["list", "show"]),
        "submodule" => first.is_none() || first_in(&["status", "summary"]),
        "bisect" => first.is_none() || first_in(&["log", "view"]),
        "replace" => any(&["-l", "--list"]),
        "remote" => first.is_none() || first_in(&["show", "get-url"]),
        "branch" => {
            let changes = flags.iter().any(|flag| CHANGES_BRANCH.test(flag));
            (first.is_none() && !changes)
                || (any(&[
                    "--list",
                    "-l",
                    "-a",
                    "-r",
                    "-v",
                    "--verbose",
                    "--show-current",
                    "--contains",
                    "--merged",
                    "--no-merged",
                    "--points-at",
                    "--format",
                ]) && !changes
                    && !flags.iter().any(|flag| EDITS_BRANCH.test(flag)))
        }
        "tag" => {
            let changes = flags.iter().any(|flag| CHANGES_TAG.test(flag));
            (first.is_none() && !changes)
                || (any(&[
                    "--list",
                    "-l",
                    "-n",
                    "--contains",
                    "--points-at",
                    "--merged",
                    "--no-merged",
                    "--sort",
                    "--format",
                ]) && !changes
                    && !flags.iter().any(|flag| EDITS_TAG.test(flag)))
        }
        _ => false,
    }
}
