//! A remote's host by the name the person's ssh config gives it (packages/runtime/src/kit/git/sshHosts.ts). An SSH
//! remote's host can be a name the person's ~/.ssh/config gives a real one: `git@github.com-work:owner/repo.git`, with `Host
//! github.com-work` and `HostName github.com`, the usual way to keep two accounts' keys apart. Git doesn't know the real
//! host; ssh does (`ssh -G`, which only reads the config and connects to nothing).
//!
//! ssh's answer is taken only where Althar doesn't know the host as written and does know the one ssh names: a config that
//! sends a known host elsewhere (`Host github.com` / `HostName ssh.github.com` for port 443, a company's mirror) leaves it
//! as written, where it is already found. The remote itself is never rewritten where it is kept or used: what this gives is
//! only where Althar looks its host up, and pushes and fetches go by the remote's name, through the alias and its key.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use althar_kit::machine::spawner::{Command, Spawner};
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, Shared};

use crate::address::past_who;
use crate::environment::{Environment, HOST_SSH};
use crate::js;
use crate::runner::Git;

/// How long `ssh -G` may take before its host is taken as written.
const SSH_CONFIG_TIMEOUT: Duration = Duration::from_secs(3);

/// As much as ssh may say of its config on either output, as Node reads of a command.
const MOST: usize = 1024 * 1024;

/// Each host's real name, as ssh's config gives it: asked once a launch.
#[derive(Default)]
pub(crate) struct SshHosts(Mutex<HashMap<String, Shared<BoxFuture<'static, String>>>>);

/// A host by its name, the hosts' own names for SSH on another port read as the host they are.
pub fn canonical_host(host: &str) -> String {
    let host = host.to_lowercase();
    match host.as_str() {
        "ssh.github.com" => "github.com".to_owned(),
        "altssh.gitlab.com" => "gitlab.com".to_owned(),
        _ => host,
    }
}

/// Whether a host's name is one ssh can be asked about: never one it would read as an option.
fn is_askable(host: &str) -> bool {
    !host.starts_with(['.', '-'])
        && !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// The host `ssh -G` says it would reach: `^hostname\s+(\S+)\s*$`, line by line, in any case; in lower case.
pub fn host_said(said: &str) -> Option<String> {
    js::lines(said).find_map(|line| {
        let after_word = js::after_any_case(line, "hostname")?;
        let named = js::trim_start(after_word);
        let (host, rest) = js::run(named, |c| !js::is_space(c));
        let whole = named.len() < after_word.len() && js::trim(js::line(rest)).is_empty();
        (whole && !host.is_empty()).then(|| host.to_lowercase())
    })
}

/// What ssh's config makes of a host's name: the name itself where it says nothing, or where ssh can't tell.
async fn ask_ssh(spawner: Arc<dyn Spawner>, environment: Environment, host: String) -> String {
    // Inside a Flatpak, the device's ssh, whose config is the person's (flatpak/host-ssh.sh).
    let command = match environment.get("FLATPAK_ID") {
        None => "ssh",
        Some(_) => HOST_SSH,
    };
    let mut env = environment.variables().clone();
    env.insert("LC_ALL".to_owned(), "C".to_owned());
    let started = spawner.start(Command {
        command: command.into(),
        args: vec!["-G".into(), host.as_str().into()],
        cwd: None,
        env: env
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect(),
        detached: false,
        input: None,
        max: 2 * MOST,
        first: true,
        network: false,
        base64: false,
    });
    let stopper = started.stopper();
    let Ok(ended) = tokio::time::timeout(SSH_CONFIG_TIMEOUT, started.ended()).await else {
        stopper.stop();
        return host;
    };
    let worked = ended.error.is_none()
        && ended.code == Some(0)
        && !ended.over
        && ended.stdout.len() <= MOST
        && ended.stderr.len() <= MOST;
    worked
        .then(|| host_said(&ended.stdout))
        .flatten()
        .unwrap_or(host)
}

/// A remote read for its host: what is before the host's name, the name, and what is after it.
struct Written<'a> {
    before: &'a str,
    host: &'a str,
    after: &'a str,
}

/// An SSH remote read for its host: `^(ssh|git\+ssh|ssh\+git):\/\/([^/]*@)?([^/:[\]]+)(.*)$`, in any case, or scp's form,
/// `^([^/@:\s]+@)?([^/@:\s]{2,}):(?!\/\/)(.*)$`.
fn read_ssh(url: &str) -> Option<Written<'_>> {
    let written = |at: usize, host: &str| {
        let after = url.get(at + host.len()..)?;
        (js::line(after) == after).then_some(())?;
        Some(Written {
            before: url.get(..at)?,
            host: url.get(at..at + host.len())?,
            after,
        })
    };
    let rest = ["ssh://", "git+ssh://", "ssh+git://"]
        .into_iter()
        .find_map(|scheme| js::after_any_case(url, scheme));
    if let Some(rest) = rest {
        let host = |start: &str| {
            let (host, _) = js::run(start, |c| !matches!(c, '/' | ':' | '[' | ']'));
            (!host.is_empty())
                .then(|| written(url.len() - start.len(), host))
                .flatten()
        };
        return past_who(rest).chain([rest]).find_map(host);
    }
    if url.contains("://") {
        return None;
    }
    let part = |c: char| !js::is_space(c) && !matches!(c, '/' | '@' | ':');
    let (who, after) = js::run(url, part);
    let start = match after.strip_prefix('@') {
        Some(rest) if !who.is_empty() => rest,
        _ => url,
    };
    let (host, after) = js::run(start, part);
    let path = after.strip_prefix(':')?;
    (js::length(host) >= 2 && !path.starts_with("//"))
        .then(|| written(url.len() - start.len(), host))
        .flatten()
}

impl Git {
    /// A host's real name, where ssh's config gives the one written another: `github.com` for `github.com-work`.
    pub async fn ssh_host_name(&self, host: &str) -> String {
        let name = host.to_lowercase();
        if !is_askable(&name) {
            return name;
        }
        let shared = &self.shared;
        let asked = shared
            .ssh_hosts
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(name.clone())
            .or_insert_with(|| {
                ask_ssh(shared.spawner.clone(), shared.environment.clone(), name)
                    .boxed()
                    .shared()
            })
            .clone();
        asked.await
    }

    /// A remote with its host as Althar knows it, for looking it up: as written where `knows` that host; else its hosts'
    /// own SSH name read as the host (`ssh.github.com`), or for an SSH remote the host ssh's config reaches (`github.com`
    /// for `github.com-work`), where `knows` that one. Anything else is as written.
    pub async fn reached_remote(&self, url: &str, knows: impl Fn(&str) -> bool) -> String {
        let Some(Written {
            before,
            host,
            after,
        }) = read_ssh(url)
        else {
            return url.to_owned();
        };
        let lower = host.to_lowercase();
        if knows(&lower) {
            return url.to_owned();
        }
        let as_named = |name: &str| format!("{before}{name}{after}");
        let own = canonical_host(host);
        if own != lower && knows(&own) {
            return as_named(&own);
        }
        let name = canonical_host(&self.ssh_host_name(host).await);
        if name != lower && knows(&name) {
            return as_named(&name);
        }
        url.to_owned()
    }
}
