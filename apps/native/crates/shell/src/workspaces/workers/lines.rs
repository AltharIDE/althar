//! The pure words and arguments of adding a worker, as `workerSetup.ts` has them: what of a program's words may go to the
//! log, how long a transfer may take, the arguments every worker SSH call has, and a worker's SSH address as the workspace
//! keeps it. Nothing here runs a program or touches a file.

use std::sync::LazyLock;
use std::time::Duration;

use althar_contract::transport::ssh::{SshTarget, quote, ssh_arguments};
use regex::Regex;

static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"althar-worker1\.[A-Za-z0-9._-]+").unwrap());
static LONG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9+/_-]{40,}={0,2}").unwrap());

/// How long a release's transfer to a worker may take, with unpacking and checking it: ten minutes, and as long as its
/// bytes take at 128 KiB/s, the slowest the worker's own downloads allow.
pub fn transfer_time(bytes: u64) -> Duration {
    Duration::from_millis(10 * 60_000 + bytes.div_ceil(131_072) * 1000)
}

/// What of a program's words may go to the log: never a one-time code, the workspace's grant or anything as long as a key
/// or a token (base64 of 40 characters or more), and its last lines only.
pub fn for_the_log(text: &str, lines: usize) -> String {
    let text = TOKEN.replace_all(text, "althar-worker1.…");
    let text = LONG.replace_all(&text, "…");
    let kept: Vec<&str> = text
        .split('\n')
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    let joined = kept[kept.len().saturating_sub(lines)..].join("\n");
    // The last 4,000 UTF-16 units.
    let units: Vec<u16> = joined.encode_utf16().collect();
    String::from_utf16_lossy(&units[units.len().saturating_sub(4_000)..])
}

/// The arguments every worker SSH call has: host keys checked, nothing forwarded, no terminal, no shared connection. It
/// refuses a target OpenSSH wouldn't be given, in the words the contract has for it.
pub fn worker_ssh_args(target: &SshTarget, verbose: bool) -> Result<Vec<String>, String> {
    ssh_arguments(target, None, None).map_err(|error| error.message)?;
    let mut args = vec!["-T".to_owned()];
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
    if let Some(file) = &target.config_file {
        args.extend(["-F".to_owned(), file.clone()]);
    }
    if let Some(port) = target.port {
        args.extend(["-p".to_owned(), port.to_string()]);
    }
    args.extend(["--".to_owned(), target.target.clone()]);
    Ok(args)
}

/// A worker's SSH address as the workspace keeps it, `user@host` or `user@host:port`.
pub fn ssh_address_of(target: &SshTarget) -> String {
    match target.port {
        None => target.target.clone(),
        Some(port) => format!("{}:{port}", target.target),
    }
}

/// An SSH address back into its target and port: a port is up to five digits after a last colon.
pub fn ssh_target_of(address: &str) -> SshTarget {
    let split = address.rfind(':').and_then(|at| {
        let digits = &address[at + 1..];
        ((1..=5).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| digits.parse::<u16>().ok())
            .flatten()
            .map(|port| (&address[..at], port))
    });
    match split {
        // Digits past a port's range stay in the target, a host SSH doesn't find: never another port's worker.
        Some((target, port)) => SshTarget {
            target: target.to_owned(),
            port: Some(port),
            ..SshTarget::default()
        },
        None => SshTarget {
            target: address.to_owned(),
            ..SshTarget::default()
        },
    }
}

/// The line a person runs in a terminal here to run `command` on the worker at this SSH address, with a terminal of its own
/// there (`-t`), as an agent's own sign-in needs: by its address, its port where it has one.
pub fn terminal_line(address: &str, command: &str) -> String {
    let target = ssh_target_of(address);
    let mut parts = vec!["ssh".to_owned(), "-t".to_owned()];
    if let Some(port) = target.port {
        parts.extend(["-p".to_owned(), port.to_string()]);
    }
    parts.push(target.target);
    parts.push(quote(command));
    parts.join(" ")
}

/// The last `units` UTF-16 units of text: JavaScript's `slice(-n)`.
pub fn last_units(text: &str, units: usize) -> String {
    let all: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&all[all.len().saturating_sub(units)..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_past_its_range_stays_in_the_address_never_let_go_for_another() {
        assert_eq!(ssh_target_of("build@box:2222").port, Some(2222));
        let past = ssh_target_of("build@box:70000");
        assert_eq!((past.target.as_str(), past.port), ("build@box:70000", None));
    }
}
