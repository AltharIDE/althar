//! Whether another process has a conversation brought in from Claude Code or Codex open now (packages/runtime/src/workspace/
//! elsewhere/open.ts; DEV-264; docs/decisions/folders-and-runs.md, "Bringing in other tools' work"). One still open in a
//! terminal, or in another app, carries on there too, and the two would split, so a send to it waits, saying which tool has
//! it. Each sign is only read: nothing of the tool's is taken, written or stopped, not even its lock for a moment.
//!
//! - Claude Code's records: `sessions/<pid>.json` in its home, `{ pid, sessionId, … }`, for each process with a session
//!   open. One that crashed leaves its record, so a record counts only while that pid is a process of Claude Code's.
//! - Codex's writer lock: `thread-writer-locks/<thread>.lock` in its home, an empty file whoever writes a thread holds a lock
//!   on, left behind once it lets go. Who holds it is read from the kernel's own list on Linux (`/proc/locks`, by the file's
//!   inode) and with `lsof` on macOS. Windows can't say without taking it, so it isn't read there.
//! - Either's arguments: a process of the tool's that names the id, as `claude --resume <id>` and `codex resume <id>` do,
//!   listed with `ps`, or PowerShell on Windows.
//!
//! Command lines can hold tokens: they are read here, never kept or logged. Where nothing can be read nothing is open: Althar
//! can't tell, and the send goes.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::time::Duration;

use althar_agents::system::System;
use althar_kit::js::patterns;
use althar_kit::machine::spawner::{Command, Ended, Spawner};
use althar_record::json::Json;
use althar_rt_store::tools::brought::{BROUGHT_TOOLS, OpenBy, brought_tool};

use super::conversations::Agent;
use super::places::Places;
use super::reading::{entries_in, record};

patterns! {
    LISTED = new(r"^\s*(\d+)\s+(.*)$");
    WORDS = new(r#""([^"]*)"|'([^']*)'|(\S+)"#);
    EXTENSION = new(r"\.(exe|cmd|bat|ps1|js|mjs|cjs)$");
    RECORD = new(r"^\d+\.json$");
    LOCKED = new(r"\s[0-9a-f]+:[0-9a-f]+:(\d+)\s");
}

/// A process, by its number and its command line, whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub args: String,
}

/// A conversation brought in: whose it is, and the agent's own id for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub agent: Agent,
    pub id: String,
}

/// The longest a listing is waited for: past it nothing is known, and the send goes.
const LISTING: Duration = Duration::from_secs(5);

/// What runs a tool's script, whose own name says nothing of whose it is.
const RUNTIMES: [&str; 4] = ["node", "nodejs", "bun", "deno"];

/// Processes from `pid args…` lines, as `ps -A -o pid=,args=` and PowerShell print them.
pub fn processes_of(listing: &str) -> Vec<Process> {
    let of_line = |line: &str| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let [_, pid, args] = LISTED.exec::<3>(line)?;
        Some(Process {
            pid: pid?.parse().ok()?,
            args: args.unwrap_or_default().to_owned(),
        })
    };
    listing.split('\n').filter_map(of_line).collect()
}

/// A command line's words, a quoted one whole and unquoted, as both a shell and Windows split them closely enough here.
fn words_of(args: &str) -> Vec<String> {
    let mut words = Vec::new();
    WORDS.replace_each::<4>(args, |[_, double, single, bare]| {
        words.push(double.or(single).or(bare).unwrap_or_default().to_owned());
        String::new()
    });
    words
}

/// A program's name from its path, either separator, without the extension Windows or a script gives it.
fn name_of(word: &str) -> String {
    let name = word.rsplit(['\\', '/']).next().unwrap_or_default();
    EXTENSION.without_first(&name.to_lowercase())
}

/// Whose process this is, by what it runs: its program or, for one run by Node or another runtime, its script.
pub fn tool_of(args: &str) -> Option<Agent> {
    let words = words_of(args);
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    let is_script = RUNTIMES.contains(&name_of(word(0)).as_str());
    let runs = word(usize::from(is_script));
    let (name, path) = (name_of(runs), runs.replace('\\', "/").to_lowercase());
    let tool = BROUGHT_TOOLS
        .iter()
        .find(|one| one.programs.contains(&name.as_str()) || path.contains(one.script));
    Agent::from_word(tool?.tool)
}

/// Whether a process of the agent's names the id in its arguments: as a word of its own, or after `=` (`--resume=<id>`).
pub fn names_in(process: &Process, agent: Agent, id: &str) -> bool {
    let named = |word: &String| {
        word == id || (word.strip_suffix(id)).is_some_and(|before| before.ends_with('='))
    };
    tool_of(&process.args) == Some(agent) && words_of(&process.args).iter().any(named)
}

/// How a command that lists something ended; none where it couldn't run, said too much, or took too long.
async fn printed(spawner: &dyn Spawner, program: &str, args: &[&str], max: usize) -> Option<Ended> {
    let mut command = Command::new(program)
        .args(args.iter().copied())
        .with_env_of_this_process();
    command.max = max;
    command.first = true;
    let started = spawner.start(command);
    let ended = tokio::time::timeout(LISTING, started.ended()).await.ok()?;
    (ended.error.is_none() && !ended.over).then_some(ended)
}

/// Every process here with its command line; none where they can't be listed.
async fn list_processes(spawner: &dyn Spawner, system: System) -> Option<Vec<Process>> {
    const MOST: usize = 64 * 1024 * 1024;
    let said = if system == System::Windows {
        let lists = "Get-CimInstance Win32_Process | ForEach-Object { '{0} {1}' -f $_.ProcessId, $_.CommandLine }";
        let args = ["-NoProfile", "-NonInteractive", "-Command", lists];
        printed(spawner, "powershell", &args, MOST).await
    } else {
        let args = ["-A", "-ww", "-o", "pid=,args="];
        printed(spawner, "ps", &args, MOST).await
    };
    let said = said.filter(|ended| ended.code == Some(0))?;
    Some(processes_of(&said.stdout))
}

/// The sessions Claude Code's records say processes have open, by session: each with the pids that say so.
fn claude_records(claude: &Path) -> HashMap<String, Vec<Json>> {
    let mut open: HashMap<String, Vec<Json>> = HashMap::new();
    for entry in entries_in(&claude.join("sessions")) {
        if !RECORD.test(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let said = std::fs::read_to_string(entry.path());
        let said = said.ok().and_then(|said| Json::parse(&said).ok());
        let Some(said) = record(said.as_ref()) else {
            continue;
        };
        let named = (said.get("pid"), said.get("sessionId"));
        if let (Some(pid @ Json::Number(_)), Some(Json::Text(session))) = named {
            open.entry(session.clone()).or_default().push(pid.clone());
        }
    }
    open
}

/// The inodes something holds a lock on, from `/proc/locks`' lines (`1: FLOCK  ADVISORY  WRITE 2977689 00:24:68426857 0 EOF`),
/// by inode alone: the device it names isn't the one a file is said to be on, on btrfs. One waiting for a lock
/// (`1: -> FLOCK …`) doesn't hold it.
pub fn locked_inodes(locks: &str) -> BTreeSet<u64> {
    let lines = locks.split('\n').filter(|line| !line.contains("->"));
    let inode = |line: &str| {
        let [_, inode] = LOCKED.exec::<2>(line)?;
        inode?.parse().ok()
    };
    lines.filter_map(inode).collect()
}

/// Which file it is on its disk; none where it isn't there, or on Windows, which isn't asked.
#[cfg(unix)]
fn inode_of(file: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(file).ok().map(|found| found.ino())
}

#[cfg(not(unix))]
fn inode_of(_: &Path) -> Option<u64> {
    None
}

/// Whether a process holds Codex's writer lock for a conversation: not where there is no lock file, or where the system
/// can't say.
async fn codex_lock_held(spawner: &dyn Spawner, codex: &Path, id: &str, system: System) -> bool {
    let file = codex.join("thread-writer-locks").join(format!("{id}.lock"));
    match system {
        System::Linux => {
            let held = tokio::task::spawn_blocking(move || {
                let inode = inode_of(&file)?;
                let locks = std::fs::read_to_string("/proc/locks").ok()?;
                Some(locked_inodes(&locks).contains(&inode))
            });
            held.await.ok().flatten().unwrap_or(false)
        }
        System::MacOs => {
            let at = file.to_string_lossy().into_owned();
            let there = tokio::task::spawn_blocking(move || file.exists());
            if !there.await.unwrap_or(false) {
                return false;
            }
            // It exits 1 where nothing has it open: a pid printed is one that has.
            let ended = printed(spawner, "lsof", &["-t", "--", &at], 64 * 1024).await;
            let is_pid = |line: &str| !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit());
            ended.is_some_and(|ended| ended.stdout.lines().any(is_pid))
        }
        _ => false,
    }
}

/// The tool that has one of the conversations open in another process now, the first found; none where none does, or where
/// that can't be told.
pub async fn open_elsewhere(
    spawner: &dyn Spawner,
    conversations: &[Kept],
    places: &Places,
    system: System,
) -> Option<Agent> {
    if conversations.is_empty() {
        return None;
    }
    let processes = list_processes(spawner, system).await;
    open_among(spawner, conversations, places, system, processes).await
}

/// The same, among processes listed already.
pub async fn open_among(
    spawner: &dyn Spawner,
    conversations: &[Kept],
    places: &Places,
    system: System,
    processes: Option<Vec<Process>>,
) -> Option<Agent> {
    let open_by = |agent: Agent| brought_tool(agent.as_str()).map(|tool| tool.open);
    let processes = processes.unwrap_or_default();
    let by_records = |one: &Kept| open_by(one.agent) == Some(OpenBy::Records);
    let records = if conversations.iter().any(by_records) {
        let claude = places.claude.clone();
        let read = tokio::task::spawn_blocking(move || claude_records(&claude));
        read.await.unwrap_or_default()
    } else {
        HashMap::new()
    };
    let runs = |pid: &Json, agent: Agent| {
        let mut all = processes.iter();
        let process = all.find(|one| Json::Number(f64::from(one.pid)) == *pid);
        process.is_some_and(|one| tool_of(&one.args) == Some(agent))
    };
    for Kept { agent, id } in conversations {
        if processes.iter().any(|one| names_in(one, *agent, id)) {
            return Some(*agent);
        }
        let is_open = match open_by(*agent) {
            Some(OpenBy::Records) => {
                let pids = records.get(id).map(Vec::as_slice).unwrap_or_default();
                pids.iter().any(|pid| runs(pid, *agent))
            }
            Some(OpenBy::Lock) => codex_lock_held(spawner, &places.codex, id, system).await,
            None => false,
        };
        if is_open {
            return Some(*agent);
        }
    }
    None
}
