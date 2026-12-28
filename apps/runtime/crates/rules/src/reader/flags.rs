//! The programs a role that only reads may run, and the flags each may take.

use crate::js::{self, inherited};

/// The flags a program may take in a reader's command, when some of its flags write or run another program (`rg --pre`,
/// `fd -x`, `sort -o`). A flag not listed refuses the command: a list of what may run stays right as programs grow flags,
/// where a list of what may not keeps missing some.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Flags {
    /// Short flags, one letter each, which may be combined: `-la`.
    short: &'static str,
    /// Short flags that take a value, joined or as the next word: `-g '../../*.ts'`, `../../-g*.ts`.
    short_with_value: &'static str,
    /// Long flags, with or without `=value`.
    long: &'static [&'static str],
    /// Long flags whose value is the next word when it isn't joined with `=`.
    long_with_value: &'static [&'static str],
    /// The most operands it may take: one more is where some programs write.
    operands: Option<usize>,
}

const NONE: Flags = Flags {
    short: "",
    short_with_value: "",
    long: &[],
    long_with_value: &[],
    operands: None,
};

/// How a program a reader may run is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reads {
    /// No flag of its writes or runs another program: it may take any.
    Any,
    /// Its flags are listed.
    Flags(Flags),
    Git,
    Find,
    Sed,
    Env,
    Printf,
    Test,
    Awk,
}

const RG: Flags = Flags {
    short: "nNiSFwlcoLvHhuUaz0qsx",
    short_with_value: "gtTCABmMe",
    long: &[
        "--line-number",
        "--no-line-number",
        "--ignore-case",
        "--smart-case",
        "--case-sensitive",
        "--fixed-strings",
        "--word-regexp",
        "--line-regexp",
        "--files",
        "--files-with-matches",
        "--files-without-match",
        "--count",
        "--count-matches",
        "--only-matching",
        "--invert-match",
        "--hidden",
        "--no-ignore",
        "--no-ignore-vcs",
        "--follow",
        "--text",
        "--multiline",
        "--multiline-dotall",
        "--json",
        "--heading",
        "--no-heading",
        "--with-filename",
        "--no-filename",
        "--column",
        "--vimgrep",
        "--null",
        "--unrestricted",
        "--pcre2",
        "--trim",
        "--stats",
        "--quiet",
        "--no-messages",
        "--color",
        "--sort",
        "--sortr",
        "--max-depth",
        "--max-count",
        "--max-columns",
        "--context",
        "--after-context",
        "--before-context",
        "--glob",
        "--iglob",
        "--type",
        "--type-not",
        "--type-list",
        "--regexp",
        "--replace",
        "--passthru",
    ],
    long_with_value: &[
        "--sort",
        "--sortr",
        "--max-depth",
        "--max-count",
        "--max-columns",
        "--context",
        "--after-context",
        "--before-context",
        "--glob",
        "--iglob",
        "--type",
        "--type-not",
        "--regexp",
        "--replace",
        "--color",
    ],
    operands: None,
};

const FD: Flags = Flags {
    short: "HIiFsapLu0l1g",
    short_with_value: "tedESc",
    long: &[
        "--hidden",
        "--no-ignore",
        "--no-ignore-vcs",
        "--ignore-case",
        "--case-sensitive",
        "--fixed-strings",
        "--glob",
        "--regex",
        "--absolute-path",
        "--full-path",
        "--follow",
        "--print0",
        "--list-details",
        "--type",
        "--extension",
        "--max-depth",
        "--min-depth",
        "--exact-depth",
        "--exclude",
        "--size",
        "--changed-within",
        "--changed-before",
        "--color",
        "--max-results",
    ],
    long_with_value: &[
        "--type",
        "--extension",
        "--max-depth",
        "--min-depth",
        "--exact-depth",
        "--exclude",
        "--size",
        "--changed-within",
        "--changed-before",
        "--color",
        "--max-results",
    ],
    operands: None,
};

const SORT: Flags = Flags {
    short: "nrufhVbdgiMRcCsz",
    short_with_value: "ktS",
    long: &[
        "--numeric-sort",
        "--reverse",
        "--unique",
        "--ignore-case",
        "--human-numeric-sort",
        "--version-sort",
        "--general-numeric-sort",
        "--month-sort",
        "--random-sort",
        "--ignore-leading-blanks",
        "--dictionary-order",
        "--check",
        "--stable",
        "--zero-terminated",
        "--key",
        "--field-separator",
    ],
    long_with_value: &["--key", "--field-separator"],
    operands: None,
};

const UNIQ: Flags = Flags {
    short: "cdDuiz",
    short_with_value: "fsw",
    long: &[
        "--count",
        "--repeated",
        "--unique",
        "--ignore-case",
        "--zero-terminated",
        "--skip-fields",
        "--skip-chars",
        "--check-chars",
    ],
    long_with_value: &["--skip-fields", "--skip-chars", "--check-chars"],
    operands: Some(1),
};

const TREE: Flags = Flags {
    short: "adfiplsughDFrtvCnQNJX",
    short_with_value: "LIP",
    long: &[
        "--gitignore",
        "--noreport",
        "--dirsfirst",
        "--filelimit",
        "--prune",
        "--matchdirs",
        "--charset",
    ],
    long_with_value: &["--filelimit", "--charset"],
    operands: None,
};

const FILE: Flags = Flags {
    short: "bLhiknrsz0",
    long: &[
        "--brief",
        "--mime",
        "--mime-type",
        "--mime-encoding",
        "--dereference",
        "--no-dereference",
    ],
    ..NONE
};

const DATE: Flags = Flags {
    short: "uRj",
    short_with_value: "rdfI",
    long: &["--utc", "--iso-8601", "--rfc-3339", "--date", "--reference"],
    long_with_value: &["--date", "--reference"],
    operands: None,
};

/// `hostname NAME` sets it.
const HOSTNAME: Flags = Flags {
    short: "sfidaAIsy",
    long: &[
        "--short",
        "--fqdn",
        "--ip-address",
        "--all-ip-addresses",
        "--domain",
    ],
    operands: Some(0),
    ..NONE
};

/// How a program is read, where a reader may run it. Git, `find`, `sed`, `awk`, `printf` and `test` are read more closely
/// than by their flags. A `trusted` reader, the coordinator in its own copies (ADR-058), may run beside them programs that
/// only say how the computer stands: not `ps` or `lsof`, whose lines carry other programs' arguments, keys among them.
pub(super) fn reads_of(program: &str, trusted: bool) -> Option<Reads> {
    Some(match program {
        "ls" | "cat" | "head" | "tail" | "wc" | "grep" | "egrep" | "fgrep" | "stat" | "pwd"
        | "echo" | "which" | "cut" | "tr" | "jq" | "diff" | "basename" | "dirname" | "realpath"
        | "du" | "nl" | "true" | "cd" | "seq" => Reads::Any,
        // What a file holds, as a sum or against another, only looks.
        "cmp" | "shasum" | "sha1sum" | "sha256sum" | "md5" | "md5sum" | "cksum" => Reads::Any,
        "printf" => Reads::Printf,
        "test" | "[" | "[[" => Reads::Test,
        "awk" => Reads::Awk,
        "rg" => Reads::Flags(RG),
        "fd" => Reads::Flags(FD),
        "sort" => Reads::Flags(SORT),
        "uniq" => Reads::Flags(UNIQ),
        "tree" => Reads::Flags(TREE),
        "file" => Reads::Flags(FILE),
        "date" => Reads::Flags(DATE),
        "git" => Reads::Git,
        "find" => Reads::Find,
        "sed" => Reads::Sed,
        "env" => Reads::Env,
        // The TypeScript looks a program up in an object, which has these names without anyone listing them, and reads each
        // as a program with no flags of its own.
        program if inherited(program).is_some() => Reads::Flags(NONE),
        "uptime" | "uname" | "whoami" | "id" | "groups" | "nproc" | "sw_vers" | "vm_stat"
        | "df" | "free"
            if trusted =>
        {
            Reads::Any
        }
        "arch" if trusted => Reads::Flags(Flags {
            operands: Some(0),
            ..NONE
        }),
        "hostname" if trusted => Reads::Flags(HOSTNAME),
        _ => return None,
    })
}

/// Why a command's flags go beyond what a reader may use, or nothing when they don't.
pub(super) fn flags_reason(program: &str, flags: &Flags, args: &[String]) -> Option<String> {
    let mut operands = 0;
    let mut index = 0;
    while let Some(word) = args.get(index) {
        index += 1;
        if word == "--" {
            operands += args.len().saturating_sub(index);
            break;
        }
        if word.starts_with("--") {
            let (name, joined) = match word.split_once('=') {
                Some((name, _)) => (name, true),
                None => (word.as_str(), false),
            };
            if !flags.long.contains(&name) {
                return Some(format!(
                    "`{program} {name}` isn't among the flags a reader may use."
                ));
            }
            if !joined && flags.long_with_value.contains(&name) {
                index += 1;
            }
            continue;
        }
        let digit = js::byte(word, 1).is_some_and(|c| c.is_ascii_digit());
        if word.starts_with('-') && word.len() > 1 && !digit {
            for (at, letter) in word.char_indices().skip(1) {
                if flags.short_with_value.contains(letter) {
                    if at + 1 == word.len() {
                        index += 1;
                    }
                    break;
                }
                if !flags.short.contains(letter) {
                    // The TypeScript names one UTF-16 unit, which for a character outside the BMP is half of one.
                    let letter = if letter.len_utf16() == 1 {
                        letter
                    } else {
                        char::REPLACEMENT_CHARACTER
                    };
                    return Some(format!(
                        "`{program} -{letter}` isn't among the flags a reader may use."
                    ));
                }
            }
            continue;
        }
        operands += 1;
    }
    flags
        .operands
        .is_some_and(|most| operands > most)
        .then(|| format!("`{program}` would write to its last operand."))
}
