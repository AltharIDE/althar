//! What is said of what comes in from another tool: a task's title and what its lead is told of its folder, a conversation's
//! messages as its thread has them, and the lines that say where each came from.

use althar_domain::OtherTool;
use althar_kit::js::{length, patterns, slice_to, trim, trim_end};
use althar_rt_place::elsewhere::conversations::{Agent, Message, Role};
use althar_rt_place::elsewhere::look::FoundWorktree;
use althar_rt_place::elsewhere::places::{slashed, tool_name};

patterns! {
    DASHES = new(r"[-_]+");
}

/// A message longer than this comes in cut, with a line saying so: a reply that long is mostly what a tool printed.
const LONGEST: usize = 8_000;

/// The longest title.
const TITLE: usize = 120;

/// How a conversation's messages come in: one reply of the agent's for each turn, however many messages it said it in, each
/// cut short.
pub fn compacted(messages: Vec<Message>) -> Vec<Message> {
    let mut joined: Vec<Message> = Vec::new();
    for message in messages {
        match joined.last_mut() {
            Some(last) if last.role == Role::Agent && message.role == Role::Agent => {
                last.text = format!("{}\n\n{}", last.text, message.text);
            }
            _ => joined.push(message),
        }
    }
    for message in &mut joined {
        let long = length(&message.text);
        if long > LONGEST {
            let cut = slice_to(&message.text, LONGEST);
            let more = long - LONGEST;
            message.text = format!("{}\n\n[… {more} more characters left out]", trim_end(&cut));
        }
    }
    joined
}

pub fn agent_name(agent: Agent) -> &'static str {
    tool_name(match agent {
        Agent::ClaudeCode => OtherTool::ClaudeCode,
        Agent::Codex => OtherTool::Codex,
    })
}

/// A day, as `en-GB` says it: 3 Dec 2026.
pub fn date_words(at: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
    ];
    let number = |from: usize, to: usize| at.get(from..to)?.parse::<usize>().ok();
    let month = MONTHS.get(number(5, 7)?.checked_sub(1)?)?;
    Some(format!("{} {month} {}", number(8, 10)?, number(0, 4)?))
}

pub fn plural(count: i64, one: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        count => format!("{count} {one}s"),
    }
}

/// What a worktree brought in says to its lead, as the task's description.
pub fn describe_worktree(worktree: &FoundWorktree) -> String {
    let tool = tool_name(worktree.tool);
    let at = match &worktree.branch {
        None => format!(
            "detached at {}",
            worktree.head.get(..12).unwrap_or(&worktree.head)
        ),
        Some(branch) => format!("on its branch, {branch}"),
    };
    let made = match (worktree.tool, worktree.name.as_str()) {
        (OtherTool::Hand, _) => "made by hand".to_owned(),
        (_, "") => format!("made in {tool}"),
        (_, name) => format!("made in {tool} as “{name}”"),
    };
    let mut holds = Vec::new();
    if worktree.uncommitted > 0 {
        let files = plural(worktree.uncommitted, "file");
        holds.push(format!("{files} changed and not committed"));
    }
    if let Some(unpushed) = worktree.unpushed.filter(|unpushed| *unpushed > 0) {
        holds.push(format!("{} not pushed", plural(unpushed, "commit")));
    }
    if let Some(pull) = &worktree.pull_request {
        holds.push(format!("its pull request, #{} ({})", pull.number, pull.url));
    }
    let mut said = vec![format!(
        "Work brought in from another tool: the worktree at {}, {at}, {made}. It is this task's folder, as it is: carry its work on there, and leave the folder where it is.",
        worktree.path
    )];
    if !holds.is_empty() {
        said.push(format!("It has {}.", holds.join(", ")));
    }
    said.push("Its conversations so far, where any came with it, are in the thread. Read where it stands before changing anything.".to_owned());
    said.join(" ")
}

/// A title from a branch: its last part, in words.
pub fn title_of_branch(branch: &str) -> String {
    let last = branch.rsplit('/').next().unwrap_or(branch);
    let words = DASHES.replace_all(last, " ");
    let mut words = trim(&words).chars();
    match words.next() {
        None => branch.to_owned(),
        Some(first) => first.to_uppercase().chain(words).collect(),
    }
}

/// What a worktree is called as a task: its tool's name for it, unless that is only a folder's name, else its branch in words.
pub fn task_title_of(worktree: &FoundWorktree) -> String {
    let named = trim(&worktree.name);
    let path = slashed(&worktree.path);
    let folder_only = named.is_empty() || Some(named) == path.rsplit('/').next();
    let title = match &worktree.branch {
        Some(branch) if folder_only => title_of_branch(branch),
        _ if named.is_empty() => "Work brought in".to_owned(),
        _ => named.to_owned(),
    };
    slice_to(&title, TITLE)
}

/// A conversation's title, as its aside is called.
pub fn aside_title(title: &str) -> String {
    slice_to(title, TITLE)
}
