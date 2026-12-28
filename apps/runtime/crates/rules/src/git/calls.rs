//! Which of git's commands a command runs, and in which folder.

use crate::js;
use crate::paths::Paths;
use crate::shell::{Words, name_of};

/// A git command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GitCall {
    pub subcommand: String,
    pub args: Words,
    /// The folder git works in, after `-C`.
    pub cwd: String,
    /// Global options that point git at another repository: `--git-dir`, `--work-tree`.
    pub elsewhere: Vec<String>,
}

/// The git command a command runs from a folder, past git's own options; none where it runs none.
pub(crate) fn git_call(words: &[String], cwd: &str, paths: &Paths) -> Option<GitCall> {
    if name_of(js::word(words, 0)) != "git" {
        return None;
    }
    let mut at = cwd.to_owned();
    let mut elsewhere = Vec::new();
    let mut index = 1;
    loop {
        let word = words.get(index)?.as_str();
        let value = words.get(index + 1).map_or(".", String::as_str);
        match word {
            "-C" => {
                at = paths.resolve(&[&at, value]);
                index += 2;
            }
            "--git-dir" | "--work-tree" => {
                elsewhere.push(paths.resolve(&[&at, value]));
                index += 2;
            }
            "-c" | "--namespace" | "--exec-path" | "--super-prefix" | "--config-env"
            | "--list-cmds" => index += 2,
            word => {
                let joined = word
                    .strip_prefix("--git-dir=")
                    .or_else(|| word.strip_prefix("--work-tree="));
                if let Some(joined) = joined {
                    elsewhere.push(paths.resolve(&[&at, joined]));
                } else if !word.starts_with('-') {
                    return Some(GitCall {
                        subcommand: word.to_owned(),
                        args: js::rest(words, index + 1).to_vec(),
                        cwd: at,
                        elsewhere,
                    });
                }
                index += 1;
            }
        }
    }
}
