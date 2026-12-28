//! Reading a command line: into the commands and words a POSIX shell would run, what each really runs past the words
//! that only run it, the same for cmd's and PowerShell's, and where each writes.

mod heredocs;
mod parse;
mod short;
mod split;
mod unwrap;
mod web;
mod windows;
mod writes;

pub use heredocs::{ASSIGNMENT, takes_script, without_quoted_heredocs};
pub use parse::{Joined, Parsed, Scope, parse, redirects_last};
pub use short::{program_of, short_command};
pub use split::{Separator, Split, split};
pub use unwrap::{commands_in, unwrap, unwrapped, xargs_runs};
pub use web::reads_web;
pub use windows::{line_readings, readings};
pub use writes::{Copied, copied, only_redirects, operands_of, redirects, writes};

/// A command's words.
pub type Words = Vec<String>;

/// What sends a command's output or input elsewhere.
pub const REDIRECTS: [&str; 5] = [">>", "&>", "2>", ">", "<"];

/// Whether a word is one of `REDIRECTS`.
pub fn is_redirect(word: &str) -> bool {
    REDIRECTS.contains(&word)
}

/// Whether a word reads as a redirect of a command's output.
pub fn is_output_redirect(word: &str) -> bool {
    word != "<" && is_redirect(word)
}

/// The words a shell reads before a command it runs: `then rm …`.
pub const SHELL_KEYWORDS: [&str; 9] = [
    "if", "then", "else", "elif", "do", "while", "until", "!", "{",
];

/// Shells and interpreters that run a script they're given: `bash ops/run.sh deploy`.
pub const INTERPRETERS: [&str; 9] = [
    "bash", "sh", "zsh", "dash", "python", "python3", "node", "ruby", "perl",
];

/// Programs whose last argument is the place they write.
pub const WRITES_LAST: [&str; 6] = ["cp", "mv", "ln", "install", "rsync", "scp"];

/// A program's name without the folder it is in.
pub fn name_of(word: &str) -> &str {
    crate::js::after_last(word, '/')
}
