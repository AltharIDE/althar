//! The folders each command of a line could run in, after the line's `cd`s.

use super::spend_folders;
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};
use crate::paths::Paths;
use crate::shell::{Joined, Parsed, Words, is_redirect, readings};

patterns! {
    /// `cd`'s options.
    CD_OPTION = new(r"^-[PLe@]+$|^--$");
    /// cmd's `cd /d D:\x`.
    CMD_DRIVE = any_case(r"^\/d$");
    /// `cd -`, or a place on the stack of folders.
    BACK = new(r"^(-|[-+]\d+)$");
    /// An alias that changes folder.
    CHANGES_FOLDER = new(r"\b(cd|pushd|popd|chdir)\b");
}

/// A folder a command could run in, and whether it got there by a `cd` Althar can't read until it runs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Folder {
    /// None where the folder the line started in isn't known.
    pub at: Option<String>,
    pub blind: bool,
    /// Reached from where the line starts by relative `cd`s alone, or none: a folder the rules read from the worktree's
    /// top, where the shell may not be.
    pub guessed: bool,
}

/// How to follow a line's `cd`s.
pub(crate) trait Following {
    /// Where a `cd` to a path goes from a folder; none where that isn't known.
    fn resolve(&self, from: Option<&str>, path: &str) -> Option<String>;
    fn paths(&self) -> &Paths;
    /// Whether a folder is there, so a `cd` to it can't fail and leave the shell where it was.
    fn is_folder(&self, path: &str) -> bool;
    /// Where a `cd` that shows only when it runs is read as going: the root of the disk, the worst it could be.
    fn unknown(&self) -> String;
    /// Whether a word is worked out only when the command runs.
    fn unsettled(&self, word: &str) -> bool;
}

/// Where a `cd` goes, as its words say, past its options (`cd -P x`, cmd's `cd /d D:\\x`); none for home.
pub fn cd_target(words: &[String]) -> Option<String> {
    let mut rest: Words = words
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(at, word)| !is_redirect(word) && !is_redirect(js::word(words, at - 1)))
        .map(|(_, word)| word.clone())
        .collect();
    let options = rest
        .iter()
        .enumerate()
        .take_while(|(at, word)| {
            CD_OPTION.test(word) || (CMD_DRIVE.test(word) && at + 1 < rest.len())
        })
        .count();
    (options < rest.len()).then(|| rest.swap_remove(options))
}

/// Each folder once.
fn distinct<'a>(folders: impl IntoIterator<Item = &'a Folder>) -> Vec<Folder> {
    js::once(folders.into_iter().cloned())
}

/// Walks a line's commands with every folder each could run in, so a `cd` the shell may skip doesn't hide where what
/// follows runs: one after `&&` or `||`, in an `if`, a loop, a `case` or a function, to a folder that isn't there; one in
/// a subshell holds only there; `cd -` and `popd` go back to any folder it was in; a function's or an alias's may come
/// back whenever it's called. `known` says whether `start` is where the shell is, as its agent says, rather than a guess.
///
/// Two `cd`s to folders that aren't there leave four it could be in, three eight: a line of them runs out of `effort`.
pub(crate) fn walk_folders(
    line: &Parsed,
    start: Option<&str>,
    known: bool,
    following: &dyn Following,
    effort: &Effort,
    mut visit: impl FnMut(&[String], &[Folder]),
) -> Vec<Folder> {
    let unknown = Folder {
        at: Some(following.unknown()),
        blind: true,
        guessed: false,
    };
    // Where the command before succeeded and where it failed, which `&&` and `||` pick between.
    let mut ok = vec![Folder {
        at: start.map(str::to_owned),
        blind: false,
        guessed: !known,
    }];
    let mut failed: Vec<Folder> = Vec::new();
    // Every folder the line has been in, where `cd -` and `popd` go back to.
    let mut seen = ok.clone();
    // Where a function or an alias with a `cd` may go whenever it's called.
    let mut called: Vec<Folder> = Vec::new();
    let mut started: Vec<Vec<Folder>> = Vec::new();
    for (written, scope) in line.commands.iter().zip(&line.scopes) {
        let all = distinct(ok.iter().chain(&failed).chain(&called));
        if !spend_folders(effort, (all.len() + seen.len()) * (1 + scope.opens)) {
            break;
        }
        started.extend(std::iter::repeat_n(all.clone(), scope.opens));
        let picked = match scope.joined {
            Some(Joined::And) => distinct(ok.iter().chain(&called)),
            Some(Joined::Or) => distinct(failed.iter().chain(&called)),
            None => all.clone(),
        };
        let folders = if picked.is_empty() { all } else { picked };
        visit(written, &folders);
        let program = js::word(written, 0).to_lowercase();
        let back = program == "popd" || program == "pop-location";
        let aliased = program == "alias" && CHANGES_FOLDER.test(&written.join(" "));
        let cds: Vec<Words> = readings(written)
            .into_iter()
            .filter(|words| js::word(words, 0) == "cd")
            .collect();
        let mut certain = !back && !aliased;
        let moves = back || aliased || !cds.is_empty();
        let landed = if back {
            seen.clone()
        } else if aliased {
            vec![unknown.clone()]
        } else if cds.is_empty() {
            folders.clone()
        } else {
            let mut landed = Vec::new();
            for words in &cds {
                let target = cd_target(words);
                if target.as_deref().is_some_and(|target| BACK.test(target)) {
                    certain = false;
                    landed.extend(seen.iter().cloned());
                    continue;
                }
                if target
                    .as_deref()
                    .is_some_and(|target| following.unsettled(target))
                {
                    certain = false;
                    landed.push(unknown.clone());
                    continue;
                }
                let path = target.as_deref().unwrap_or("~");
                let relative = super::is_relative(following.paths(), path);
                for folder in &folders {
                    let at = following.resolve(folder.at.as_deref(), path);
                    // Asked only while every one before was there, as the disk need answer no more.
                    if certain && !at.as_deref().is_some_and(|at| following.is_folder(at)) {
                        certain = false;
                    }
                    landed.push(Folder {
                        at,
                        blind: folder.blind && relative,
                        guessed: folder.guessed && relative,
                    });
                }
                // A loop or a function may take a relative `cd` many times: `cd ..` again and again.
                if scope.repeats && relative {
                    landed.push(unknown.clone());
                }
            }
            distinct(&landed)
        };
        let may = scope.maybe || aliased;
        if moves && (scope.called || aliased) {
            called = distinct(called.iter().chain(&landed));
        }
        let failing = if moves && certain && !may {
            Vec::new()
        } else {
            folders.clone()
        };
        let succeeded = if moves {
            let stayed: &[Folder] = if may { &folders } else { &[] };
            distinct(landed.iter().chain(stayed))
        } else {
            folders
        };
        (ok, failed) = match scope.joined {
            Some(Joined::Or) => (distinct(ok.iter().chain(&succeeded)), failing),
            Some(Joined::And) => (succeeded, distinct(failed.iter().chain(&failing))),
            None => (succeeded, failing),
        };
        for closed in 0..scope.closes {
            let Some(before) = started.pop() else {
                break;
            };
            // A subshell's `cd` ends with it; a pipe's last side may keep it.
            ok = if scope.keeps && closed + 1 == scope.closes {
                distinct(before.iter().chain(&ok).chain(&failed))
            } else {
                before
            };
            failed = ok.clone();
        }
        seen = distinct(seen.iter().chain(&ok).chain(&failed));
    }
    distinct(ok.iter().chain(&failed).chain(&called))
}
