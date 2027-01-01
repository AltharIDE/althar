//! The environment a terminal on the workspace has (apps/host/src/workspace/loginEnvironment.ts). The workspace runs as a
//! systemd user service, whose environment is its unit's: the PATH its setup ran with and nothing its account's shell adds.
//! Agents, and the MCP servers they start, had that alone, so `npx`, `uvx` and what nvm, Bun or Homebrew put on a terminal's
//! PATH weren't found, and a server's `${TOKEN}` that the account's shell exports was empty. As it starts, the workspace asks
//! its account's login shell once what it sets, interactive as a terminal's is, and runs with that. A shell that doesn't
//! answer in time, or answers with something unreadable, leaves the service's own.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncReadExt as _;

/// The word this program is started with by the shell, to print the environment it was given.
pub const PRINTS: &str = "print-login-environment";

/// What between the marks is the shell's environment: what its startup files print around it is left out.
const MARK: &str = "__ALTHAR_LOGIN_ENVIRONMENT__";

/// How long the account's startup files may take. An editor's terminal waits about as long.
const WITHIN: Duration = Duration::from_secs(10);

/// At most this much from the shell; an environment is a few kilobytes.
const MOST: usize = 1024 * 1024;

/// What stays the service's own: who it runs as and where, what systemd hands it, and what a shell sets only for itself; and
/// Althar's own controls ([`is_kept`]).
const KEPT: [&str; 27] = [
    "HOME",
    "USER",
    "LOGNAME",
    "PWD",
    "OLDPWD",
    "SHLVL",
    "_",
    "TERM",
    "COLUMNS",
    "LINES",
    "PS1",
    "PS2",
    "PS3",
    "PS4",
    "PROMPT_COMMAND",
    "NODE_OPTIONS",
    "NOTIFY_SOCKET",
    "CREDENTIALS_DIRECTORY",
    "WATCHDOG_USEC",
    "WATCHDOG_PID",
    "INVOCATION_ID",
    "JOURNAL_STREAM",
    "SYSTEMD_EXEC_PID",
    "MANAGERPID",
    "LISTEN_FDS",
    "LISTEN_PID",
    "LISTEN_FDNAMES",
];

fn is_kept(name: &str) -> bool {
    let controls = name.strip_prefix("ALTHAR_").is_some_and(|rest| {
        let is_in = |one: u8| matches!(one, b'A'..=b'Z' | b'0'..=b'9' | b'_');
        rest.bytes().all(is_in)
    });
    controls || KEPT.contains(&name)
}

/// Prints this program's environment between the marks.
pub fn print() {
    let all = std::env::vars_os();
    let all = all.map(|(name, value)| {
        let value = value.to_string_lossy().into_owned();
        (name.to_string_lossy().into_owned(), Value::from(value))
    });
    let said = Value::Object(all.collect());
    let _ = write!(std::io::stdout(), "{MARK}{said}{MARK}");
}

/// What the shell printed, between the marks, as the variables it set; none where it isn't that.
fn read(printed: &str) -> Option<BTreeMap<String, String>> {
    let start = printed.find(MARK)? + MARK.len();
    let said = printed.get(start..printed.rfind(MARK)?)?;
    let Value::Object(said) = serde_json::from_str(said).ok()? else {
        return None;
    };
    let words = said.into_iter().filter_map(|(name, value)| match value {
        Value::String(value) => Some((name, value)),
        _ => None,
    });
    Some(words.collect())
}

/// Of what the shell set, what the workspace takes: everything but what stays the service's own.
fn taken_from(shell: BTreeMap<String, String>) -> Vec<(String, String)> {
    let taken = shell.into_iter().filter(|(name, value)| {
        // One the system would refuse is none.
        !is_kept(name) && !name.is_empty() && !name.contains(['=', '\0']) && !value.contains('\0')
    });
    taken.collect()
}

/// A word the shell reads as it is.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// The account's own shell: the one it logs in with, else sh.
async fn login_shell(named: Option<String>) -> String {
    let is_whole = |shell: &String| Path::new(shell).is_absolute();
    if let Some(named) = named.filter(is_whole) {
        return named;
    }
    let account = rustix::process::getuid().as_raw().to_string();
    let asked = tokio::process::Command::new("getent")
        .args(["passwd", &account])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let said = tokio::time::timeout(Duration::from_secs(2), asked).await;
    let own = said.ok().and_then(Result::ok).and_then(|said| {
        let said = String::from_utf8_lossy(&said.stdout).into_owned();
        said.trim_end().rsplit(':').next().map(str::to_owned)
    });
    own.filter(is_whole).unwrap_or_else(|| "/bin/sh".to_owned())
}

/// A shell and whatever its startup files started, which go together: an interactive shell takes no notice of SIGTERM, and a
/// startup file can start something that keeps its output open.
struct Session(Option<rustix::process::Pid>);

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(leader) = self.0 {
            // Gone already, for most.
            let _ = rustix::process::kill_process_group(leader, rustix::process::Signal::KILL);
        }
    }
}

/// What a line prints in a shell as a person's terminal has it, from its start to the second mark; none where it says more
/// than an environment does, or there is no such shell.
async fn printed(shell: &str, line: &str) -> Option<String> {
    let mut command = tokio::process::Command::new(shell);
    command
        .args(["-i", "-l", "-c", line])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: between the fork and the shell's start it makes one system call, which allocates nothing and takes no lock. In a
    // session of its own, the shell has no terminal to wait for.
    unsafe {
        command.pre_exec(|| Ok(rustix::process::setsid().map(drop)?));
    }
    let mut child = command.spawn().ok()?;
    let id = child.id().and_then(|id| i32::try_from(id).ok());
    let _session = Session(id.and_then(rustix::process::Pid::from_raw));
    let mut out = child.stdout.take()?;
    let mut said = Vec::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        let read = out.read(&mut part).await.ok()?;
        said.extend_from_slice(&part[..read]);
        if said.len() > MOST {
            return None;
        }
        let text = String::from_utf8_lossy(&said);
        // All there is to say is said: what follows, and whatever its startup left running, isn't waited for.
        if read == 0 || text.find(MARK) != text.rfind(MARK) {
            return Some(text.into_owned());
        }
    }
}

/// The variables the account's login shell sets that the workspace takes, or none where it couldn't be asked. Never fails: the
/// workspace starts either way, and says in its log which it runs with.
pub async fn environment() -> Vec<(String, String)> {
    let shell = login_shell(std::env::var("SHELL").ok()).await;
    asked(&shell, WITHIN).await
}

async fn asked(shell: &str, within: Duration) -> Vec<(String, String)> {
    let program = std::env::current_exe().unwrap_or_default();
    let line = format!("{} {PRINTS}", quoted(&program.to_string_lossy()));
    let said = tokio::time::timeout(within, printed(shell, &line)).await;
    let Some(set) = said.ok().flatten().as_deref().and_then(read) else {
        tracing::warn!(
            shell,
            "The workspace runs with its service’s environment: its login shell didn’t say its own"
        );
        return Vec::new();
    };
    let taken = taken_from(set);
    tracing::info!(
        shell,
        variables = taken.len(),
        "The workspace runs with its login shell’s environment"
    );
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_between_the_marks_is_read() {
        let set = |printed: &str| read(printed).map(taken_from);
        let said = r#"{"PATH":"/a:/b","TOKEN":"made-up","HOME":"/x","ALTHAR_NODE":"/n","ALTHAR_x":"kept as another's","_":"/env","PS1":"$","N":3}"#;
        let taken = set(&format!("motd{MARK}{said}{MARK}after")).unwrap();
        let names: Vec<&str> = taken.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["ALTHAR_x", "PATH", "TOKEN"]);
        for not in [
            "nothing at all".to_owned(),
            MARK.to_owned(),
            format!("{MARK}[]{MARK}"),
            format!("{MARK}{{"),
            format!("{MARK}not json{MARK}"),
        ] {
            assert_eq!(set(&not), None, "{not}");
        }
    }

    #[tokio::test]
    async fn a_shell_that_says_nothing_readable_or_never_ends_is_let_go_of() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = althar_kit::files::private_temp("althar-login-").unwrap();
        let shell = |name: &str, script: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            path.to_string_lossy().into_owned()
        };
        let long = Duration::from_secs(20);
        // Its startup files print around it, and leave something running that holds its output.
        let noisy =
            format!("echo hello; printf '%s' '{MARK}{{\"A\":\"b\"}}{MARK}'; sleep 600 & sleep 600");
        let noisy = shell("noisy", &noisy);
        assert_eq!(
            asked(&noisy, long).await,
            [("A".to_owned(), "b".to_owned())]
        );
        assert!(asked(&shell("silent", "exit 3"), long).await.is_empty());
        let hangs = shell("hangs", "trap '' TERM; sleep 600");
        assert!(asked(&hangs, Duration::from_millis(200)).await.is_empty());
        let endless = shell("endless", "yes endless");
        assert!(asked(&endless, long).await.is_empty());
        assert!(asked("/nowhere/at/all", long).await.is_empty());
    }

    #[test]
    fn a_word_is_the_shell_s_as_it_is() {
        assert_eq!(quoted("/opt/it's here"), r"'/opt/it'\''s here'");
    }
}
