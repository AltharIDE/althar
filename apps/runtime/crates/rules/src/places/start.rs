//! The names a command may give a folder at the start of a path: the home folder, the temp folder, where it runs.

use crate::js::{self, pattern::patterns, replace_start, starts_with_any_case};

patterns! {
    /// A Windows drive.
    DRIVE = new(r"^[A-Za-z]:");
}

/// The names of a folder, each with the part of it JavaScript's pattern keeps as a group of its own.
pub(crate) struct StartWords {
    names: &'static [(&'static str, Option<&'static str>)],
    any_case: bool,
}

/// A folder's name at the start of a path.
pub(super) struct Start<'a> {
    /// How long it is, in bytes.
    pub length: usize,
    whole: &'a str,
    inner: Option<&'a str>,
}

/// The home folder, as a command may name it at the start of a path: in a POSIX shell, PowerShell or cmd.
pub(crate) static HOME_WORD: StartWords = StartWords {
    names: &[
        ("~", None),
        ("$HOME", None),
        ("${HOME}", None),
        ("$env:USERPROFILE", Some("USERPROFILE")),
        ("$env:HOME", Some("HOME")),
        ("%USERPROFILE%", None),
    ],
    any_case: true,
};

/// The temp folder, as a command may name it at the start of a path.
pub(super) static TEMP_WORD: StartWords = StartWords {
    names: &[
        ("$TMPDIR", None),
        ("${TMPDIR}", None),
        ("$TMP", None),
        ("$TEMP", None),
        ("$env:TEMP", Some("TEMP")),
        ("$env:TMP", Some("TMP")),
        ("%TEMP%", None),
        ("%TMP%", None),
    ],
    any_case: true,
};

/// The folder a command runs in, as it may name it at the start of a path.
pub(super) static HERE_WORD: StartWords = StartWords {
    names: &[("$PWD", None), ("${PWD}", None)],
    any_case: false,
};

/// A variable a path may start with that the rules can read: the temp folder, or where the command runs. Any other `$…`,
/// `%…%` or backtick is worked out only when the command runs.
pub(super) static KNOWN_WORDS: StartWords = StartWords {
    names: &[
        ("$TMPDIR", None),
        ("${TMPDIR}", None),
        ("$TMP", None),
        ("$TEMP", None),
        ("$env:TEMP", Some("TEMP")),
        ("$env:TMP", Some("TMP")),
        ("%TEMP%", None),
        ("%TMP%", None),
        ("$PWD", None),
        ("${PWD}", None),
    ],
    any_case: true,
};

impl StartWords {
    /// The name a path starts with, alone or before a separator.
    pub(super) fn start_of<'a>(&self, path: &'a str) -> Option<Start<'a>> {
        self.names.iter().find_map(|(name, inner)| {
            let length = if self.any_case {
                starts_with_any_case(path, name)?
            } else {
                path.starts_with(name).then_some(name.len())?
            };
            matches!(js::byte(path, length), None | Some(b'/' | b'\\')).then(|| Start {
                length,
                whole: js::slice(path, 0, length),
                // It ends the name, after `$env:`.
                inner: inner.map(|inner| js::slice(path, length - inner.len(), length)),
            })
        })
    }

    /// Whether a path starts with one.
    pub fn starts(&self, path: &str) -> bool {
        self.start_of(path).is_some()
    }

    /// `path.replace(WORD, folder)`.
    pub fn replaced(&self, path: &str, folder: &str) -> String {
        match self.start_of(path) {
            Some(start) => replace_start(
                path,
                start.length,
                &[Some(start.whole), start.inner],
                folder,
            ),
            None => path.to_owned(),
        }
    }

    /// The path without it.
    pub fn without(&self, path: &str) -> String {
        let from = self.start_of(path).map_or(0, |start| start.length);
        js::from(path, from).to_owned()
    }
}

/// The paths a command's word may name: itself, and what follows an `@` or an `=` (`curl -d @file`, `--key-file=path`).
pub(crate) fn paths_in_word(word: &str) -> Vec<&str> {
    let after_equals = word.split_once('=').map_or(word, |(_, after)| after);
    js::once([word, js::after_last(word, '@'), after_equals])
        .into_iter()
        .filter(|part| {
            !part.is_empty()
                && (HOME_WORD.starts(part)
                    || part.starts_with('.')
                    || part.contains(['/', '\\'])
                    || DRIVE.test(part))
        })
        .collect()
}
