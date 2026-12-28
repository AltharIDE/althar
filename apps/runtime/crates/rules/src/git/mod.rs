//! What a git command does that the rules keep for the person.

mod calls;
mod kinds;
mod pushes;
mod stashes;

pub(crate) use calls::{GitCall, git_call};
pub(crate) use kinds::{discards, git_kinds, reads_elsewhere};
pub(crate) use pushes::{OPTIONS_WITH_VALUE as PUSH_OPTIONS_WITH_VALUE, push_kinds};
pub(crate) use stashes::stashes_in;

use crate::js::{self, pattern::patterns};

patterns! {
    /// Short flags written together: `-Df`.
    CLUSTER = new(r"^-[a-zA-Z]{2,}$");
    SHORT_FLAG = new(r"^-[a-zA-Z]$");
}

/// Whether a short or long flag is among a command's words: `-D` in `-D` or `-Df`, `--delete` as itself.
pub(crate) fn has_flag(args: &[String], flags: &[&str]) -> bool {
    args.iter().any(|arg| {
        flags.contains(&arg.as_str())
            || (CLUSTER.test(arg)
                && flags
                    .iter()
                    .any(|flag| SHORT_FLAG.test(flag) && arg.contains(js::from(flag, 1))))
    })
}

/// The value a flag takes, as the next word or joined with `=`: `-B name`, `--force-create=name`.
fn flag_value<'a>(args: &'a [String], flags: &[&str]) -> Option<&'a str> {
    for (index, arg) in args.iter().enumerate() {
        if flags.contains(&arg.as_str()) {
            return args.get(index + 1).map(String::as_str);
        }
        let joined = flags
            .iter()
            .filter(|flag| flag.starts_with("--"))
            .find_map(|flag| arg.strip_prefix(flag)?.strip_prefix('='));
        if joined.is_some() {
            return joined;
        }
    }
    None
}
