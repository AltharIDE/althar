//! Claude Code's and Codex's conversations about a repository, from where each keeps them on this computer
//! (packages/runtime/src/workspace/elsewhere/conversations.ts; DEV-37). Neither promises its format, so each reader takes what
//! it knows and passes over the rest, and a file it can't read is left out rather than failing the others.
//!
//! - Claude Code: `projects/<folder>/<session>.jsonl`, the folder its working folder with every character but letters and
//!   digits as `-`. A session's working folder is read from its records, never from the folder's name, which more than one
//!   folder can make. A conversation is its `user` and `assistant` records: the person's prompts, not tool results, Claude
//!   Code's own notes (`isMeta`), side chains or compaction summaries; the agent's text, each message's blocks joined. Its
//!   title is the person's (`custom-title`), else Claude Code's (`ai-title`), else its first prompt. A file a newer one
//!   continues (`continued-in`) is that one's.
//! - Codex: `sessions/YYYY/MM/DD/rollout-…-<id>.jsonl`, older ones as `.zst`; its `state_5.sqlite` lists them with their
//!   folder and title, and `session_index.jsonl` keeps the names people gave. A conversation is its `user_message` and
//!   `agent_message` events, or, as newer ones write them, its completed `UserMessage` and `AgentMessage` items. Only
//!   conversations a person had: not `codex exec`'s, an MCP server's or a sub-agent's.
//!
//! Listing reads at most the head and tail of each Claude Code file, so a long history lists in moments; bringing one in
//! reads it whole. All of it waits on the disk.

use std::collections::HashMap;
use std::fs::{DirEntry, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use althar_kit::js::{length, patterns, slice_to, trim, trim_end};
use althar_record::json::Json;

use super::places::{Places, real, within};
use super::reading::{entries_in, entry, is_true, iso_of, record, said, text};
use super::stores::{all, columns_of, read_copy, value};

patterns! {
    /// What Claude Code writes in a person's turn that isn't their words: its notes on commands, reminders and caveats.
    NOT_SAID = new(r"^\s*<(local-command-caveat|local-command-stdout|local-command-stderr|command-name|command-message|command-args|task-notification|system-reminder|bash-input|bash-stdout|bash-stderr|user-prompt-submit-hook)>");
    USER_QUERY = new(r"^\s*<user_query>([\s\S]*)</user_query>\s*$");
    ROLLOUT = new(r"^rollout-.*\.jsonl(\.zst)?$");
    STATE = new(r"^state_(\d+)\.sqlite$");
    /// What Codex puts in the person's turn for the model, which they never wrote: its context, instructions and notes.
    INJECTED = new(r"^\s*(<environment_context>|<user_instructions>|<INSTRUCTIONS>|# AGENTS\.md instructions|<skill>|<user_shell_command>|<turn_aborted>|<subagent_notification>|<recommended_plugins>|<goal_context>|<external_|<codex_internal_context)");
}

/// An agent whose conversations are brought in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    ClaudeCode,
    Codex,
}

impl Agent {
    /// The word the record and a conversation's key have for it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
        }
    }

    /// The one a word names; none for any other tool.
    pub fn from_word(word: &str) -> Option<Self> {
        let all = [Self::ClaudeCode, Self::Codex];
        all.into_iter().find(|agent| agent.as_str() == word)
    }
}

/// A conversation, as it is listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub agent: Agent,
    /// The agent's own id for it: Claude Code's session, Codex's thread.
    pub id: String,
    pub file: PathBuf,
    /// The folder it ran in.
    pub cwd: String,
    pub title: String,
    pub started_at: Option<String>,
    pub last_at: Option<String>,
    /// How many times the person wrote, where that was read; none for a long one only listed.
    pub prompts: Option<i64>,
}

/// Who said a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Person,
    Agent,
}

/// What was said in a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
    pub at: Option<String>,
}

/// How much of each end of a Claude Code file is read to list it.
const END: u64 = 256 * 1024;

/// The text of each block of `content` of one of `types` (any, with none), each trimmed: blocks with none left out.
fn texts_of(content: Option<&Json>, types: Option<&[&str]>) -> Vec<String> {
    let blocks = super::reading::list(content).iter();
    let blocks = blocks.filter(|block| {
        types.is_none_or(|types| {
            block
                .text_of("type")
                .is_some_and(|kind| types.contains(&kind))
        })
    });
    blocks.filter_map(|block| text(block.get("text"))).collect()
}

/// A conversation's title from its first words: their first line, cut short.
pub fn title_from(words: &str) -> String {
    let line = trim(words).split('\n').next().unwrap_or_default();
    let line = trim(line);
    if length(line) > 80 {
        format!("{}…", trim_end(&slice_to(line, 79)))
    } else {
        line.to_owned()
    }
}

/// Claude Code's folder for a working folder: every character but ASCII letters and digits as `-`, a long one cut and marked
/// with its hash.
pub fn claude_folder(cwd: &str) -> String {
    let named = |unit: u16| match u8::try_from(unit) {
        Ok(byte) if byte.is_ascii_alphanumeric() => char::from(byte),
        _ => '-',
    };
    let name: String = cwd.encode_utf16().map(named).collect();
    if name.len() <= 200 {
        return name;
    }
    let hash = cwd.encode_utf16().fold(0_i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    });
    format!("{}-{}", &name[..200], base_36(hash.unsigned_abs()))
}

fn base_36(mut number: u32) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit(number % 36, 36).unwrap_or('0'));
        number /= 36;
        if number == 0 {
            return digits.iter().rev().collect();
        }
    }
}

/// The person's words in a Claude Code `user` record; none where it isn't the person writing.
fn claude_prompt(entry: &Json) -> Option<String> {
    let aside = ["isSidechain", "isMeta", "isCompactSummary"];
    if entry.text_of("type") != Some("user") || aside.iter().any(|mark| is_true(entry.get(mark))) {
        return None;
    }
    let kind = record(entry.get("origin")).and_then(|origin| origin.get("kind"));
    if kind.is_some_and(|kind| *kind != Json::from("human")) {
        return None;
    }
    let content = record(entry.get("message"))?.get("content");
    let is_result = |block: &Json| block.text_of("type") == Some("tool_result");
    let words = match content {
        Some(Json::List(blocks)) if blocks.iter().any(is_result) => return None,
        Some(Json::Text(words)) => words.clone(),
        content => texts_of(content, Some(&["text"])).join("\n\n"),
    };
    if trim(&words).is_empty() || NOT_SAID.test(&words) {
        return None;
    }
    let asked = USER_QUERY.exec::<2>(&words).and_then(|[_, asked]| asked);
    said(asked.unwrap_or(&words))
}

/// The text of a Claude Code `assistant` record, its thinking and tool calls left out.
fn claude_reply(entry: &Json) -> Option<String> {
    let aside = ["isSidechain", "isMeta"];
    if entry.text_of("type") != Some("assistant")
        || aside.iter().any(|mark| is_true(entry.get(mark)))
    {
        return None;
    }
    match record(entry.get("message")).and_then(|message| message.get("content")) {
        Some(Json::Text(words)) => said(words),
        content => {
            let words = texts_of(content, Some(&["text"])).join("\n\n");
            (!words.is_empty()).then_some(words)
        }
    }
}

/// The lines at each end of a file, whole: all of it where it is short, which it says.
fn ends(file: &Path) -> io::Result<(Vec<String>, bool)> {
    let mut open = File::open(file)?;
    let size = open.metadata()?.len();
    let lines = |bytes: &[u8]| -> Vec<String> {
        let text = String::from_utf8_lossy(bytes);
        text.split('\n').map(str::to_owned).collect()
    };
    if size <= END * 2 {
        let mut whole = Vec::new();
        open.read_to_end(&mut whole)?;
        return Ok((lines(&whole), true));
    }
    let mut end = Vec::new();
    (&mut open).take(END).read_to_end(&mut end)?;
    // The line cut at each edge is dropped: only whole records are read.
    let mut kept = lines(&end);
    kept.pop();
    end.clear();
    open.seek(SeekFrom::Start(size - END))?;
    open.take(END).read_to_end(&mut end)?;
    kept.extend(lines(&end).into_iter().skip(1));
    Ok((kept, false))
}

/// What listing a Claude Code session reads of it: where it ran, when, what it's called, and how often the person wrote.
pub fn claude_session(file: &Path) -> Option<Conversation> {
    let (lines, whole) = ends(file).ok()?;
    let (mut cwd, mut started_at, mut last_at) = (None, None, None);
    let (mut custom, mut named, mut first) = (None, None, None);
    let mut prompts = 0;
    for line in lines {
        let Some(entry) = entry(&line) else {
            continue;
        };
        let kind = entry.text_of("type");
        match kind {
            Some("continued-in") => return None,
            Some("custom-title") => custom = text(entry.get("customTitle")).or(custom),
            Some("ai-title") => named = text(entry.get("aiTitle")).or(named),
            Some("summary") => named = named.or_else(|| text(entry.get("summary"))),
            Some("user" | "assistant") if !is_true(entry.get("isSidechain")) => {
                cwd = cwd.or_else(|| text(entry.get("cwd")));
                if let Some(at) = iso_of(entry.get("timestamp")) {
                    started_at.get_or_insert_with(|| at.clone());
                    last_at = Some(at);
                }
                if let Some(said) = claude_prompt(&entry) {
                    prompts += 1;
                    first.get_or_insert(said);
                }
            }
            _ => {}
        }
    }
    let first = first?;
    let id = file.file_name()?.to_string_lossy();
    Some(Conversation {
        agent: Agent::ClaudeCode,
        id: id.strip_suffix(".jsonl").unwrap_or(&id).to_owned(),
        file: file.to_owned(),
        cwd: cwd?,
        title: custom.or(named).unwrap_or_else(|| title_from(&first)),
        started_at,
        last_at,
        prompts: whole.then_some(prompts),
    })
}

/// A folder's names, in their order.
fn names_in(folder: &Path) -> Vec<String> {
    let name = |entry: DirEntry| entry.file_name().to_string_lossy().into_owned();
    entries_in(folder).into_iter().map(name).collect()
}

/// Whether a folder, as the file system has it, is one of these or inside one.
fn is_inside(cwd: &str, folders: &[String]) -> bool {
    let cwd = real(Path::new(cwd));
    let cwd = cwd.to_string_lossy();
    folders.iter().any(|folder| within(&cwd, folder))
}

/// Claude Code's sessions that ran in any of `folders` or inside one.
pub fn claude_sessions(places: &Places, folders: &[String]) -> Vec<Conversation> {
    let root = places.claude.join("projects");
    let wanted: Vec<String> = folders.iter().map(|folder| claude_folder(folder)).collect();
    // A folder inside one of them has a name that starts as that one's does; which it really is, its records say.
    let is_wanted = |name: &String| {
        wanted.iter().any(|one| {
            let start = one.get(..200).unwrap_or(one);
            name == one
                || name
                    .strip_prefix(start)
                    .is_some_and(|rest| rest.starts_with('-'))
        })
    };
    let candidates = names_in(&root).into_iter().filter(is_wanted);
    let mut found = Vec::new();
    for folder in candidates.map(|name| root.join(name)) {
        let files = names_in(&folder);
        for file in files.iter().filter(|file| file.ends_with(".jsonl")) {
            let session = claude_session(&folder.join(file));
            found.extend(session.filter(|session| is_inside(&session.cwd, folders)));
        }
    }
    found
}

fn zst(file: &Path) -> PathBuf {
    let mut named = file.as_os_str().to_owned();
    named.push(".zst");
    named.into()
}

fn is_zst(file: &Path) -> bool {
    file.as_os_str().as_encoded_bytes().ends_with(b".zst")
}

/// Where a rollout is now: Codex compresses one a week old to `.jsonl.zst` beside where it was, and its state database still
/// names the `.jsonl`.
fn rollout_at(file: &Path) -> PathBuf {
    if !file.exists() && !is_zst(file) && zst(file).exists() {
        zst(file)
    } else {
        file.to_owned()
    }
}

/// Every line of a file, read as it streams: a `.zst` one decompressed on the way.
fn lines_of(named: &Path) -> io::Result<impl Iterator<Item = io::Result<String>>> {
    let file = rollout_at(named);
    let raw = BufReader::new(File::open(&file)?);
    let mut reader: Box<dyn BufRead> = if is_zst(&file) {
        let decoder = ruzstd::decoding::StreamingDecoder::new(raw).map_err(io::Error::other)?;
        Box::new(BufReader::new(decoder))
    } else {
        Box::new(raw)
    };
    Ok(std::iter::from_fn(move || {
        let mut line = Vec::new();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => None,
            Ok(_) => Some(Ok(String::from_utf8_lossy(&line).into_owned())),
            Err(error) => Some(Err(error)),
        }
    }))
}

/// A Claude Code session whole, as the conversation it was: the person's prompts and the agent's replies, in order.
fn claude_transcript(file: &Path) -> io::Result<Vec<Message>> {
    let mut messages: Vec<(Message, Option<String>)> = Vec::new();
    for line in lines_of(file)? {
        let Some(entry) = entry(&line?) else {
            continue;
        };
        let at = iso_of(entry.get("timestamp"));
        if let Some(text) = claude_prompt(&entry) {
            let role = Role::Person;
            messages.push((Message { role, text, at }, None));
            continue;
        }
        let Some(reply) = claude_reply(&entry) else {
            continue;
        };
        // Claude Code writes each block of a reply as a record of its own, sharing its message's id: one reply.
        let id = text(record(entry.get("message")).and_then(|message| message.get("id")));
        match messages.last_mut() {
            Some((last, its)) if last.role == Role::Agent && (id.is_none() || *its == id) => {
                last.text = format!("{}\n\n{reply}", last.text);
            }
            _ => {
                let (role, text) = (Role::Agent, reply);
                messages.push((Message { role, text, at }, id));
            }
        }
    }
    Ok(messages.into_iter().map(|(message, _)| message).collect())
}

/// Whether a person had a conversation of Codex's from such a source: not `codex exec`, an MCP server or a sub-agent.
fn is_spoken(source: Option<&Json>) -> bool {
    match source {
        None | Some(Json::Null) => true,
        Some(Json::Text(source)) => {
            !trim(source).starts_with('{') && !matches!(source.as_str(), "exec" | "mcp")
        }
        Some(_) => false,
    }
}

/// The names people gave Codex's threads, the latest of each.
fn codex_names(places: &Places) -> HashMap<String, String> {
    let index = std::fs::read(places.codex.join("session_index.jsonl")).unwrap_or_default();
    let index = String::from_utf8_lossy(&index);
    let named = index.split('\n').filter_map(|line| {
        let entry = entry(line)?;
        Some((text(entry.get("id"))?, text(entry.get("thread_name"))?))
    });
    named.collect()
}

/// The newest of Codex's state databases, `state_<n>.sqlite`.
fn codex_state(places: &Places) -> Option<PathBuf> {
    let numbered = names_in(&places.codex).into_iter().filter_map(|file| {
        let [_, number] = STATE.exec::<2>(&file)?;
        let number: u64 = number?.parse().ok()?;
        Some((number, file))
    });
    numbered.max().map(|(_, file)| places.codex.join(file))
}

/// Codex's first record of a rollout, where it ran and as what: read from its head, decompressed where it is `.zst`.
fn codex_meta(file: &Path) -> Option<Json> {
    let first = lines_of(file).ok()?.next()?.ok()?;
    let entry = entry(&first).filter(|entry| entry.text_of("type") == Some("session_meta"))?;
    record(entry.get("payload")).cloned()
}

/// Every rollout file under Codex's `sessions` folder.
fn rollouts(folder: &Path) -> Vec<PathBuf> {
    fn walk(at: &Path, depth: usize, found: &mut Vec<PathBuf>) {
        for entry in entries_in(at) {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth < 3 {
                    walk(&entry.path(), depth + 1, found);
                }
            } else if kind.is_file() && ROLLOUT.test(&entry.file_name().to_string_lossy()) {
                found.push(entry.path());
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, 0, &mut found);
    // A plain file and its compressed copy are one rollout: the plain one is the newer.
    let plain: Vec<PathBuf> = found
        .iter()
        .filter(|file| !is_zst(file))
        .map(|file| zst(file))
        .collect();
    found.retain(|file| !plain.contains(file));
    found
}

const UNTITLED: &str = "Codex conversation";

/// Codex's conversations that ran in any of `folders` or inside one: from its state database, else from its rollouts' first
/// records.
pub fn codex_threads(places: &Places, folders: &[String]) -> Vec<Conversation> {
    let names = codex_names(places);
    let listed = codex_state(places).and_then(|state| {
        read_copy(&state, |connection| {
            codex_listed(connection, folders, &names)
        })
        .flatten()
    });
    if let Some(listed) = listed {
        return listed;
    }
    let found = rollouts(&places.codex.join("sessions")).into_iter();
    let threads = found.filter_map(|file| {
        let meta = codex_meta(&file)?;
        let cwd = text(meta.get("cwd")).filter(|cwd| is_inside(cwd, folders))?;
        let id = text(meta.get("id"))?;
        if !is_spoken(meta.get("source")) {
            return None;
        }
        let at = iso_of(meta.get("timestamp"));
        let touched = std::fs::metadata(&file)
            .and_then(|file| file.modified())
            .ok();
        let touched = touched.and_then(|at| {
            let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
            althar_agents::dates::iso(i64::try_from(since.as_millis()).ok()?)
        });
        Some(Conversation {
            agent: Agent::Codex,
            title: names
                .get(&id)
                .cloned()
                .unwrap_or_else(|| UNTITLED.to_owned()),
            id,
            cwd,
            last_at: touched.or_else(|| at.clone()),
            started_at: at,
            prompts: None,
            file,
        })
    });
    threads.collect()
}

/// What Codex's state database lists; none where it has no threads as they are read here.
fn codex_listed(
    connection: &rusqlite::Connection,
    folders: &[String],
    names: &HashMap<String, String>,
) -> rusqlite::Result<Option<Vec<Conversation>>> {
    const MAYBE: [&str; 8] = [
        "created_at",
        "updated_at",
        "source",
        "title",
        "archived",
        "first_user_message",
        "name",
        "agent_role",
    ];
    let columns = columns_of(connection, "threads")?;
    if !columns.contains("rollout_path") || !columns.contains("cwd") {
        return Ok(None);
    }
    let pick = |column: &str| match columns.contains(column) {
        true => column.to_owned(),
        false => format!("NULL AS {column}"),
    };
    let query = format!(
        "SELECT id, rollout_path, cwd, {} FROM threads",
        MAYBE.map(pick).join(", ")
    );
    let threads = all(connection, &query, [], |row| {
        let of = |column: &str| Ok::<_, rusqlite::Error>(text(Some(&value(row, column)?)));
        let (id, cwd, file) = (of("id")?, of("cwd")?, of("rollout_path")?);
        let cwd = cwd.filter(|cwd| is_inside(cwd, folders));
        let (Some(id), Some(cwd), Some(file)) = (id, cwd, file) else {
            return Ok(None);
        };
        if value(row, "archived")? == Json::Number(1.0)
            || of("agent_role")?.is_some()
            || !is_spoken(Some(&value(row, "source")?))
        {
            return Ok(None);
        }
        let first = of("first_user_message")?.map(|first| title_from(&first));
        let title = names
            .get(&id)
            .cloned()
            .or(of("name")?)
            .or(of("title")?)
            .or(first);
        Ok(Some(Conversation {
            agent: Agent::Codex,
            id,
            file: file.into(),
            cwd,
            title: title.unwrap_or_else(|| UNTITLED.to_owned()),
            started_at: iso_of(Some(&value(row, "created_at")?)),
            last_at: iso_of(Some(&value(row, "updated_at")?)),
            prompts: None,
        }))
    })?;
    Ok(Some(threads.into_iter().flatten().collect()))
}

/// A Codex rollout whole, as the conversation it was: its person's and agent's messages, in order.
fn codex_transcript(file: &Path) -> io::Result<Vec<Message>> {
    let (mut events, mut items) = (Vec::new(), Vec::new());
    for line in lines_of(file)? {
        let Some(entry) = entry(&line?) else {
            continue;
        };
        let Some(payload) = record(entry.get("payload")) else {
            continue;
        };
        let at = iso_of(entry.get("timestamp"));
        let message = |role, text| Message {
            role,
            text,
            at: at.clone(),
        };
        let kind = payload.text_of("type");
        match (entry.text_of("type"), kind) {
            (Some("event_msg"), Some("user_message" | "agent_message")) => {
                let role = match kind {
                    Some("user_message") => Role::Person,
                    _ => Role::Agent,
                };
                events.extend(text(payload.get("message")).map(|text| message(role, text)));
            }
            (Some("event_msg"), Some("item_completed")) => {
                let item = record(payload.get("item"));
                let role = match item.and_then(|item| item.text_of("type")) {
                    Some("UserMessage") => Role::Person,
                    Some("AgentMessage") => Role::Agent,
                    _ => continue,
                };
                let words = texts_of(item.and_then(|item| item.get("content")), None).join("\n\n");
                if !words.is_empty() {
                    events.push(message(role, words));
                }
            }
            // Only where it has no events: an older rollout, whose messages are what the model saw.
            (Some("response_item"), Some("message")) => {
                let role = match payload.text_of("role") {
                    Some("user") => Role::Person,
                    Some("assistant") => Role::Agent,
                    _ => continue,
                };
                let types = ["input_text", "output_text"];
                let mut words = texts_of(payload.get("content"), Some(&types));
                words.retain(|part| !INJECTED.test(part));
                if !words.is_empty() {
                    items.push(message(role, words.join("\n\n")));
                }
            }
            _ => {}
        }
    }
    Ok(if events.is_empty() { items } else { events })
}

/// A conversation's transcript, by its agent.
pub fn transcript_of(agent: Agent, file: &Path) -> io::Result<Vec<Message>> {
    match agent {
        Agent::ClaudeCode => claude_transcript(file),
        Agent::Codex => codex_transcript(file),
    }
}
