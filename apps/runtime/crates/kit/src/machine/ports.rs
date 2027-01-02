//! Where something an agent left running answers, found from the machine, not from what it printed (kit/machine/ports.ts;
//! ADR-022): the TCP ports its processes listen on. A server that writes to a log file, holds its output back, starts slowly
//! or prints an address that isn't its own still has a port. Read with `lsof` (macOS and Linux), `ss` (Linux without it) or
//! `netstat` (Windows), and the processes' tree from `reader`. A program that isn't there says nothing: not having one is no
//! reason to stop.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use super::reader::{Listing, list_processes};
use super::spawner::{Command, Ended, Spawner};
use super::stopping::Seen;
use super::tree::{parents_of, tree_of};

/// A port a process listens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listener {
    pub pid: u32,
    pub port: u16,
}

/// How long a listing is given, and how much of it is read.
const LISTS_WITHIN: Duration = Duration::from_secs(10);
const MOST: usize = 8 * 1024 * 1024;

/// An address and the port it ends in; none where it ends in none.
fn split(address: &str) -> Option<(&str, u16)> {
    let (host, port) = address.trim().rsplit_once(':')?;
    let digits = !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| port.parse().ok().map(|port| (host, port)))?
}

/// An address on this machine, or open to all of it: not one on a network interface, which a browser here has no use for.
fn is_reachable_here(host: &str) -> bool {
    let loopback = |rest: &str| {
        let parts: Vec<&str> = rest.split('.').collect();
        let number = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        parts.len() == 3 && parts.iter().all(number)
    };
    let bare = host.strip_prefix('[').unwrap_or(host);
    let bare = bare.strip_suffix(']').unwrap_or(bare);
    matches!(host, "*" | "0.0.0.0" | "localhost")
        || matches!(bare, "::" | "::1")
        || host.strip_prefix("127.").is_some_and(loopback)
}

fn port_here(address: &str) -> Option<u16> {
    split(address)
        .filter(|(host, _)| is_reachable_here(host))
        .map(|(_, port)| port)
}

/// `lsof -nP -iTCP -sTCP:LISTEN -F pn`'s lines: a `p` line for a process, then an `n` line for each address it listens on.
pub fn listeners_of_lsof(output: &str) -> Vec<Listener> {
    let mut found = Vec::new();
    let mut of = None;
    for line in output.lines() {
        if let Some(pid) = line.strip_prefix('p') {
            of = pid.trim().parse().ok();
        } else if let (Some(address), Some(pid)) = (line.strip_prefix('n'), of) {
            found.extend(port_here(address).map(|port| Listener { pid, port }));
        }
    }
    found
}

/// `ss -H -ltnp`'s lines: `LISTEN 0 511 127.0.0.1:5173 0.0.0.0:* users:(("node",pid=4242,fd=19))`.
pub fn listeners_of_ss(output: &str) -> Vec<Listener> {
    let mut found = Vec::new();
    for line in output.lines() {
        let columns: Vec<&str> = line.split_whitespace().collect();
        let address = columns.get(3).copied().unwrap_or_default();
        let (Some(&"LISTEN"), Some(port)) = (columns.first(), port_here(address)) else {
            continue;
        };
        for said in line.split("pid=").skip(1) {
            let digits = said
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(said.len());
            let pid = said.get(..digits).and_then(|pid| pid.parse().ok());
            found.extend(pid.map(|pid| Listener { pid, port }));
        }
    }
    found
}

/// `netstat -ano -p tcp`'s lines on Windows: `TCP  0.0.0.0:5173  0.0.0.0:0  LISTENING  4242`.
pub fn listeners_of_netstat(output: &str) -> Vec<Listener> {
    let of_line = |line: &str| {
        let columns: Vec<&str> = line.split_whitespace().collect();
        let is = |at: usize, word: &str| {
            columns
                .get(at)
                .is_some_and(|said| said.eq_ignore_ascii_case(word))
        };
        if !is(0, "TCP") || !is(3, "LISTENING") {
            return None;
        }
        Some(Listener {
            pid: columns.get(4)?.parse().ok()?,
            port: port_here(columns.get(1)?)?,
        })
    };
    output.lines().filter_map(of_line).collect()
}

/// How a command that lists something ended; none where it takes too long.
async fn lists(spawner: &dyn Spawner, program: &str, args: &[&str]) -> Option<Ended> {
    let mut command = Command::new(program)
        .args(args.iter().copied())
        .with_env_of_this_process();
    command.max = MOST;
    let time = || tokio::time::sleep(LISTS_WITHIN);
    spawner.start(command).ended_within(time).await
}

/// What a command printed; none where it can't be run or fails with nothing printed.
async fn printed(spawner: &dyn Spawner, program: &str, args: &[&str]) -> Option<String> {
    let ended = lists(spawner, program, args).await?;
    // `lsof` exits 1 where it couldn't find or read some of it.
    let said = match ended.code {
        Some(0) => true,
        Some(_) => !ended.stdout.is_empty(),
        None => false,
    };
    (ended.error.is_none() && !ended.over && said).then_some(ended.stdout)
}

async fn listeners(spawner: &dyn Spawner) -> Vec<Listener> {
    if cfg!(windows) {
        let said = printed(spawner, "netstat", &["-ano", "-p", "tcp"]).await;
        return listeners_of_netstat(&said.unwrap_or_default());
    }
    let lsof = ["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pn"];
    if let Some(said) = printed(spawner, "lsof", &lsof).await {
        return listeners_of_lsof(&said);
    }
    let said = printed(spawner, "ss", &["-H", "-ltnp"]).await;
    listeners_of_ss(&said.unwrap_or_default())
}

/// Every process, read on a thread that may wait.
async fn listing() -> Option<Listing> {
    let listed = tokio::task::spawn_blocking(list_processes);
    listed.await.ok().flatten()
}

/// Every process and its parent.
async fn parents() -> BTreeMap<u32, u32> {
    listing().await.as_ref().map(parents_of).unwrap_or_default()
}

/// The processes that hold a file open: the one a background command's output goes to is held by its shell. None where
/// `lsof` can't say, as on Windows or a computer without it.
pub async fn holding(spawner: &dyn Spawner, path: &str) -> Option<Vec<u32>> {
    if cfg!(windows) {
        return None;
    }
    let ended = lists(spawner, "lsof", &["-t", "--", path]).await?;
    // It exits 1 where nothing holds the file, and where there is none to look at.
    let said = ended.error.is_none() && !ended.over && matches!(ended.code, Some(0 | 1));
    let pids: Vec<u32> = (ended.stdout.lines())
        .filter_map(|line| line.trim().parse().ok())
        .collect();
    let at = std::path::PathBuf::from(path);
    let there = tokio::task::spawn_blocking(move || at.exists());
    let known = !pids.is_empty() || there.await.unwrap_or(false);
    (said && known).then_some(pids)
}

/// The ports the processes in the trees of `roots` listen on, in the order the machine lists them.
pub async fn ports_below(spawner: &dyn Spawner, roots: &[u32]) -> Vec<u16> {
    if roots.is_empty() {
        return Vec::new();
    }
    // The two listings don't depend on each other, and every agent turn waits on them: read side by side.
    let (parents, listening) = tokio::join!(parents(), listeners(spawner));
    let tree = tree_of(&parents, roots);
    let mut ports = Vec::new();
    for Listener { pid, port } in listening {
        if tree.contains(&pid) && !ports.contains(&port) {
            ports.push(port);
        }
    }
    ports
}

/// What a background command runs as, while it runs (`treeOfCommand`, kit/machine/stopping.ts): the processes holding the
/// file its output goes to, with everything they started. Only what `agent` started, never the agent itself, which reads that
/// file too, nor Althar. Empty where nothing else holds it, as the command has gone; none where that can't be told, as there
/// is no such file (Codex), or something the agent didn't start holds it.
pub async fn tree_of_command(
    spawner: &dyn Spawner,
    output_path: Option<&str>,
    agent: Option<u32>,
) -> Option<Vec<Seen>> {
    let mut held = holding(spawner, output_path?).await?;
    let own = std::process::id();
    held.retain(|&pid| Some(pid) != agent && pid != own);
    if held.is_empty() {
        return Some(Vec::new());
    }
    let listing = listing().await?;
    let parents = parents_of(&listing);
    let below = tree_of(&parents, &[agent.unwrap_or(own)]);
    held.retain(|pid| below.contains(pid));
    let tree = tree_of(&parents, &held).into_iter();
    let tree: Vec<Seen> = tree.map(|pid| Seen::in_listing(&listing, pid)).collect();
    (!tree.is_empty()).then_some(tree)
}

/// What a command's port is told by (`port_for`).
#[derive(Clone, Debug, Default)]
pub struct Found {
    /// The ports in the tree it can be told apart in.
    pub ports: Vec<u16>,
    /// Those another command answers on.
    pub claimed: BTreeSet<u16>,
    /// The tree is its own: the processes holding its output file. Else it is the agent's whole tree, which every other command
    /// shares.
    pub own: bool,
    /// What listened before it started.
    pub known: BTreeSet<u16>,
    /// How many other commands are left without an address.
    pub rivals: usize,
}

/// The port one is found to listen on: the first of its own tree not claimed; in the agent's whole tree, only the one new port
/// where no other command is left without an address, as a second could as well be the one that listens.
pub fn port_for(found: &Found) -> Option<u16> {
    let mut free = (found.ports.iter().copied()).filter(|port| !found.claimed.contains(port));
    if found.own {
        return free.next();
    }
    let mut fresh = free.filter(|port| !found.known.contains(port));
    match (fresh.next(), fresh.next()) {
        (Some(only), None) if found.rivals == 0 => Some(only),
        _ => None,
    }
}

/// Where a server on `port` answers, as a browser opens it.
pub fn local_address(port: u16) -> String {
    format!("http://localhost:{port}/")
}
