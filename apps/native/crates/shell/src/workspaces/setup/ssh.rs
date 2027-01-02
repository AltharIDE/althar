//! Reaching a server with OpenSSH, as `setup.ts` does: the arguments every program is given (strict host keys, no
//! forwarding, no multiplexing), what OpenSSH makes of the target (`ssh -G`), the server's own key read the first time for
//! the person to compare, the public key a login used, which the user Althar makes is given, and the server's own `ssh.sh`
//! run over it, an operation at a time.
//!
//! These are steps of a run ([`Run`]): they take its cancel and say what they ran as it does.

use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use althar_client::elsewhere::model::SetupTarget;
use althar_contract::transport::ssh::{SshTarget, ssh_arguments};
use regex::Regex;

use super::drive::Run;
use super::steps::{
    Event, Fail, Step, UnknownKey, events_in, fingerprint_of, host_of, last_words, logged_in_with,
    quote,
};
use super::system::Program;
use crate::workspaces::run::{Ran, RunOptions};

/// `ssh.sh`, piped to the server's sh: a workspace's setup and a worker's (`workers::over`) both run it.
pub(crate) const SCRIPT: &str = include_str!("../../../../../../host/bootstrap/ssh.sh");

pub(crate) static CHANGED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)HOST IDENTIFICATION HAS CHANGED").unwrap());
pub(crate) static UNKNOWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)Host key verification failed|No .*host key is known").unwrap()
});
pub(crate) static DENIED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)Permission denied|Authentication failed|no supported authentication methods")
        .unwrap()
});
pub(crate) static KEY_TYPE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(ssh-ed25519|ssh-rsa|ecdsa-sha2-nistp(256|384|521))$").unwrap());

/// What OpenSSH makes of the target: the host it reaches, its port, where it keeps known keys.
pub struct Where {
    pub host: String,
    pub port: u32,
    pub alias: Option<String>,
    pub known: String,
    pub identities: Vec<String>,
}

/// What OpenSSH is given to reach the target: its config file and port, in the option each program names them by.
fn options_of(target: &SshTarget, port_option: &str) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(file) = &target.config_file {
        args.extend(["-F".to_owned(), file.clone()]);
    }
    if let Some(port) = target.port {
        args.extend([port_option.to_owned(), port.to_string()]);
    }
    args
}

/// The arguments of `ssh` to the target, ending where the remote command goes.
pub fn ssh_args(target: &SshTarget, verbose: bool) -> Step<Vec<String>> {
    remote_args(target, verbose).map_err(Fail::Other)
}

/// The arguments of `ssh` to a computer, ending where the remote command goes: it asks nothing, trusts no new key and
/// forwards nothing. A target OpenSSH wouldn't be given is refused, in the contract's words.
pub(in crate::workspaces) fn remote_args(
    target: &SshTarget,
    verbose: bool,
) -> Result<Vec<String>, String> {
    ssh_arguments(target, None, None).map_err(|error| error.message)?;
    let mut args: Vec<String> = ["-T"].map(str::to_owned).into();
    if verbose {
        args.push("-v".to_owned());
    }
    args.extend(
        [
            "-oBatchMode=yes",
            "-oStrictHostKeyChecking=yes",
            "-oForwardAgent=no",
            "-oClearAllForwardings=yes",
            "-oControlMaster=no",
            "-oControlPath=none",
            "-oConnectTimeout=20",
            "-oServerAliveInterval=15",
            "-oServerAliveCountMax=3",
            "-oRequestTTY=no",
        ]
        .map(str::to_owned),
    );
    args.extend(options_of(target, "-p"));
    args.extend(["--".to_owned(), target.target.clone()]);
    Ok(args)
}

/// The arguments of `sftp` sending a file by a batch on its stdin.
pub fn sftp_args(target: &SshTarget) -> Vec<String> {
    let mut args: Vec<String> = [
        "-b",
        "-",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oConnectTimeout=20",
    ]
    .map(str::to_owned)
    .into();
    args.extend(options_of(target, "-P"));
    args.push(target.target.clone());
    args
}

/// A path as OpenSSH writes it: `~/` is the person's home.
fn expand(path: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => {
            let home = std::env::home_dir().unwrap_or_default();
            home.join(rest).to_string_lossy().into_owned()
        }
        None => path.to_owned(),
    }
}

/// What a `ssh -G` line said for a key, each one's value.
fn said(stdout: &str, key: &str) -> Vec<String> {
    stdout
        .split('\n')
        .filter(|line| line.to_lowercase().starts_with(&format!("{key} ")))
        .map(|line| line[key.len() + 1..].trim().to_owned())
        .collect()
}

fn parts_of(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

impl Run {
    /// The SSH target, where the setup is a server's: the steps only a server has never run for a distro.
    pub(super) fn ssh_target(&self) -> Step<SshTarget> {
        let setup = self.setup();
        match setup.target {
            SetupTarget::Ssh(target) => Ok(target),
            SetupTarget::Wsl(_) => Err(Fail::stopped("InvalidRequest", setup.at)),
        }
    }

    /// ssh.sh, piped to the server's sh, with one operation: its events as they come, and how it ended.
    pub(super) fn ssh_bootstrap(
        &self,
        target: &SshTarget,
        operation: &str,
        args: &[String],
        verbose: bool,
        timeout: Duration,
        event: Option<&mut (dyn FnMut(&Event) + Send)>,
    ) -> Step<(Ran, Vec<Event>)> {
        let mut forward = event.map(|event| {
            move |line: &str| {
                for one in events_in(line) {
                    event(&one);
                }
            }
        });
        let mut command = ssh_args(target, verbose)?;
        let words: Vec<String> = std::iter::once(operation)
            .chain(args.iter().map(String::as_str))
            .map(quote)
            .collect();
        command.push(format!("sh -s -- {}", words.join(" ")));
        let mut options = RunOptions::new(self.cancel.clone(), timeout);
        options.input = Some(SCRIPT.to_owned());
        options.line = forward
            .as_mut()
            .map(|forward| forward as &mut (dyn FnMut(&str) + Send));
        let ran = self.system().run(Program::Ssh, &command, options);
        self.check_cancel()?;
        let events = events_in(&ran.stdout);
        // OpenSSH's own failure, before or under the script.
        if ran.code == Some(255) && !events.iter().any(Event::failed) {
            if let Some(words) = last_words(&ran.stderr) {
                self.say(words);
            }
            if CHANGED.is_match(&ran.stderr) {
                return Err(Fail::stopped("HostKeyChanged", 0));
            }
            if UNKNOWN.is_match(&ran.stderr) {
                return Err(Fail::Unknown(self.scan(target)?));
            }
            if DENIED.is_match(&ran.stderr) {
                return Err(Fail::stopped("AuthFailed", 0));
            }
            if !events.is_empty() || self.dropped_before() {
                return Err(Fail::Dropped);
            }
            return Err(Fail::stopped("Unreachable", 0));
        }
        Ok((ran, events))
    }

    /// A file put on the server over sftp, by a batch on its stdin.
    pub(super) fn sftp_put(&self, target: &SshTarget, file: &str, to: &str) -> Ran {
        let mut options = RunOptions::new(self.cancel.clone(), Duration::from_secs(15 * 60));
        options.input = Some(format!("put \"{file}\" \"{to}\"\n"));
        self.system()
            .run(Program::Sftp, &sftp_args(target), options)
    }

    /// What OpenSSH makes of the target.
    fn resolve(&self, target: &SshTarget) -> Where {
        let mut args = vec!["-G".to_owned()];
        args.extend(options_of(target, "-p"));
        args.extend(["--".to_owned(), target.target.clone()]);
        let ran = self.system().run(
            Program::Ssh,
            &args,
            RunOptions::new(self.cancel.clone(), Duration::from_secs(10)),
        );
        let first = |key: &str| said(&ran.stdout, key).into_iter().next();
        Where {
            host: first("hostname").unwrap_or_else(|| host_of(&target.target).to_owned()),
            port: first("port")
                .and_then(|port| port.parse().ok())
                .unwrap_or(22),
            alias: first("hostkeyalias"),
            known: expand(
                first("userknownhostsfile")
                    .as_deref()
                    .unwrap_or("~/.ssh/known_hosts")
                    .split_whitespace()
                    .next()
                    .unwrap_or(""),
            ),
            identities: said(&ran.stdout, "identityfile")
                .iter()
                .map(|path| expand(path))
                .collect(),
        }
    }

    /// The server's own key, read the first time, for the person to compare.
    fn scan(&self, target: &SshTarget) -> Step<UnknownKey> {
        let at = self.resolve(target);
        let args = [
            "-T",
            "10",
            "-p",
            &at.port.to_string(),
            "-t",
            "ed25519,ecdsa,rsa",
            &at.host,
        ]
        .map(str::to_owned);
        let ran = self.system().run(
            Program::SshKeyscan,
            &args,
            RunOptions::new(self.cancel.clone(), Duration::from_secs(20)),
        );
        let lines: Vec<String> = ran.stdout.split('\n').map(str::to_owned).collect();
        let keys: Vec<Vec<&str>> = lines
            .iter()
            .map(|line| parts_of(line))
            .filter(|parts| parts.len() >= 3 && !parts[0].starts_with('#'))
            .collect();
        let key = keys
            .iter()
            .find(|parts| parts[1] == "ssh-ed25519")
            .or_else(|| keys.iter().find(|parts| parts[1].starts_with("ecdsa-")))
            .or_else(|| keys.first())
            .ok_or_else(|| Fail::stopped("KeyScanFailed", 0))?;
        let name = at.alias.clone().unwrap_or_else(|| {
            if at.port == 22 {
                at.host.clone()
            } else {
                format!("[{}]:{}", at.host, at.port)
            }
        });
        Ok(UnknownKey {
            host: at.host.clone(),
            kind: if key[1] == "ssh-ed25519" {
                "ED25519"
            } else if key[1].starts_with("ecdsa-") {
                "ECDSA"
            } else {
                "RSA"
            }
            .to_owned(),
            fingerprint: fingerprint_of(key[2]),
            file: at.known.clone(),
            line: format!("{name} {} {}", key[1], key[2]),
        })
    }

    /// The public key the server took, from what OpenSSH said: the one to give the user Althar makes.
    pub(super) fn accepted_key(&self, stderr: &str) -> Step<String> {
        let fingerprint = logged_in_with(stderr);
        let at = self.resolve(&self.ssh_target()?);
        let agent = self.system().run(
            Program::SshAdd,
            &["-L".to_owned()],
            RunOptions::new(self.cancel.clone(), Duration::from_secs(10)),
        );
        let mut texts = vec![agent.stdout];
        for path in &at.identities {
            texts.push(
                self.system()
                    .read_file(Path::new(&format!("{path}.pub")))
                    .unwrap_or_default(),
            );
        }
        let lines: Vec<String> = texts
            .iter()
            .flat_map(|text| text.split('\n').map(str::to_owned))
            .collect();
        let keys: Vec<Vec<&str>> = lines
            .iter()
            .map(|line| parts_of(line))
            .filter(|parts| parts.len() >= 2 && KEY_TYPE.is_match(parts[0]))
            .collect();
        // Only the key that logged in: any other may be one this computer can't log in with as althar.
        let key = fingerprint.as_ref().and_then(|fingerprint| {
            keys.iter()
                .find(|parts| &fingerprint_of(parts[1]) == fingerprint)
        });
        match key {
            Some(key) => Ok(format!("{} {}", key[0], key[1])),
            None => Err(Fail::stopped("NoPublicKey", 1)),
        }
    }

    /// Logged in as root: the workspace gets a user of its own, althar, with this computer's key, and is reached as it.
    pub(super) fn make_user(&self, stderr: &str) -> Step<()> {
        let key = self.accepted_key(stderr)?;
        self.say(althar_words::words().main.app.setup.make_user);
        let target = self.ssh_target()?;
        let (_, events) = self.ssh_bootstrap(
            &target,
            "root-login",
            &[key],
            false,
            Duration::from_secs(60),
            None,
        )?;
        if let Some(failed) = events.iter().find(|one| one.failed()) {
            return Err(Fail::stopped(
                failed.str("code").unwrap_or("AccountCreationFailed"),
                1,
            ));
        }
        if !events
            .iter()
            .any(|one| one.is("setup", "done") && one.str("login") == Some("althar"))
        {
            return Err(Fail::stopped("AccountCreationFailed", 1));
        }
        let own = SshTarget {
            target: format!("althar@{}", host_of(&target.target)),
            ..target
        };
        let name = own.target.clone();
        self.set(|setup| {
            setup.target = SetupTarget::Ssh(own);
            setup.made_user = true;
        });
        self.say(format!(
            "$ ssh {name}  {}",
            althar_words::words().main.app.setup.as_althar
        ));
        Ok(())
    }
}
