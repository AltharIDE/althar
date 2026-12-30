//! What an agent left running in the background, such as a dev server, as a session keeps it while it runs (packages/runtime/
//! src/workspace/launches/leftRunning.ts; docs/decisions/021): the command, where it answers once its output says, and how it
//! ended if it did by itself. It lives as long as the session does, so it is kept in memory, not in the store.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use althar_kit::js::{patterns, slice_last};
use althar_kit::machine::ports::local_address;
use althar_record::json::Json;
use althar_rt_store::live::LeftShown;
use althar_rt_store::tools::calls::command_in;
use althar_rules::shell::short_command;

/// One of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftRunning {
    pub id: String,
    pub command: String,
    /// What the agent says it does, as it named the command: "Site dev server". Empty where it only gave the command.
    pub name: String,
    /// The tool call that started it, whose output may say where it answers.
    pub tool_call_id: Option<String>,
    /// The file its output goes to, where the agent says (Claude Code).
    pub output_path: Option<String>,
    /// The end of what it printed on its tool call, where the agent streams it there (Codex).
    pub printed: String,
    /// Where it answers, as its output said or a port of its own is: `http://localhost:5173/`.
    pub url: Option<String>,
    /// `url` was worked out from a port, not said by its output: its output, once it says, replaces it.
    pub inferred: bool,
    pub started_at: String,
    /// It ended by itself: when, and its exit code where its output says.
    pub ended: Option<LeftEnded>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftEnded {
    pub at: String,
    pub code: Option<i64>,
}

impl LeftRunning {
    /// As a client is told of it.
    pub fn shown(&self) -> LeftShown {
        let named = !self.name.is_empty() && self.name != self.command;
        LeftShown {
            id: self.id.clone(),
            command: self.command.clone(),
            name: named.then(|| self.name.clone()),
            label: short_command(&self.command),
            url: self.url.clone(),
            started_at: self.started_at.clone(),
            ended: (self.ended.as_ref()).map(|ended| (ended.at.clone(), ended.code)),
        }
    }
}

/// How long after a turn ends an agent is given to report what it left running: Codex says it once its list of background
/// terminals names it, after the turn.
pub const REPORT_FOR: Duration = Duration::from_secs(2);

/// How much of the end of a command's output is read for where it answers and how it ended.
const TAIL: usize = 16_384;

patterns! {
    COLOURS = new(r"\u001b\[[0-9;?]*[A-Za-z]");
    LOCAL = new(r#"\bhttps?://(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]|[\w-]+\.localhost)(?::\d{2,5})?(?:/[^\s'"`<>)\]]*)?"#);
    ANY_ADDRESS = new(r"//(?:0\.0\.0\.0|\[::\])");
    TRAILING = new(r"[.,;:]+$");
    EXITED = new(r"\[exited with code (-?\d+)\]\s*$");
    // A command that ends by itself, whatever it prints of where it answers: tests, builds, checks.
    FINITE = any_case(r"\b(test|tests|vitest|jest|mocha|playwright|cypress|pytest|check|lint|build|tsc|typecheck|e2e|ci)\b");
}

/// What an agent has in hand, for whether it is done: the turn Althar sent, what it left running, and what it does outside
/// a turn. Times are in milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct InHand<'a> {
    pub turn_running: bool,
    pub background: &'a [LeftRunning],
    /// Tool calls it began outside a turn and hasn't finished.
    pub calls_open: usize,
    /// When it last spoke outside a turn, or something it left running ended; none if not since its last turn began.
    pub worked_at: Option<i64>,
    /// When something it left running ended in between turns, if it hasn't spoken since.
    pub wake_at: Option<i64>,
}

/// Whether an agent is still at work: in a turn, with a command it left running still going, in a call it hasn't finished,
/// or not yet quiet for `quiet` since it last spoke outside a turn or something it left running ended. A command that says
/// where it answers is a server, which runs on for as long as the agent wants it, unless it is a test run or a build.
/// Something it left running ended and it hasn't spoken yet is waited for for `wake`, as it is on its way to wake.
pub fn still_busy(hand: InHand<'_>, now: i64, quiet: Duration, wake: Duration) -> bool {
    let within = |since: Option<i64>, most: Duration| {
        since.is_some_and(|since| now - since < i64::try_from(most.as_millis()).unwrap_or(i64::MAX))
    };
    hand.turn_running
        || hand
            .background
            .iter()
            .any(|left| left.ended.is_none() && (left.url.is_none() || FINITE.test(&left.command)))
        || hand.calls_open > 0
        || within(hand.wake_at, wake)
        || within(hand.worked_at, quiet)
}

/// Where a command serves, as its output says: the first address on this machine it prints, as a browser opens it.
pub fn serving_at(output: &str) -> Option<String> {
    let plain = COLOURS.replace_all(output, "");
    let (from, to) = LOCAL.find(&plain)?;
    let opened = match ANY_ADDRESS.find(&plain[from..to]) {
        Some((at, until)) => {
            let found = &plain[from..to];
            format!("{}//localhost{}", &found[..at], &found[until..])
        }
        None => plain[from..to].to_owned(),
    };
    Some(TRAILING.replace_all(&opened, ""))
}

/// Where one answers, given what it printed and the port found for it, if any, and whether that was worked out from the
/// port: what it printed is authoritative and replaces an address worked out from a port; a port only gives one where it has
/// none. None where nothing changes.
pub fn address_of(left: &LeftRunning, printed: &str, port: Option<u16>) -> Option<(String, bool)> {
    match serving_at(printed) {
        Some(said) if left.url.as_ref() == Some(&said) && !left.inferred => None,
        Some(said) => Some((said, false)),
        None if left.url.is_none() => Some((local_address(port?), true)),
        None => None,
    }
}

/// How a command ended, where its output says, as Claude Code writes it at the end.
pub fn exit_code_in(output: &str) -> Option<i64> {
    let [_, code] = EXITED.exec::<2>(output)?;
    code?.parse().ok()
}

/// What it printed, with more on the end, kept to as much as is read.
pub fn printed_more(printed: &str, more: &str) -> String {
    slice_last(&format!("{printed}{more}"), TAIL)
}

/// The end of a file, or nothing where it can't be read. It blocks.
pub fn tail_of(path: &Path) -> String {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let size = file.metadata()?.len();
        let length = size.min(TAIL as u64);
        file.seek(SeekFrom::Start(size - length))?;
        let mut tail = Vec::new();
        file.take(length).read_to_end(&mut tail)?;
        Ok(tail)
    };
    read().map_or_else(
        |_| String::new(),
        |tail| String::from_utf8_lossy(&tail).into_owned(),
    )
}

/// The command one runs: its tool call's, where the call names it as a line; else what the agent calls it, which for Codex
/// is the command, and for Claude Code what the call says it does; else its words, or what its call was titled.
pub fn command_of_call(call: Option<&Json>, name: &str) -> String {
    let input = call.and_then(|call| call.get("rawInput"));
    let line = input.and_then(|input| input.text_of("command"));
    if let Some(line) = line.filter(|line| !line.is_empty()) {
        return line.to_owned();
    }
    if !name.is_empty() {
        return name.to_owned();
    }
    let title = || Some(call?.text_of("title")?.to_owned());
    input
        .and_then(command_in)
        .or_else(title)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "VITE ready\n  ➜  Local:   http://localhost:5173/\n";

    fn at(url: &str, inferred: bool) -> LeftRunning {
        LeftRunning {
            url: (!url.is_empty()).then(|| url.to_owned()),
            inferred,
            ..LeftRunning::default()
        }
    }

    fn found(url: &str, inferred: bool) -> Option<(String, bool)> {
        Some((url.to_owned(), inferred))
    }

    #[test]
    fn takes_a_ports_address_only_where_it_has_none_and_marks_it_as_worked_out() {
        let none = at("", false);
        let of_port = found("http://localhost:3000/", true);
        assert_eq!(address_of(&none, "", Some(3000)), of_port);
        assert_eq!(address_of(&none, "", None), None);
        let has = at("http://localhost:3000/", true);
        assert_eq!(address_of(&has, "", Some(4000)), None);
    }

    #[test]
    fn lets_what_it_prints_replace_the_address_worked_out_even_late() {
        let said = found("http://localhost:5173/", false);
        let worked_out = at("http://localhost:3000/", true);
        assert_eq!(address_of(&worked_out, SAID, None), said);
        assert_eq!(address_of(&at("", false), SAID, Some(3000)), said);
        // The same address, now said.
        let same = at("http://localhost:5173/", true);
        assert_eq!(address_of(&same, SAID, None), said);
    }

    #[test]
    fn has_nothing_to_change_once_its_output_has_said_it() {
        let has = at("http://localhost:5173/", false);
        assert_eq!(address_of(&has, SAID, Some(3000)), None);
    }
}
