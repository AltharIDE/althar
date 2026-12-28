//! Where a command writes, as far as its words say.

use serde::Serialize;

use super::{WRITES_LAST, Words, is_output_redirect, is_redirect, name_of};
use crate::js::{self, pattern::patterns};

patterns! {
    /// cmd's switches for its `rmdir`.
    RMDIR_SWITCH = any_case(r"^\/[sq]$");
}

/// Programs whose arguments are all places they write.
const WRITES_ALL: [&str; 11] = [
    "touch", "mkdir", "rm", "rmdir", "tee", "truncate", "chmod", "chown", "chgrp", "unlink",
    "shred",
];

/// Where a command's output goes, as its redirects say: files, not other streams (`2>&1`).
pub fn redirects(words: &[String]) -> Words {
    words
        .iter()
        .zip(js::rest(words, 1))
        .filter(|(word, target)| is_output_redirect(word) && !target.starts_with('&'))
        .map(|(_, target)| target.clone())
        .collect()
}

/// A command made only of the redirects a shell wrapper carried, for where its script's output goes.
pub fn only_redirects(words: &[String]) -> bool {
    is_redirect(js::word(words, 0))
}

/// What a copy or move takes from and where it puts it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Copied {
    /// What it takes.
    pub sources: Words,
    /// Where it puts it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// What a copy or move takes from and where it puts it, as its words say: the last operand is where, but where `-t`
/// names the folder (`-t dir`, `-tdir`, `--target-directory=dir`), every operand is something it takes.
pub fn copied(words: &[String]) -> Copied {
    // Programs that take the folder they copy or move into as `-t`, by the other short flags they take a value for.
    let values = match name_of(js::word(words, 0)) {
        "cp" | "mv" | "ln" => Some("S"),
        "install" => Some("Sgmo"),
        _ => None,
    };
    let mut operands = Words::new();
    let mut folder: Option<String> = None;
    let mut rest = js::rest(words, 1).iter();
    while let Some(word) = rest.next() {
        if is_redirect(word) {
            rest.next();
            continue;
        }
        if !word.starts_with('-') {
            operands.push(word.clone());
            continue;
        }
        let Some(values) = values.filter(|_| word != "-" && word != "--") else {
            continue;
        };
        let mut next = || rest.next().cloned().unwrap_or_default();
        if word.starts_with("--") {
            let (name, value) = match word.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (word.as_str(), None),
            };
            if name.len() >= 3 && "--target-directory".starts_with(name) {
                folder = Some(value.map_or_else(next, str::to_owned));
            }
            continue;
        }
        // A cluster of short flags, where the first that takes a value takes the rest of the word, or the next.
        let flags = js::from(word, 1);
        let Some(at) = flags.find(|c| c == 't' || values.contains(c)) else {
            continue;
        };
        let value = match js::from(flags, at + 1) {
            "" => next(),
            value => value.to_owned(),
        };
        if js::byte(flags, at) == Some(b't') {
            folder = Some(value);
        }
    }
    match folder {
        Some(folder) => Copied {
            sources: operands,
            target: Some(folder),
        },
        None => {
            let last = operands.pop();
            Copied {
                target: last.filter(|_| !operands.is_empty()),
                sources: operands,
            }
        }
    }
}

/// The places a command writes, as far as its words say.
pub fn writes(words: &[String]) -> Words {
    let mut targets = redirects(words);
    targets.extend(
        words
            .iter()
            .filter_map(|word| word.strip_prefix("of="))
            .map(str::to_owned),
    );
    let program = name_of(js::word(words, 0));
    let operands = operands_of(words);
    if WRITES_ALL.contains(&program) {
        targets.extend(operands.iter().cloned());
    }
    if WRITES_LAST.contains(&program) {
        targets.extend(copied(words).target);
    }
    if program == "sed"
        && words
            .iter()
            .any(|word| word.starts_with("-i") || word == "--in-place")
    {
        targets.extend(operands.into_iter().skip(1));
    }
    targets
}

/// A command's operands: its words that aren't flags, redirects or where a redirect goes. cmd's `rmdir /s /q` takes
/// switches, not folders at the root, which a POSIX `rmdir` would only remove empty.
pub fn operands_of(words: &[String]) -> Words {
    let rest = js::rest(words, 1);
    let removes = name_of(js::word(words, 0)) == "rmdir";
    rest.iter()
        .enumerate()
        .filter(|(at, word)| {
            let after_redirect = at
                .checked_sub(1)
                .is_some_and(|before| is_redirect(js::word(rest, before)));
            !word.starts_with('-') && !is_redirect(word) && !after_redirect
        })
        .filter(|(_, word)| !(removes && RMDIR_SWITCH.test(word)))
        .map(|(_, word)| word.clone())
        .collect()
}
