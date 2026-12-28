//! Which git commands a role that only reads may run.

use super::Trust;
use crate::git::git_call;
use crate::js::{self, pattern::patterns};
use crate::paths::Paths;

patterns! {
    /// Git's options before the subcommand a reader may use: none that set config or run a program. Nor `--git-dir` or
    /// `--work-tree`: a repository a pull request carries, named so, would have its config read, which can name a program
    /// for git to run (a review's lead's git takes no bare repository it isn't told to, so `-C` into one finds none).
    GLOBAL_LOOKS = new(r"^(-C|--no-pager|-P|--no-optional-locks|--literal-pathspecs|--glob-pathspecs|--noglob-pathspecs|--icase-pathspecs)$");
    /// Git's flags that write a file or run a program, in any subcommand.
    FLAG_WRITES = new(r"^(--output(=.*)?|--output-directory(=.*)?|-o|--ext-diff|--textconv|-O.*|--open-files-in-pager(=.*)?|--exec(=.*)?|--upload-pack(=.*)?)$");
    /// `git fetch`'s flags a contained reader may use: none that names a program, a file to write or a remote of its own.
    FETCH_FLAGS = new(r"^(-q|--quiet|-v|--verbose|--all|-p|--prune|-P|--prune-tags|-t|--tags|-n|--no-tags|--dry-run|--progress|--no-progress)$");
    FETCH_REF = new(r"^[\w./-]+$");
    /// The flags of `git tag` that only list, or lay out the list.
    TAG_LISTS = new(r"^(-l|--list|-n\d*|--sort(=.*)?|--format(=.*)?|--points-at(=.*)?|--contains(=.*)?|--no-contains(=.*)?|--merged(=.*)?|--no-merged(=.*)?|--column(=.*)?|--no-column|-i|--ignore-case|--omit-empty|--color(=.*)?)$");
    /// Those with which its other words are patterns.
    TAG_IMPLIES = new(r"^(-l|--list|-n\d*|--points-at(=.*)?|--contains(=.*)?|--no-contains(=.*)?|--merged(=.*)?|--no-merged(=.*)?)$");
    BRANCH_LISTS = new(r"^(-a|--all|-r|--remotes|-v|-vv|--verbose|-l|--list|--show-current|--contains(=.*)?|--no-contains(=.*)?|--merged(=.*)?|--no-merged(=.*)?|--points-at(=.*)?|--sort(=.*)?|--format(=.*)?|--column(=.*)?|--no-column|-i|--ignore-case|--omit-empty|--color(=.*)?|--no-color|--abbrev(=.*)?|--no-abbrev)$");
    BRANCH_IMPLIES = new(r"^(-l|--list|--points-at(=.*)?|--contains(=.*)?|--no-contains(=.*)?|--merged(=.*)?|--no-merged(=.*)?)$");
}

/// Git's subcommands that only look.
const LOOKS: [&str; 27] = [
    "log",
    "diff",
    "show",
    "status",
    "blame",
    "grep",
    "ls-files",
    "ls-tree",
    "rev-parse",
    "rev-list",
    "shortlog",
    "describe",
    "cat-file",
    "show-ref",
    "merge-base",
    "whatchanged",
    "name-rev",
    "for-each-ref",
    "count-objects",
    "diff-tree",
    "diff-index",
    "diff-files",
    "range-diff",
    "cherry",
    "show-branch",
    "check-ignore",
    "check-attr",
];

/// How `git tag` and `git branch` list, and what is said where one doesn't. Not `git tag -v`, which runs gpg, nor any that
/// makes, moves or removes one.
struct Listing {
    lists: &'static js::Pattern,
    implies: &'static js::Pattern,
    /// What a flag that doesn't list does.
    changes: &'static str,
    named: &'static str,
}

/// Why a `git tag` or `git branch` would make, move or remove one, or verify a tag, or nothing when it only lists: read as
/// git reads it, so a flag's value or a word after `--` is never taken for a flag that lists.
fn listing_reason(listing: &Listing, subcommand: &str, args: &[String]) -> Option<String> {
    let mut operands = 0;
    let mut lists = false;
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        index += 1;
        if arg == "--" {
            operands += args.len().saturating_sub(index);
            break;
        }
        if !arg.starts_with('-') {
            operands += 1;
            continue;
        }
        if !listing.lists.test(arg) {
            // The TypeScript puts the flag in the sentence with `replace`, to which a `$` in it says something.
            let start = format!("`git {subcommand} ");
            let said = js::replace_between(&start, "{flag}", listing.changes, &[], arg);
            return Some(format!("{said}, and this role only reads."));
        }
        lists |= listing.implies.test(arg);
        let valued = match arg.as_str() {
            // The flags whose value is the next word, where it isn't joined with `=`.
            "--sort" | "--format" | "--points-at" => true,
            // Those that take the next word as their commit where one follows, as git reads them (HEAD where none does).
            "--contains" | "--no-contains" | "--merged" | "--no-merged" => index < args.len(),
            _ => false,
        };
        index += usize::from(valued);
    }
    (operands > 0 && !lists).then(|| format!("{}, as this role only reads.", listing.named))
}

/// Why a `git merge-tree` would write, or nothing in its trivial mode, which only prints: given `--write-tree`, or two
/// commits rather than three, it writes the merge's objects into the repository.
fn merge_tree_reason(args: &[String]) -> Option<String> {
    let commits = args.iter().filter(|arg| !arg.starts_with('-')).count();
    let trivial = commits == args.len() || args.iter().any(|arg| arg == "--trivial-merge");
    (commits != 3 || !trivial).then(|| {
        "`git merge-tree` writes the merge it makes into the repository, and this role only reads; `git merge-tree --trivial-merge BASE A B` only prints it.".to_owned()
    })
}

/// Why a contained reader's `git fetch` would do more than bring its copy's only remote, the mirror Althar fetched before
/// the turn (ADR-058): a flag beyond those, a remote or URL but `origin`, or a refspec that names where it writes.
fn fetch_reason(args: &[String]) -> Option<String> {
    let flag = args
        .iter()
        .find(|arg| arg.starts_with('-') && !FETCH_FLAGS.test(arg));
    if let Some(flag) = flag {
        return Some(format!(
            "`git fetch {flag}` goes beyond bringing a copy's remote, and this role only reads."
        ));
    }
    let mut names = args.iter().filter(|arg| !arg.starts_with('-'));
    if names.next().is_some_and(|remote| remote != "origin") {
        return Some("`git fetch` here brings only a copy's own remote, `origin`; name no other, as this role only reads.".to_owned());
    }
    names.find(|each| !FETCH_REF.test(each)).map(|each| {
        format!("`git fetch` with `{each}` names where it writes; fetch the branch by its name alone, as this role only reads.")
    })
}

/// Why a git command a reader wants to run would change something or run a program, or nothing when it only looks.
pub(super) fn git_reason(words: &[String], trust: Trust) -> Option<String> {
    let call = git_call(words, ".", &Paths::posix("/"))?;
    let subcommand = call.subcommand.as_str();
    let args = call.args.as_slice();
    let mut before = words.iter().skip(1).take_while(|word| *word != subcommand);
    while let Some(word) = before.next() {
        if !GLOBAL_LOOKS.test(word) {
            return Some(format!(
                "`git {word}` can set git's config or run a program, and this role only reads."
            ));
        }
        if word == "-C" {
            before.next();
        }
    }
    if let Some(flag) = args.iter().find(|arg| FLAG_WRITES.test(arg)) {
        return Some(format!(
            "`git {subcommand} {flag}` writes a file or runs a program, and this role only reads."
        ));
    }
    if LOOKS.contains(&subcommand) {
        return None;
    }
    let first = js::word(args, 0);
    match subcommand {
        "tag" => {
            let listing = Listing {
                lists: &TAG_LISTS,
                implies: &TAG_IMPLIES,
                changes: "` makes, removes or verifies a tag",
                named: "`git tag` with a name makes a tag; list them with `git tag -l` and a pattern",
            };
            return listing_reason(&listing, subcommand, args);
        }
        "branch" => {
            let listing = Listing {
                lists: &BRANCH_LISTS,
                implies: &BRANCH_IMPLIES,
                changes: "` makes, moves or removes a branch",
                named: "`git branch` with a name makes a branch; list them with `git branch --list` and a pattern",
            };
            return listing_reason(&listing, subcommand, args);
        }
        "merge-tree" => return merge_tree_reason(args),
        // It only lists its remotes: `git remote -v`, `git remote show`, not `git remote add`.
        "remote"
            if args
                .iter()
                .all(|arg| arg == "-v" || arg == "--verbose" || arg == "show") =>
        {
            return None;
        }
        // Its list of worktrees, and of submodules, only looks.
        "worktree" if first == "list" => return None,
        "submodule" if first == "status" => return None,
        // Its sandbox keeps a fetch in its copy, from the mirror, whatever runs it: so it may fetch in a loop, as it may on a line of its own.
        "fetch" if trust == Trust::Contained => return fetch_reason(args),
        // A stash or the reflog only looks when listed or shown: `git stash` alone stashes the lead's work.
        "stash" | "reflog" if ["list", "show"].contains(&first) => return None,
        _ => {}
    }
    Some(format!(
        "`git {subcommand}` can change the repository, and this role only reads."
    ))
}
