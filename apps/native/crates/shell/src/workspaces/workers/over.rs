//! `ssh.sh` run over the person's own OpenSSH, an operation at a time, as `workerSetup.ts`'s `bootstrap` does it: the
//! script piped to the machine's sh, its events read as they come, and how it ended (a deadline, a host key seen for the first
//! time or changed, a login refused, a step that said it failed). Also what OpenSSH makes of a target (`ssh -G`), the
//! machine's own key read for the person to compare, and the public key a login used.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use althar_contract::transport::ssh::{SshTarget, quote};
use regex::Regex;
use serde_json::{Value, json};

use super::lines::{for_the_log, ssh_address_of, worker_ssh_args};
use super::system::{Program, WorkerLog, WorkerSystem};
use crate::workspaces::run::{Cancel, Ran, RunOptions};
use crate::workspaces::setup::steps::{
    Event, UnknownKey, events_in, fingerprint_of, host_of, last_words, logged_in_with,
};

/// `ssh.sh`, piped to the machine's sh.
const SCRIPT: &str = include_str!("../../../../../../host/bootstrap/ssh.sh");

/// Adding a worker's steps, by their place.
pub const REACH: usize = 0;
pub const LOOK: usize = 1;
pub const GET: usize = 2;
pub const ENROLL: usize = 3;
pub const START: usize = 4;
pub const CHECK: usize = 5;
/// The steps' names, then the last place, which is after them all.
pub const STEP_NAMES: [&str; 7] = ["reach", "look", "get", "enroll", "start", "check", "done"];

fn step_of(name: &str) -> Option<usize> {
    STEP_NAMES[..6].iter().position(|one| *one == name)
}

/// Why a step stopped.
#[derive(Debug)]
pub enum Fail {
    /// A step that stopped, by its code, where it was, and its words or the command that puts it right, where it said.
    Stopped {
        code: String,
        step: usize,
        said: Option<String>,
    },
    /// The machine's key, seen for the first time: the person's to trust.
    Unknown(UnknownKey),
    /// The run was called off, stopped or replaced.
    Aborted,
    /// Anything else, in its own words: a target OpenSSH won't be given, a file that couldn't be written.
    Other(String),
}

impl Fail {
    pub fn stopped(code: &str, step: usize) -> Fail {
        Fail::Stopped {
            code: code.to_owned(),
            step,
            said: None,
        }
    }

    pub fn said(code: &str, step: usize, said: Option<String>) -> Fail {
        Fail::Stopped {
            code: code.to_owned(),
            step,
            said,
        }
    }

    /// Whether this is a step that stopped with this code.
    pub fn is_code(&self, wanted: &str) -> bool {
        matches!(self, Fail::Stopped { code, .. } if code == wanted)
    }

    /// The code a step stopped with.
    pub fn code(&self) -> Option<&str> {
        match self {
            Fail::Stopped { code, .. } => Some(code),
            _ => None,
        }
    }
}

/// How one operation is run.
pub struct Call<'a> {
    pub verbose: bool,
    pub timeout: Duration,
    /// Each event, as it comes.
    pub event: Option<&'a mut (dyn FnMut(&Event) + Send)>,
    /// What it stopping at its deadline means, where that isn't the connection's failure.
    pub late: Option<&'a dyn Fn() -> Fail>,
}

impl Default for Call<'_> {
    fn default() -> Self {
        Call {
            verbose: false,
            timeout: Duration::from_secs(60),
            event: None,
            late: None,
        }
    }
}

/// An operation that ended well enough: how the program ended, and its events.
pub struct Done {
    pub ran: Ran,
    pub events: Vec<Event>,
}

/// What OpenSSH makes of a target: the host it reaches, its port, where it keeps known keys, its keys.
struct Where {
    host: String,
    port: u32,
    alias: Option<String>,
    known: PathBuf,
    identities: Vec<PathBuf>,
}

static CHANGED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)HOST IDENTIFICATION HAS CHANGED").unwrap());
static UNKNOWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)Host key verification failed|No .*host key is known").unwrap()
});
static DENIED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)Permission denied|Authentication failed|no supported authentication methods")
        .unwrap()
});
static KEY_TYPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521))$").unwrap());

/// The worker operations over OpenSSH, with the computer and the log they go through.
#[derive(Clone)]
pub struct Over {
    pub system: Arc<dyn WorkerSystem>,
    pub log: Arc<dyn WorkerLog>,
}

impl Over {
    /// ssh.sh with one operation, piped to the machine's sh: its events as they come, and how it ended.
    pub fn bootstrap(
        &self,
        target: &SshTarget,
        operation: &str,
        args: &[String],
        cancel: &Cancel,
        call: Call<'_>,
    ) -> Result<Done, Fail> {
        let Call {
            verbose,
            timeout,
            event,
            late,
        } = call;
        let mut command = worker_ssh_args(target, verbose).map_err(Fail::Other)?;
        let words: Vec<String> = std::iter::once(operation)
            .chain(args.iter().map(String::as_str))
            .map(quote)
            .collect();
        command.push(format!("sh -s -- {}", words.join(" ")));
        let mut forward = event.map(|event| {
            move |line: &str| {
                for one in events_in(line) {
                    event(&one);
                }
            }
        });
        let mut options = RunOptions::new(cancel.clone(), timeout);
        options.input = Some(SCRIPT.to_owned());
        options.line = forward
            .as_mut()
            .map(|forward| forward as &mut (dyn FnMut(&str) + Send));
        let ran = self.system.run(Program::Ssh, &command, options);
        if cancel.is_cancelled() {
            return Err(Fail::Aborted);
        }
        let events = events_in(&ran.stdout);
        let failed = events.iter().find(|one| one.failed());
        if ran.code != Some(0) || failed.is_some() {
            // The operation by its name only: its arguments carry the release's envelope and the workspace's grant.
            self.log.warn(
                "Worker SSH call ended badly",
                vec![
                    ("operation", json!(operation)),
                    ("target", json!(ssh_address_of(target))),
                    ("exit", json!(ran.code)),
                    (
                        "failed",
                        failed.map_or(Value::Null, |one| {
                            json!(
                                format!("{} {}", one.step(), one.str("code").unwrap_or("")).trim()
                            )
                        }),
                    ),
                    (
                        "message",
                        failed
                            .and_then(|one| one.str("message"))
                            .map_or(Value::Null, |message| json!(for_the_log(message, 3))),
                    ),
                    ("stderr", json!(for_the_log(&ran.stderr, 20))),
                ],
            );
        } else {
            self.log.info(
                "Worker SSH call done",
                vec![
                    ("operation", json!(operation)),
                    ("target", json!(ssh_address_of(target))),
                ],
            );
        }
        // Its deadline, before what SSH exits with when stopped (255, as for a connection that failed).
        if ran.timed_out
            && failed.is_none()
            && let Some(late) = late
        {
            return Err(late());
        }
        if ran.code == Some(255) && failed.is_none() {
            let last = last_words(&ran.stderr);
            if CHANGED.is_match(&ran.stderr) {
                return Err(Fail::said("HostKeyChanged", REACH, last));
            }
            if UNKNOWN.is_match(&ran.stderr) {
                return Err(Fail::Unknown(self.scan(target, cancel)?));
            }
            if DENIED.is_match(&ran.stderr) {
                return Err(Fail::said("AuthFailed", REACH, last));
            }
            return Err(Fail::said("Unreachable", REACH, last));
        }
        if let Some(failed) = failed {
            let step = step_of(failed.step()).unwrap_or(START);
            // Its words, or the line that puts it right, as LingerOff gives it.
            let why = failed
                .str("message")
                .or_else(|| failed.str("command"))
                .map(str::to_owned);
            return Err(Fail::said(
                failed.str("code").unwrap_or("Failed"),
                step,
                why,
            ));
        }
        Ok(Done { ran, events })
    }

    fn expand(&self, path: &str) -> PathBuf {
        match path.strip_prefix("~/") {
            Some(rest) => self.system.user_home().join(rest),
            None => PathBuf::from(path),
        }
    }

    /// What OpenSSH makes of the target: the host it reaches, its port, where it keeps known keys, its keys.
    fn resolve(&self, target: &SshTarget, cancel: &Cancel) -> Where {
        let mut args = vec!["-G".to_owned()];
        if let Some(file) = &target.config_file {
            args.extend(["-F".to_owned(), file.clone()]);
        }
        if let Some(port) = target.port {
            args.extend(["-p".to_owned(), port.to_string()]);
        }
        args.extend(["--".to_owned(), target.target.clone()]);
        let ran = self.system.run(
            Program::Ssh,
            &args,
            RunOptions::new(cancel.clone(), Duration::from_secs(10)),
        );
        let value = |key: &str| -> Vec<String> {
            ran.stdout
                .split('\n')
                .filter(|line| line.to_lowercase().starts_with(&format!("{key} ")))
                .map(|line| line[key.len() + 1..].trim().to_owned())
                .collect()
        };
        let known = value("userknownhostsfile")
            .into_iter()
            .next()
            .unwrap_or_else(|| "~/.ssh/known_hosts".to_owned());
        Where {
            host: value("hostname")
                .into_iter()
                .next()
                .unwrap_or_else(|| host_of(&target.target).to_owned()),
            port: value("port")
                .first()
                .and_then(|port| port.parse().ok())
                .unwrap_or(22),
            alias: value("hostkeyalias").into_iter().next(),
            known: self.expand(known.split_whitespace().next().unwrap_or("")),
            identities: value("identityfile")
                .iter()
                .map(|path| self.expand(path))
                .collect(),
        }
    }

    /// The machine's own key, read the first time for the person to compare.
    fn scan(&self, target: &SshTarget, cancel: &Cancel) -> Result<UnknownKey, Fail> {
        let at = self.resolve(target, cancel);
        let ran = self.system.run(
            Program::SshKeyscan,
            &[
                "-T".to_owned(),
                "10".to_owned(),
                "-p".to_owned(),
                at.port.to_string(),
                "-t".to_owned(),
                "ed25519,ecdsa,rsa".to_owned(),
                at.host.clone(),
            ],
            RunOptions::new(cancel.clone(), Duration::from_secs(20)),
        );
        let keys: Vec<Vec<&str>> = ran
            .stdout
            .split('\n')
            .map(|line| line.split_whitespace().collect::<Vec<_>>())
            .filter(|parts| parts.len() >= 3 && !parts[0].starts_with('#'))
            .collect();
        let key = keys
            .iter()
            .find(|parts| parts[1] == "ssh-ed25519")
            .or_else(|| keys.iter().find(|parts| parts[1].starts_with("ecdsa-")))
            .or_else(|| keys.first())
            .ok_or_else(|| Fail::stopped("KeyScanFailed", REACH))?;
        let name = at.alias.clone().unwrap_or_else(|| {
            if at.port == 22 {
                at.host.clone()
            } else {
                format!("[{}]:{}", at.host, at.port)
            }
        });
        Ok(UnknownKey {
            host: at.host,
            kind: if key[1] == "ssh-ed25519" {
                "ED25519"
            } else if key[1].starts_with("ecdsa-") {
                "ECDSA"
            } else {
                "RSA"
            }
            .to_owned(),
            fingerprint: fingerprint_of(key[2]),
            file: at.known.to_string_lossy().into_owned(),
            line: format!("{name} {} {}", key[1], key[2]),
        })
    }

    /// The public key the login used, to give the user Althar makes on a machine reached as root.
    pub fn accepted_key(
        &self,
        target: &SshTarget,
        stderr: &str,
        cancel: &Cancel,
    ) -> Result<String, Fail> {
        let fingerprint = logged_in_with(stderr);
        let at = self.resolve(target, cancel);
        let agent = self
            .system
            .run(
                Program::SshAdd,
                &["-L".to_owned()],
                RunOptions::new(cancel.clone(), Duration::from_secs(10)),
            )
            .stdout;
        let files = at.identities.iter().filter_map(|path| {
            let mut name = path.clone().into_os_string();
            name.push(".pub");
            self.system.read_file(Path::new(&name))
        });
        let texts: Vec<String> = std::iter::once(agent).chain(files).collect();
        let found = fingerprint.and_then(|fingerprint| {
            texts
                .iter()
                .flat_map(|text| text.split('\n'))
                .map(|line| line.split_whitespace().collect::<Vec<_>>())
                .filter(|parts| parts.len() >= 2 && KEY_TYPE.is_match(parts[0]))
                .find(|parts| fingerprint_of(parts[1]) == fingerprint)
                .map(|parts| format!("{} {}", parts[0], parts[1]))
        });
        found.ok_or_else(|| Fail::stopped("NoPublicKey", LOOK))
    }

    /// `ssh.sh` itself, for a sign-in, which carries it as the command so the connection's input stays open.
    pub fn script() -> &'static str {
        SCRIPT
    }
}
