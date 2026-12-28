//! The hosts a rule, a command and a sandbox's list name.

use url::Url;

use crate::effort::Effort;
use crate::js::{self, pattern::patterns};
use crate::shell::{commands_in, line_readings, name_of};
use crate::system::System;

patterns! {
    /// A name of several labels, as the internet's hosts have.
    HOST_NAME = new(r"^[a-z0-9-]+(\.[a-z0-9-]+)+$");
}

/// The last labels of names that are files a command runs, not hosts.
const FILE_EXTENSIONS: [&str; 48] = [
    "bash", "c", "cfg", "conf", "cpp", "cs", "css", "csv", "cts", "env", "fish", "go", "h", "html",
    "ini", "java", "js", "json", "jsx", "kt", "less", "lock", "log", "lua", "md", "mjs", "mts",
    "php", "pl", "py", "rb", "rs", "sass", "scss", "sh", "sql", "svelte", "swift", "toml", "ts",
    "tsv", "tsx", "txt", "vue", "xml", "yaml", "yml", "zsh",
];

fn is_file_name(name: &str) -> bool {
    FILE_EXTENSIONS.contains(&js::after_last(name, '.'))
}

/// The host a person or a command types: a URL's, or a bare one's; none for a wildcard, a name of one label but
/// `localhost`, or what is no host.
pub fn host_of(typed: &str) -> Option<String> {
    let words = js::trim(typed).to_lowercase();
    if words.is_empty() || words.contains('*') {
        return None;
    }
    let url = if words.contains("://") {
        Url::parse(&words)
    } else {
        Url::parse(&format!("https://{words}"))
    };
    let url = url.ok()?;
    let name = url.host_str()?;
    (HOST_NAME.test(name) || name == "localhost").then(|| name.to_owned())
}

/// Whether Claude Code runs a line that starts so outside its sandbox where its list names it. As 2.1 does, never one that
/// starts with `bun`, though `bunx` it does: such a line runs in the sandbox whatever the list says.
pub fn runs_outside(command: &str) -> bool {
    let command = js::trim(command);
    let program = command.find(js::is_space).unwrap_or(command.len());
    name_of(js::slice(command, 0, program)) != "bun"
}

/// A command as a sandbox's list takes it: how it starts, its words with single spaces. None for nothing, and for what
/// never runs outside the sandbox however it is listed (`runs_outside`).
pub fn command_start_of(typed: &str) -> Option<String> {
    let words = js::single_spaced(js::trim(typed));
    let words = words.strip_suffix(" *").unwrap_or(&words);
    (!words.is_empty() && words != "*" && runs_outside(words)).then(|| words.to_owned())
}

/// A rule's pattern as a host, where it is one: a URL's host, a name with a wildcard for the hosts under it
/// (`*.example.com`), or a bare host. A word that reads as a file a command runs (`deploy.sh`, `release.yml`) is a
/// command, not a host, though `host_of` can read either as a name.
fn host_pattern_of(pattern: &str) -> Option<String> {
    let typed = js::trim(pattern).to_lowercase();
    let name = typed.strip_prefix("*.").unwrap_or(&typed);
    let host = host_of(name)?;
    // A file name is what a command rule names more often than a host: its last label is an extension.
    (typed.contains("://") || !is_file_name(name)).then_some(host)
}

/// Whether a host is the one a rule names, or one under it: its own name, or a name that ends in `.` and it.
fn host_matches(rule: &str, host: &str) -> bool {
    host.strip_suffix(rule)
        .is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

/// The host a command's word names, where it names one: a URL's host, or a bare host that isn't a file name.
fn named_host_of(word: &str) -> Option<String> {
    let typed = js::trim(word);
    if typed.is_empty() {
        return None;
    }
    if typed.contains("://") {
        return host_of(typed);
    }
    let bare = typed.strip_prefix(['\'', '"']).unwrap_or(typed);
    let host = host_of(bare.strip_suffix(['\'', '"']).unwrap_or(bare))?;
    // A path, an option or a file a command names isn't a host: `./deploy.sh`, `--host=x`, `cat deploy.sh`.
    if typed.starts_with(['-', '.']) || typed.contains(['/', '\\']) {
        return None;
    }
    (!is_file_name(&typed.to_lowercase())).then_some(host)
}

/// The hosts a line's commands name, those that a package runner or an interpreter runs for them too.
pub(crate) fn hosts_in(text: &str, system: &System, effort: &Effort) -> Vec<String> {
    let mut named = Vec::new();
    for line in line_readings(text, system, effort) {
        for words in &line.commands {
            for command in std::iter::once(words.clone()).chain(commands_in(words, effort)) {
                named.extend(command.iter().filter_map(|word| named_host_of(word)));
            }
        }
    }
    js::once(named)
}

/// Whether a rule kept for a pattern is met by one of these hosts.
pub(crate) fn meets_host(pattern: &str, hosts: &[String]) -> bool {
    host_pattern_of(pattern).is_some_and(|rule| hosts.iter().any(|host| host_matches(&rule, host)))
}

/// Whether a never rule kept for this pattern refuses more than its own words: one that reads as a host meets a request
/// for that host or any host under it, and a command naming them, however it was kept. An allow rule meets only its own
/// words.
pub fn refuses_hosts_under(pattern: &str) -> bool {
    host_pattern_of(pattern).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meets_a_host_and_those_under_it() {
        let hosts = ["api.example.com".to_owned()];
        assert!(meets_host("example.com", &hosts));
        assert!(meets_host("*.example.com", &hosts));
        assert!(!meets_host("ample.com", &hosts));
        assert!(!refuses_hosts_under("deploy.sh"));
    }
}
