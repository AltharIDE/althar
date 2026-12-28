//! How the person's servers stand in each of their agents, as each agent's own list command prints it.

use althar_kit::js::{self, patterns};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json;

/// What an agent says of one server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HeardStatus {
    /// It is connected.
    Connected,
    /// It needs the person to sign in.
    NeedsAuth,
    /// It failed to start.
    Failed,
    /// Nothing readable.
    Unknown,
}

/// Where an agent says how a server signs in, apart from whether it started. Codex says so without starting a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignsIn {
    /// Signed in.
    Yes,
    /// It needs no sign-in.
    None,
}

/// What one agent's list says of one server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    /// How it stands.
    pub status: HeardStatus,
    /// The agent's own words for why, where it gave any: for a failed start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// How it signs in: none where the agent didn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignsIn>,
}

impl Heard {
    /// A status, and the reason for it kept as a reason is.
    pub fn new(status: HeardStatus, why: Option<&str>) -> Self {
        Self {
            status,
            why: why.and_then(reason),
            sign_in: None,
        }
    }

    fn signing(sign_in: SignsIn) -> Self {
        Self {
            sign_in: Some(sign_in),
            ..Self::new(HeardStatus::Unknown, None)
        }
    }
}

/// What an agent's list says of each server, by its name, in the order the agent first named them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct HeardServers(Vec<(String, Heard)>);

impl HeardServers {
    /// What it says of a server.
    pub fn get(&self, name: &str) -> Option<&Heard> {
        self.iter()
            .find_map(|(one, heard)| (one == name).then_some(heard))
    }

    /// Each server and what it says of it.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Heard)> {
        self.0.iter().map(|(name, heard)| (name.as_str(), heard))
    }

    fn set(&mut self, name: &str, heard: Heard) {
        match self.0.iter_mut().find(|(one, _)| one == name) {
            Some(there) => there.1 = heard,
            None => self.0.push((name.to_owned(), heard)),
        }
    }

    /// More words for why a server failed: a reason that went on to another line.
    fn went_on(&mut self, name: &str, line: &str) -> bool {
        let there = self.0.iter_mut().find(|(one, _)| one == name);
        let Some((_, heard)) = there.filter(|(_, heard)| heard.status == HeardStatus::Failed)
        else {
            return false;
        };
        let why = format!("{} {line}", heard.why.as_deref().unwrap_or_default());
        *heard = Heard::new(HeardStatus::Failed, Some(&why));
        true
    }
}

/// The most of a reason kept, in characters.
const WHY_LENGTH: usize = 300;

patterns! {
    /// The escape sequences a terminal colours text with.
    ANSI = new(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-_]");
    SPACE = new(r"\s+");
    BEFORE_WORDS = new(r"^[^\p{L}]+");
    DASHED = new(r"\s+[—–]\s+");
    CONNECTED = any_case(r"^connected\b");
    NEEDS_AUTH = any_case(r"^needs auth");
    FAILED = any_case(r"^failed\b");
    WAITING = any_case(r"^(pending|disabled|connecting|checking)\b");
    CHECKING_HEALTH = any_case(r"^checking mcp server health");
    NO_SERVERS = any_case(r"^no mcp servers configured");
    AUTH_BETWEEN = new(r"[\s-]+");
    HEADER = new(r"^Name\s{2,}\S");
    COLUMNS_APART = new(r"\s{2,}");
    AUTH_TITLE = any_case(r"^auth$");
    /// The frame OpenCode's lists are drawn in, taken off a line's start; its marks (✓, ✗, ⚠, ○) kept.
    FRAME = new(r"^[\s│┃┆┊|●◆◈■□▪]+");
    /// The frame's corners and the line under it (`└  3 server(s)`): not a server, nor a failure's words.
    CORNER = new(r"^[┌└├╭╰◇]");
    OPENCODE_LINE = new(r"^([✓✔✗✘⚠○])\s+(\S+)\s+(.*)$");
    OPENCODE_NONE = any_case(r"^\W*no mcp servers");
    OPENCODE_NEEDS_AUTH = any_case(r"^needs[ _]auth");
    OPENCODE_FAILED = any_case(r"^failed\b:?\s*(.*)$");
}

fn plain(output: &str) -> String {
    ANSI.replace_all(output, "").replace('\r', "")
}

/// A reason as kept: trimmed, on one line, at most 300 characters.
fn reason(words: &str) -> Option<String> {
    let line = SPACE.replace_all(words, " ");
    let one = js::trim(&line);
    if one.is_empty() {
        return None;
    }
    if js::length(one) <= WHY_LENGTH {
        return Some(one.to_owned());
    }
    let kept = js::slice_to(one, WHY_LENGTH - 1);
    Some(format!("{}…", kept.trim_end_matches(js::is_space)))
}

/// A server's name as the person keeps it, a plugin's (`plugin:github:github`) by its own last part; and whether it is a
/// plugin's.
fn name_of(raw: &str) -> (&str, bool) {
    let name = js::trim(raw);
    if !name.starts_with("plugin:") {
        return (name, false);
    }
    let last = name.rsplit(':').next().unwrap_or_default();
    (if last.is_empty() { name } else { last }, true)
}

/// What Claude Code's status words say, after the mark before them (✓, ✗, ⚠): none where they aren't a status.
fn claude_status(text: &str) -> Option<Heard> {
    let words = BEFORE_WORDS.without_first(text);
    let (status, why) = match DASHED.find(&words) {
        Some((from, to)) => (words.get(..from)?, words.get(to..)?),
        None => (words.as_str(), ""),
    };
    if CONNECTED.test(status) {
        Some(Heard::new(HeardStatus::Connected, None))
    } else if NEEDS_AUTH.test(status) {
        Some(Heard::new(HeardStatus::NeedsAuth, None))
    } else if FAILED.test(status) {
        let why = DASHED.replace_all(why, " — ");
        Some(Heard::new(HeardStatus::Failed, Some(&why)))
    } else if WAITING.test(status) {
        Some(Heard::new(HeardStatus::Unknown, None))
    } else {
        None
    }
}

/// What a line of a server's says after its name: its status is after the last ` - ` that a status follows. A line whose
/// status isn't one Claude Code is known to say is unknown, not guessed; one with no ` - ` isn't a server's.
fn claude_line(rest: &str) -> Option<Heard> {
    const DASH: &str = " - ";
    let mut before = rest;
    while let Some(at) = before.rfind(DASH) {
        if let Some(status) = rest.get(at + DASH.len()..).and_then(claude_status) {
            return Some(status);
        }
        // The next one back may share this one's first space.
        let to = (at + DASH.len()).checked_sub(1).filter(|_| at > 0);
        before = to.and_then(|to| rest.get(..to)).unwrap_or_default();
    }
    rest.contains(DASH)
        .then(|| Heard::new(HeardStatus::Unknown, None))
}

/// `claude mcp list`: after `Checking MCP server health…`, a line a server, `name: what it runs - ✓ Connected`, or
/// `- ✗ Failed to connect — why`. None where nothing in it reads as that list.
pub fn parse_claude_list(output: &str) -> Option<HeardServers> {
    let mut found = HeardServers::default();
    // The names a plugin's server holds, which gives way to the person's own of the same name.
    let mut plugins: Vec<String> = Vec::new();
    let mut last: Option<String> = None;
    let mut recognised = false;
    for line in plain(output).split('\n') {
        let trimmed = js::trim(line);
        if trimmed.is_empty() || CHECKING_HEALTH.test(trimmed) {
            continue;
        }
        if NO_SERVERS.test(trimmed) {
            recognised = true;
            continue;
        }
        // A reason that went on to another line, indented under its server's.
        if line.starts_with(js::is_space) {
            if let Some(last) = &last {
                found.went_on(last, line);
            }
            continue;
        }
        last = None;
        let Some((raw, rest)) = line.split_once(": ").filter(|(raw, _)| !raw.is_empty()) else {
            continue;
        };
        let Some(status) = claude_line(rest) else {
            continue;
        };
        recognised = true;
        let (name, plugin) = name_of(raw);
        let held = plugins.iter().position(|one| one == name);
        if name.is_empty() || (plugin && found.get(name).is_some() && held.is_none()) {
            continue;
        }
        match (plugin, held) {
            (true, None) => plugins.push(name.to_owned()),
            (false, Some(at)) => {
                plugins.swap_remove(at);
            }
            _ => {}
        }
        found.set(name, status);
        last = Some(name.to_owned());
    }
    recognised.then_some(found)
}

/// Codex's sign-in, in its JSON's words or its table's: whether it needs one, has one, or takes none.
fn codex_auth(auth: &str) -> Heard {
    let words = AUTH_BETWEEN.replace_all(&js::trim(auth).to_lowercase(), "_");
    // `codex mcp list` doesn't start servers: it says nothing of a failure, so a server without a sign-in problem is
    // unknown.
    match words.as_str() {
        "not_logged_in" => Heard::new(HeardStatus::NeedsAuth, None),
        "o_auth" | "oauth" | "bearer_token" => Heard::signing(SignsIn::Yes),
        "unsupported" => Heard::signing(SignsIn::None),
        _ => Heard::new(HeardStatus::Unknown, None),
    }
}

/// `codex mcp list --json`: an array of servers, each with its name and `auth_status`. None where it isn't that.
pub fn parse_codex_json(output: &str) -> Option<HeardServers> {
    let read = json::parse(js::trim(&plain(output))).ok()?;
    let mut found = HeardServers::default();
    for server in read.as_array()? {
        let name = js::trim(server.get("name").and_then(Value::as_str).unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let heard = match server.get("auth_status").and_then(Value::as_str) {
            Some(auth) => codex_auth(auth),
            None => Heard::new(HeardStatus::Unknown, None),
        };
        found.set(name, heard);
    }
    Some(found)
}

/// Where a table's columns start, in JavaScript's units.
struct Columns {
    next: usize,
    auth: Option<usize>,
}

/// `line.slice(from, to)`.
fn units(line: &str, from: usize, to: usize) -> String {
    let taken: Vec<u16> = line.encode_utf16().take(to).skip(from).collect();
    String::from_utf16_lossy(&taken)
}

fn columns_of(header: &str) -> Columns {
    // Columns are two spaces apart or more; a title may have one inside it (`Bearer Token Env Var`).
    let mut titles = Vec::new();
    let (mut at, mut rest) = (0, header);
    loop {
        let apart = COLUMNS_APART.find(rest);
        // Spaces the line ends with are before no column.
        let apart = apart.filter(|(_, to)| *to < rest.len());
        let (title, next) = match apart {
            Some((from, to)) => (rest.get(..from), Some(to)),
            None => (Some(rest), None),
        };
        titles.push((at, js::trim(title.unwrap_or_default())));
        let Some(next) = next else { break };
        at += js::length(rest.get(..next).unwrap_or_default());
        rest = rest.get(next..).unwrap_or_default();
    }
    let auth = titles.iter().find(|(_, title)| AUTH_TITLE.test(title));
    Columns {
        next: titles.get(1).map_or(js::length(header), |(at, _)| *at),
        auth: auth.map(|(at, _)| *at),
    }
}

/// `codex mcp list`, as an older Codex without `--json` prints it: a table of its command servers and one of its address
/// servers, each under a header line whose last column is `Auth` where it says one.
pub fn parse_codex_table(output: &str) -> Option<HeardServers> {
    let mut found = HeardServers::default();
    let mut recognised = false;
    let mut columns: Option<Columns> = None;
    for line in plain(output).split('\n') {
        let trimmed = js::trim(line);
        if trimmed.is_empty() {
            columns = None;
            continue;
        }
        if NO_SERVERS.test(trimmed) {
            recognised = true;
            continue;
        }
        if HEADER.test(line) {
            columns = Some(columns_of(line));
            recognised = true;
            continue;
        }
        let Some(columns) = &columns else { continue };
        let first = units(line, 0, columns.next);
        let name = js::trim(&first).split(js::is_space).next().unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let heard = match columns.auth {
            Some(at) => codex_auth(&units(line, at, usize::MAX)),
            None => Heard::new(HeardStatus::Unknown, None),
        };
        found.set(name, heard);
    }
    recognised.then_some(found)
}

/// Codex's JSON, else its table, from what `--json` printed.
pub(super) fn parse_codex(output: &str) -> Option<HeardServers> {
    parse_codex_json(output).or_else(|| parse_codex_table(output))
}

fn opencode_status(text: &str) -> Heard {
    let words = js::trim(text);
    if CONNECTED.test(words) {
        return Heard::new(HeardStatus::Connected, None);
    }
    if OPENCODE_NEEDS_AUTH.test(words) {
        return Heard::new(HeardStatus::NeedsAuth, None);
    }
    match OPENCODE_FAILED.exec::<2>(words) {
        Some([_, why]) => Heard::new(HeardStatus::Failed, why),
        None => Heard::new(HeardStatus::Unknown, None),
    }
}

/// `opencode mcp list`: a line a server, `✓ github  connected`, `⚠ linear  needs authentication`, or `✗ notion  failed:
/// why`; an older OpenCode draws it in a frame (`●  ✓ github connected`) with a failure's words on the lines under it
/// (`│      why`). None where nothing in it reads as that list.
pub fn parse_opencode_list(output: &str) -> Option<HeardServers> {
    let mut found = HeardServers::default();
    let mut last: Option<String> = None;
    let mut recognised = false;
    for raw in plain(output).split('\n') {
        let trimmed = js::trim(raw);
        if trimmed.is_empty() {
            continue;
        }
        let none = OPENCODE_NONE.test(trimmed);
        recognised |= none;
        if none || CORNER.test(trimmed) {
            last = None;
            continue;
        }
        let line = FRAME.without_first(raw);
        let line = line.trim_end_matches(js::is_space);
        if let Some([_, _, Some(name), Some(status)]) = OPENCODE_LINE.exec::<4>(line) {
            recognised = true;
            found.set(name, opencode_status(status));
            last = Some(name.to_owned());
            continue;
        }
        // A failure's words that went on to the lines under it.
        let on = last.as_deref();
        if line.is_empty() || !on.is_some_and(|name| found.went_on(name, line)) {
            last = None;
        }
    }
    recognised.then_some(found)
}
