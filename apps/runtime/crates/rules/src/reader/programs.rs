//! What one command of a role that only reads would do, program by program.

use super::Trust;
use super::flags::{Reads, flags_reason, reads_of};
use super::git::git_reason;
use super::names::is_substituted;
use crate::js::{self, pattern::patterns};
use crate::shell::{name_of, only_redirects, writes};

patterns! {
    /// The folders a reader may name a program in by its path: the system's and its package managers', on macOS and Linux,
    /// never a repository's. Named so anywhere else (`./cat`, `node_modules/.bin/cat`, `~/bin/cat`), a program is what that
    /// folder holds, whatever its name says.
    SYSTEM_PROGRAMS = new(r"^\/(s?bin|usr\/s?bin|usr\/local\/s?bin|opt\/homebrew\/s?bin|home\/linuxbrew\/\.linuxbrew\/s?bin|snap\/bin|run\/current-system\/sw\/bin|nix\/var\/nix\/profiles\/default\/bin)\/[^/]+$");
    /// A `printf` format that only prints what it is given as text (`%s`, `%b`, `%q`, `%c`, `%%`): zsh works out a number it
    /// is given as arithmetic, which can set a variable (`printf %d PATH=1`) or run a command.
    PRINTF_TEXT = new(r"%(%|(\d+\$)?[-+ #0]*\d*(\.\d*)?[sbqc])");
    /// What in an `awk` program writes or runs a command: `system()`, a pipe to or from one (`print | "sort"`, `"date" |
    /// getline`), `print` or `printf` to a file, and gawk's `@load` and `@include`. A comparison inside a `print` (`print ($1
    /// > 2)`) reads as one too, which only refuses more.
    AWK_RUNS = new(r"\bsystem\s*\(|\|&|\|\s*getline\b|\bprintf?\b[^;{}\n]*[|>]|@(load|include)\b");
    /// `awk`'s flags that only say how it reads: a field separator, a variable set for its program.
    AWK_FLAGS = new(r"^(-F.*|-v.*|--)$");
}

/// `find`'s tests and options that only look; an action (`-exec`, `-delete`, `-fprint`) isn't one.
const FIND_LOOKS: [&str; 49] = [
    "-name",
    "-iname",
    "-path",
    "-ipath",
    "-wholename",
    "-iwholename",
    "-regex",
    "-iregex",
    "-type",
    "-maxdepth",
    "-mindepth",
    "-newer",
    "-mtime",
    "-mmin",
    "-atime",
    "-amin",
    "-ctime",
    "-cmin",
    "-size",
    "-empty",
    "-user",
    "-group",
    "-perm",
    "-readable",
    "-writable",
    "-executable",
    "-links",
    "-inum",
    "-samefile",
    "-depth",
    "-follow",
    "-xdev",
    "-mount",
    "-prune",
    "-print",
    "-print0",
    "-not",
    "-and",
    "-or",
    "-a",
    "-o",
    "-true",
    "-false",
    "-L",
    "-H",
    "-P",
    "-E",
    "-x",
    "-s",
];

/// The shell's own commands that set a variable, an alias or a function, or how the shell finds a command, or that run
/// what they're given: after `read PATH`, `hash -p ./cat cat` or `alias cat=./cat`, a plain `cat` would run the
/// repository's. Never a reader's, wherever they come in a line.
const SHELL_STATE: [&str; 37] = [
    "read",
    "declare",
    "typeset",
    "local",
    "export",
    "readonly",
    "set",
    "unset",
    "alias",
    "unalias",
    "hash",
    "rehash",
    "unhash",
    "enable",
    "disable",
    "builtin",
    "source",
    ".",
    "eval",
    "exec",
    "trap",
    "shopt",
    "setopt",
    "unsetopt",
    "emulate",
    "mapfile",
    "readarray",
    "function",
    "functions",
    "autoload",
    "zmodload",
    "let",
    "getopts",
    "integer",
    "float",
    "vared",
    "print",
];

/// `test` operators that work out their operand as a variable's subscript (`-v`, `-R`) or as arithmetic (zsh's `-t`), which can run a command.
const TEST_EVALUATES: [&str; 3] = ["-v", "-R", "-t"];

/// What `[[` works out as arithmetic besides, which can run a command through a subscript: its numeric comparisons.
const DOUBLE_TEST_EVALUATES: [&str; 6] = ["-eq", "-ne", "-lt", "-le", "-gt", "-ge"];

/// Whether a program is named by a path that isn't the system's.
pub(super) fn is_elsewhere(named: &str) -> bool {
    named.contains('/') && !SYSTEM_PROGRAMS.test(named)
}

/// Why a program in a folder of its own isn't run.
pub(super) fn elsewhere_reason(named: &str) -> String {
    format!(
        "`{named}` runs what that folder holds, not the system's `{}`, and this role only reads.",
        name_of(named)
    )
}

/// Why a command would write to a place, or nothing where it writes nowhere, or throws away what it prints.
pub(super) fn written_reason(words: &[String]) -> Option<String> {
    let written = writes(words)
        .into_iter()
        .find(|target| target != "/dev/null")?;
    Some(format!(
        "It would write to {written}, and this role only reads."
    ))
}

/// A `sed` script as it is read.
struct Sed<'a> {
    script: &'a [u8],
    at: usize,
}

impl Sed<'_> {
    fn here(&self) -> Option<u8> {
        self.script.get(self.at).copied()
    }

    fn takes(&mut self, any: &[u8]) -> bool {
        let taken = self.here().is_some_and(|c| any.contains(&c));
        self.at += usize::from(taken);
        taken
    }

    fn spaces(&mut self) {
        while self.takes(b" \t") {}
    }

    /// Whether any digits were there.
    fn digits(&mut self) -> bool {
        let from = self.at;
        while self.takes(b"0123456789") {}
        self.at > from
    }

    /// Reads an address where there is one; false for one that can't be read.
    fn address(&mut self) -> bool {
        if self.takes(b"$") {
            return true;
        }
        if self.digits() {
            return !self.takes(b"~") || self.digits();
        }
        if !self.takes(b"/") {
            return true;
        }
        loop {
            match self.here() {
                None | Some(b'\n') => return false,
                Some(b'/') => break,
                Some(b'\\') => self.at += 2,
                Some(_) => self.at += 1,
            }
        }
        self.at += 1;
        while self.takes(b"IM") {}
        true
    }

    /// Whether it only prints lines or moves on: a line (`p`, `l`), its number (`=`), the next (`n`), or stop (`q`).
    fn prints_only(&mut self) -> bool {
        let mut depth = 0_usize;
        let mut commands = 0_usize;
        while self.at < self.script.len() {
            self.spaces();
            if self.here().is_none() {
                break;
            }
            if self.takes(b";\n") {
                continue;
            }
            if self.takes(b"}") {
                let Some(outer) = depth.checked_sub(1) else {
                    return false;
                };
                depth = outer;
                continue;
            }
            if !self.address() {
                return false;
            }
            if self.takes(b",") {
                let read = if self.takes(b"+~") {
                    self.digits()
                } else {
                    self.address()
                };
                if !read {
                    return false;
                }
            }
            self.spaces();
            self.takes(b"!");
            self.spaces();
            if self.takes(b"{") {
                depth += 1;
                continue;
            }
            if self.takes(b"qQ") {
                self.digits();
            } else if !self.takes(b"pl=n") {
                return false;
            }
            commands += 1;
            self.spaces();
            if self.here().is_some_and(|c| !b";\n}".contains(&c)) {
                return false;
            }
        }
        depth == 0 && commands > 0
    }
}

/// Whether a `sed` script only prints lines, however many and wherever: `1,40p`, `$p`, `/re/,/^## /p`, `12,+8p`,
/// `1850,1885p;2035,2060p`, `455,535{=;p;}`. Any other command (`w`, `e`, `r`, `s`, which can write or run one) refuses it.
fn sed_prints_only(script: &str) -> bool {
    Sed {
        script: script.as_bytes(),
        at: 0,
    }
    .prints_only()
}

/// Why a `printf` would set a variable, or work out what it is given as arithmetic; nothing where it only prints.
fn printf_reason(args: &[String]) -> Option<String> {
    let first = args.first()?;
    if first.starts_with('-') && first != "--" && first != "-" {
        return Some(format!(
            "`printf {first}` can set a variable, as `-v` does, and this role only reads."
        ));
    }
    let format = if first == "--" { args.get(1)? } else { first };
    PRINTF_TEXT.replace_all(format, "").contains('%').then(|| {
        "`printf` may only print text here, as `%s` does: a number it is given is worked out as arithmetic, which can set a variable, and this role only reads.".to_owned()
    })
}

/// Why an `awk` command would write a file or run a command, or nothing where its program only prints what it reads.
fn awk_reason(args: &[String]) -> Option<String> {
    let mut at = 0;
    while let Some(flag) = args.get(at).filter(|arg| arg.starts_with('-')) {
        if !AWK_FLAGS.test(flag) {
            return Some(format!(
                "`awk {flag}` reads its program from a file or loads more, and this role only reads."
            ));
        }
        at += 1;
        if flag == "--" {
            break;
        }
        if flag == "-F" || flag == "-v" {
            at += 1;
        }
    }
    AWK_RUNS.test(&js::word(args, at).replace("||", "")).then(|| {
        "`awk` may only print what it reads here: `system()`, a pipe or `print > file` runs a command or writes, and this role only reads.".to_owned()
    })
}

/// Why one command would change something or run another program, or nothing when it only looks: each said to its end,
/// that the role only reads.
pub(crate) fn words_reason(words: &[String], trust: Trust) -> Option<String> {
    let reason = program_reason(words, trust)?;
    if reason.ends_with("only reads.") {
        return Some(reason);
    }
    let said = reason.strip_suffix('.').unwrap_or(&reason);
    Some(format!("{said}, and this role only reads."))
}

/// The same, as each program's own rule says it.
fn program_reason(words: &[String], trust: Trust) -> Option<String> {
    let named = js::word(words, 0);
    let program = name_of(named);
    if let Some(reason) = written_reason(words) {
        return Some(reason);
    }
    // Where a shell's output goes, thrown away.
    if only_redirects(words) {
        return None;
    }
    if is_substituted(named) {
        return Some("What `$(…)` prints can't be the command to run: name the program, as this role only reads.".to_owned());
    }
    if is_elsewhere(named) {
        return Some(elsewhere_reason(named));
    }
    if SHELL_STATE.contains(&program) {
        return Some(format!(
            "`{program}` can set a variable, a function or an alias, or how the shell finds a command, and this role only reads."
        ));
    }
    let Some(reads) = reads_of(program, trust != Trust::None) else {
        return Some(format!(
            "`{program}` isn't on the list of commands that only look, and this role only reads."
        ));
    };
    let args = js::rest(words, 1);
    match reads {
        Reads::Any => None,
        Reads::Git => git_reason(words, trust),
        Reads::Env => (!args.is_empty())
            .then(|| "`env` runs another command, and this role only reads.".to_owned()),
        Reads::Printf => printf_reason(args),
        Reads::Awk => awk_reason(args),
        Reads::Test => {
            let operator = args.iter().find(|arg| {
                TEST_EVALUATES.contains(&arg.as_str())
                    || (program == "[[" && DOUBLE_TEST_EVALUATES.contains(&arg.as_str()))
            })?;
            Some(format!(
                "`{program} {operator}` works out its operand as a variable or as arithmetic, which can run a command, and this role only reads."
            ))
        }
        Reads::Find => {
            let action = args
                .iter()
                .find(|arg| arg.starts_with('-') && !FIND_LOOKS.contains(&arg.as_str()))?;
            Some(format!(
                "`find {action}` isn't a test that only looks, and this role only reads."
            ))
        }
        Reads::Sed => {
            let takes = ["-n", "-E", "-r", "--quiet", "--silent"];
            if args
                .iter()
                .any(|arg| arg.starts_with('-') && !takes.contains(&arg.as_str()))
            {
                return Some("`sed` with those flags can edit files or run commands, and this role only reads.".to_owned());
            }
            let script = args.iter().find(|arg| !arg.starts_with('-'));
            (!script.is_some_and(|script| sed_prints_only(script))).then(|| {
                "`sed` may only print lines here, as in `sed -n 1,40p`, and this role only reads."
                    .to_owned()
            })
        }
        Reads::Flags(flags) => flags_reason(program, &flags, args),
    }
}
