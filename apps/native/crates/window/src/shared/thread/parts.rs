//! A turn's parts, as the thread draws them (the renderer's `shared/thread/thread.ts`, `Part` and what makes one): the
//! messages, thoughts, tool calls and plan of an agent's turn, each part from its item; what folds and what stays open;
//! how long a thought took; what a running turn is doing now.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use althar_contract::{
    AllowedBy, AnsweredFrom, ArtifactItemContent, CanvasItemContent, FileMention, NoticeItem,
    NoticeItemContent, NoticeItemContentOffer, NoticeItemContentSeverity, Picture,
    SetupItemContent, ShownPicture, ThreadItem, ToolCallItemContent, ToolCallItemContentServer,
    ToolCallItemContentWeb,
};
use althar_words::words;
use regex::Regex;

use super::model::{
    PlanState, ToolKind, ToolState, declined_words, plan_state_of, rule_refusal, target_of,
    tool_kind_of, tool_state_of, verb_for, verbs,
};
use super::tool_words::{ToolTense, tool_words_of};
use crate::shared::items::handed::{OutputSoFar, PartHanded, Ran, ran_of};
use crate::shared::words::took;

/// An instant as the clock reads it, in milliseconds; NaN where it isn't one (`Date.parse`).
pub fn millis(iso: &str) -> f64 {
    iso.parse::<jiff::Timestamp>()
        .map_or(f64::NAN, |at| at.as_millisecond() as f64)
}

/// A string's length as JavaScript counts it.
pub(super) fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A message an agent wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct MessagePart {
    pub id: String,
    pub text: String,
    /// Still being written: the running turn's last part.
    pub live: bool,
    /// It is the agent's answer, ending its turn, or a word on the way between its steps, where the agent says
    /// (Codex).
    pub answer: Option<bool>,
    pub pictures: Vec<Picture>,
    pub files: Vec<FileMention>,
}

/// What an agent thought.
#[derive(Clone, Debug, PartialEq)]
pub struct ThoughtPart {
    pub id: String,
    pub text: String,
    /// How long it thought, until what came next, once that is a second or more; none while it thinks, or where it
    /// isn't known.
    pub took: Option<String>,
    /// It is thinking now: the running turn's last part.
    pub live: bool,
}

/// The skills a call loads, or read the `SKILL.md` of.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSkills {
    pub names: Vec<String>,
    pub reported: bool,
}

/// What a call to one of the person's MCP servers did, as its row and card say it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolMcp {
    pub server: String,
    pub acts: bool,
    pub did: String,
    pub words: Option<String>,
    pub link: Option<String>,
}

/// A sub-agent the agent started, as its row says it, and the calls it made, under it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSubAgent {
    pub label: String,
    pub r#type: Option<String>,
    pub model: Option<String>,
    pub said: Option<String>,
    pub calls: Vec<ToolPart>,
}

/// A tool call.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolPart {
    pub id: String,
    pub tool_kind: ToolKind,
    pub verb: String,
    pub target: String,
    pub state: ToolState,
    /// The whole command, when it runs one: what the row opens to, and what Copy takes.
    pub command: Option<String>,
    /// The command as it reads at a glance.
    pub label: Option<String>,
    pub skills: Option<ToolSkills>,
    /// For a refused call: who refused it and why, as the row says it.
    pub why: Option<String>,
    /// For a call the person's own Never rule refused: the words the lead was given.
    pub refused: Option<String>,
    /// For a call to one of the person's MCP servers that failed because it was down.
    pub server: Option<ToolCallItemContentServer>,
    /// The project's rule that let it through without asking, where one did.
    pub allowed_by: Option<AllowedBy>,
    /// For a call that asked the person: where they answered it, where Althar kept it.
    pub answered_from: Option<AnsweredFrom>,
    /// For a command: its output so far, or how much it printed once it ended.
    pub ran: Option<Ran>,
    /// How a command ended, where it says.
    pub exit: Option<f64>,
    /// Every file it names, as it names them.
    pub touches: Vec<String>,
    pub mcp: Option<ToolMcp>,
    pub web: Option<ToolCallItemContentWeb>,
    pub sub_agent: Option<ToolSubAgent>,
    /// The sub-agent's call that made it, by its item.
    pub parent: Option<String>,
    pub pictures: Vec<Picture>,
    pub files: Vec<FileMention>,
}

/// One step of a plan.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanStep {
    pub id: String,
    pub label: String,
    pub state: PlanState,
}

/// A line of Althar's, or the agent's, inside a turn.
#[derive(Clone, Debug, PartialEq)]
pub struct NoticePart {
    pub id: String,
    pub text: String,
    pub tone: NoticeItemContentSeverity,
    /// What the line offers.
    pub offer: Option<NoticeItemContentOffer>,
    /// For an agent's turn that failed: why, as the runtime classes it, and the agent's own words, apart.
    pub failure: Option<String>,
    pub detail: Option<String>,
}

/// What of a part says what last changed a document (`document_versions`).
pub fn version_part(part: &Part) -> crate::shared::items::handed::VersionPart {
    let tool = part.as_tool();
    crate::shared::items::handed::VersionPart {
        kind: part.kind().to_owned(),
        id: part.id().to_owned(),
        state: tool.map(|tool| tool.state),
        tool_kind: tool.map(|tool| tool.tool_kind),
        touches: tool.map(|tool| tool.touches.clone()).unwrap_or_default(),
    }
}

/// What a turn is made of.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Message(MessagePart),
    Thought(ThoughtPart),
    Tool(Box<ToolPart>),
    Plan {
        id: String,
        steps: Vec<PlanStep>,
    },
    Notice(NoticePart),
    /// Pictures the agent showed the person, each with its caption.
    Pictures {
        id: String,
        pictures: Vec<ShownPicture>,
    },
    /// A version of one of the project's canvases the agent published or opened.
    Canvas {
        id: String,
        canvas: CanvasItemContent,
    },
    /// An artifact the agent started.
    Artifact {
        id: String,
        artifact: ArtifactItemContent,
    },
}

impl Part {
    pub fn id(&self) -> &str {
        match self {
            Part::Message(part) => &part.id,
            Part::Thought(part) => &part.id,
            Part::Tool(part) => &part.id,
            Part::Notice(part) => &part.id,
            Part::Plan { id, .. }
            | Part::Pictures { id, .. }
            | Part::Canvas { id, .. }
            | Part::Artifact { id, .. } => id,
        }
    }

    /// As the renderer names the kind.
    pub fn kind(&self) -> &'static str {
        match self {
            Part::Message(_) => "message",
            Part::Thought(_) => "thought",
            Part::Tool(_) => "tool",
            Part::Plan { .. } => "plan",
            Part::Notice(_) => "notice",
            Part::Pictures { .. } => "pictures",
            Part::Canvas { .. } => "canvas",
            Part::Artifact { .. } => "artifact",
        }
    }

    pub fn as_tool(&self) -> Option<&ToolPart> {
        match self {
            Part::Tool(tool) => Some(tool),
            _ => None,
        }
    }

    pub fn as_message(&self) -> Option<&MessagePart> {
        match self {
            Part::Message(message) => Some(message),
            _ => None,
        }
    }
}

/// How a setup stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStanding {
    Running,
    Stopped,
    Done,
    Failed,
    Missing,
}

/// How a setup stands: under way; stopped as Althar quit; gone through; or failed, as its command did, or as it couldn't
/// copy a file a recorded setup names (ADR-080), though its command exited 0. The one rule the thread's line for it and
/// its round's fold both read.
pub fn setup_standing(setup: &SetupItemContent) -> SetupStanding {
    let Some(ended) = &setup.ended else {
        return SetupStanding::Running;
    };
    if ended.stopped {
        SetupStanding::Stopped
    } else if ended.code.map(|code| code.get()) != Some(0.0) {
        SetupStanding::Failed
    } else if ended
        .missing
        .as_ref()
        .is_some_and(|missing| !missing.is_empty())
    {
        SetupStanding::Missing
    } else {
        SetupStanding::Done
    }
}

/// An MCP server a lead started without on its worker, and why, as the runtime kept it on its line.
enum LeftOut {
    Simple {
        name: String,
        why: Why,
    },
    Program {
        name: String,
        why: Why,
        program: String,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Why {
    Update,
    Unreachable,
    Missing,
    Checking,
}

/// Each MCP server a lead started without on its worker, as the runtime kept it on its line; none where it can't be
/// read.
fn left_out_of(kept: Option<&str>) -> Vec<LeftOut> {
    let Ok(serde_json::Value::Array(servers)) =
        serde_json::from_str::<serde_json::Value>(kept.unwrap_or("[]"))
    else {
        return Vec::new();
    };
    let mut read = Vec::new();
    for server in &servers {
        let Some(server) = server.as_object() else {
            return Vec::new();
        };
        let text = |key: &str| server.get(key).and_then(|value| value.as_str());
        let Some(name) = text("name").filter(|name| !name.is_empty()) else {
            return Vec::new();
        };
        let found = match (text("why"), text("program")) {
            (Some(why @ ("missing" | "checking")), Some(program)) if !program.is_empty() => {
                LeftOut::Program {
                    name: name.to_owned(),
                    why: if why == "missing" {
                        Why::Missing
                    } else {
                        Why::Checking
                    },
                    program: program.to_owned(),
                }
            }
            (Some("update"), _) => LeftOut::Simple {
                name: name.to_owned(),
                why: Why::Update,
            },
            (Some("unreachable"), _) => LeftOut::Simple {
                name: name.to_owned(),
                why: Why::Unreachable,
            },
            // A why this window doesn't know, from a newer workspace: its English is what shows.
            _ => return Vec::new(),
        };
        read.push(found);
    }
    read
}

/// A notice as the window says it. One the runtime marked with a key is the locale's sentence; the title and description
/// it stored are the English, which is what shows for a key this window doesn't know, and for what an agent wrote.
pub fn notice_words(content: &NoticeItemContent) -> (String, Option<String>) {
    let kept = || (content.title.clone(), content.description.clone());
    let with = |key: &str| {
        content
            .copy
            .as_ref()
            .and_then(|copy| copy.with.as_ref())
            .and_then(|with| with.get(key))
    };
    let notices = &words().app.task.notices;
    match content.copy.as_ref().map(|copy| copy.key.as_str()) {
        Some("endsOnBranch") => (notices.ends_on_branch.to_owned(), None),
        Some("endsOnBranchHost") => match with("host") {
            None => kept(),
            Some(host) if host.is_empty() => kept(),
            Some(host) => (
                notices.ends_on_branch_host(host),
                Some(notices.connect_host(host)),
            ),
        },
        Some("mcpLeftOut") => {
            let servers = left_out_of(with("servers").map(String::as_str));
            let (Some(worker), Some(first)) =
                (with("worker").filter(|w| !w.is_empty()), servers.first())
            else {
                return kept();
            };
            let name_of = |server: &LeftOut| match server {
                LeftOut::Simple { name, .. } | LeftOut::Program { name, .. } => name.clone(),
            };
            let why = servers
                .iter()
                .map(|server| match server {
                    LeftOut::Simple {
                        name,
                        why: Why::Update,
                    } => notices.mcp_why.update(name, worker),
                    LeftOut::Simple { name, .. } => notices.mcp_why.unreachable(name, worker),
                    LeftOut::Program {
                        name,
                        why: Why::Missing,
                        program,
                    } => notices.mcp_why.missing(name, worker, program),
                    LeftOut::Program { name, program, .. } => {
                        notices.mcp_why.checking(name, worker, program)
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            (
                notices.mcp_left_out(servers.len() as f64, &name_of(first), worker),
                Some(why),
            )
        }
        _ => kept(),
    }
}

/// A notice's whole sentence, as the window says it.
pub fn notice_text(content: &NoticeItemContent) -> String {
    let (title, description) = notice_words(content);
    match description {
        Some(description) if !description.is_empty() => format!("{title} {description}"),
        _ => title,
    }
}

/// A row's text: the first word is its verb, and the rest what it acts on.
fn split_first_word(said: &str) -> (String, String) {
    match said.find(' ').filter(|space| *space > 0) {
        Some(space) => (said[..space].to_owned(), said[space + 1..].to_owned()),
        None => (said.to_owned(), String::new()),
    }
}

/// A tool call as a part of its turn.
fn tool_part(
    id: &str,
    content: &ToolCallItemContent,
    turn_running: bool,
    worktree: Option<&str>,
    outputs: &HashMap<String, OutputSoFar>,
) -> ToolPart {
    let text = &words().app.conversation.thread;
    if let Some(mcp) = &content.mcp {
        let state = tool_state_of(&content.status, turn_running, content.declined);
        let why = declined_words(content.declined_by, content.declined_why.as_deref());
        let (verb, target) = split_first_word(&mcp.did);
        return ToolPart {
            id: id.to_owned(),
            tool_kind: if mcp.acts {
                ToolKind::Comment
            } else {
                ToolKind::Mcp
            },
            verb,
            target,
            state,
            command: None,
            label: None,
            skills: None,
            why: if state == ToolState::Declined {
                why
            } else {
                None
            },
            refused: None,
            server: None,
            allowed_by: None,
            answered_from: content.answered_from.clone(),
            ran: None,
            exit: None,
            touches: Vec::new(),
            mcp: Some(ToolMcp {
                server: mcp.server.clone(),
                acts: mcp.acts,
                did: mcp.did.clone(),
                words: mcp.words.clone(),
                link: mcp.link.clone(),
            }),
            web: None,
            sub_agent: None,
            parent: None,
            pictures: content.pictures.clone(),
            files: content.files.clone(),
        };
    }
    let (skill, web, sub_agent) = (&content.skill, &content.web, &content.sub_agent);
    // A web call is a search, or a page read; a sub-agent's, the agent it started: whatever kind its agent gave it.
    let ran_kind = if let Some(web) = web {
        match web {
            ToolCallItemContentWeb::Search(_) => ToolKind::Search,
            ToolCallItemContentWeb::Fetch(_) => ToolKind::Fetch,
        }
    } else if sub_agent.is_some() {
        ToolKind::Agent
    } else {
        tool_kind_of(&content.tool_kind)
    };
    // A load is a row of its own, naming the skill; a command that printed one stays what it ran, and says so.
    let tool_kind = if skill.is_some() && ran_kind != ToolKind::Run {
        ToolKind::Skill
    } else {
        ran_kind
    };
    let state = tool_state_of(&content.status, turn_running, content.declined);
    let refused = rule_refusal(content.declined_by, content.declined_why.as_deref());
    let why = if refused.is_none() {
        declined_words(content.declined_by, content.declined_why.as_deref())
    } else {
        None
    };
    // An MCP tool's raw name never shows: it reads as what it does, in the tense of how far it is.
    let own = (tool_kind == ToolKind::Other)
        .then(|| {
            tool_words_of(
                &content.title,
                match state {
                    ToolState::Running => ToolTense::Running,
                    ToolState::Done => ToolTense::Done,
                    _ => ToolTense::Plain,
                },
            )
        })
        .flatten();
    let (verb, target) = match own {
        Some(own) => split_first_word(&own),
        None => (
            if tool_kind == ToolKind::Skill && skill.as_ref().is_some_and(|skill| !skill.reported) {
                text.read_skill_verb.to_owned()
            } else {
                verb_for(tool_kind, state).to_owned()
            },
            match (tool_kind, skill, web, sub_agent) {
                (ToolKind::Skill, Some(skill), _, _) => {
                    let names: Vec<&str> = skill.names.iter().map(String::as_str).collect();
                    text.skill_names(&names)
                }
                (_, _, Some(ToolCallItemContentWeb::Search(search)), _) => text.web(&search.query),
                (_, _, Some(ToolCallItemContentWeb::Fetch(fetch)), _) => fetch.url.clone(),
                (_, _, _, Some(sub_agent)) => sub_agent.label.clone(),
                _ => target_of(content, worktree),
            },
        ),
    };
    ToolPart {
        id: id.to_owned(),
        tool_kind,
        verb,
        target,
        state,
        command: content.command.clone(),
        label: content.label.clone(),
        skills: skill.as_ref().map(|skill| ToolSkills {
            names: skill.names.clone(),
            reported: skill.reported,
        }),
        why: if state == ToolState::Declined {
            why
        } else {
            None
        },
        refused: if state == ToolState::Declined {
            refused
        } else {
            None
        },
        server: if state == ToolState::Failed {
            content.server.clone()
        } else {
            None
        },
        allowed_by: content.allowed_by.clone(),
        answered_from: content.answered_from.clone(),
        ran: ran_of(
            &content.tool_kind,
            content.output.as_ref(),
            state,
            outputs.get(id),
        ),
        exit: content.exit.map(|exit| exit.get()),
        touches: content
            .locations
            .iter()
            .map(|location| location.path.clone())
            .chain(content.files.iter().map(|file| file.path.clone()))
            .collect(),
        mcp: None,
        web: web.clone(),
        sub_agent: sub_agent.as_ref().map(|sub_agent| ToolSubAgent {
            label: sub_agent.label.clone(),
            r#type: sub_agent.r#type.clone(),
            model: sub_agent.model.clone(),
            said: sub_agent.said.clone(),
            calls: Vec::new(),
        }),
        parent: content.parent.clone(),
        pictures: content.pictures.clone(),
        files: content.files.clone(),
    }
}

/// An item as a part of its turn, where it is one: what an agent said, thought or did.
pub fn part_of(
    item: &ThreadItem,
    streaming: &super::blocks::Streaming,
    turn_running: bool,
    worktree: Option<&str>,
    outputs: &HashMap<String, OutputSoFar>,
) -> Option<Part> {
    Some(match item {
        ThreadItem::AgentTextItem(item) => {
            let live = streaming.get(&item.id).map(|streamed| &streamed.text);
            // Streaming text is whole each time; the store catches up behind it.
            let text = match live {
                Some(live) if length(live) >= length(&item.content.text) => live.clone(),
                _ => item.content.text.clone(),
            };
            if item.kind.as_str() == "agent_thought" {
                Part::Thought(ThoughtPart {
                    id: item.id.clone(),
                    text,
                    took: None,
                    live: false,
                })
            } else {
                Part::Message(MessagePart {
                    id: item.id.clone(),
                    text,
                    live: false,
                    answer: item.content.answer,
                    pictures: item.content.pictures.clone(),
                    files: item.content.files.clone(),
                })
            }
        }
        ThreadItem::ToolCallItem(item) => Part::Tool(Box::new(tool_part(
            &item.id,
            &item.content,
            turn_running,
            worktree,
            outputs,
        ))),
        ThreadItem::PlanItem(item) => Part::Plan {
            id: item.id.clone(),
            steps: item
                .content
                .entries
                .iter()
                .enumerate()
                .map(|(index, entry)| PlanStep {
                    id: format!("{}-{index}", item.id),
                    label: entry.content.clone(),
                    state: plan_state_of(&entry.status, turn_running),
                })
                .collect(),
        },
        ThreadItem::NoticeItem(item) => notice_part(item),
        ThreadItem::PicturesItem(item) => Part::Pictures {
            id: item.id.clone(),
            pictures: item.content.pictures.clone(),
        },
        ThreadItem::CanvasItem(item) => Part::Canvas {
            id: item.id.clone(),
            canvas: item.content.clone(),
        },
        ThreadItem::ArtifactItem(item) => Part::Artifact {
            id: item.id.clone(),
            artifact: item.content.clone(),
        },
        _ => return None,
    })
}

fn notice_part(item: &NoticeItem) -> Part {
    let content = &item.content;
    let detail = content.description.clone();
    // A failed turn's headline says what went wrong; the agent's own words stand apart, under it.
    let (text, failure, offer, detail) = if content.failure.is_some() {
        (content.title.clone(), content.failure.clone(), None, detail)
    } else if content.offer.is_some() {
        (content.title.clone(), None, content.offer.clone(), detail)
    } else {
        (notice_text(content), None, None, None)
    };
    Part::Notice(NoticePart {
        id: item.id.clone(),
        text,
        tone: content.severity,
        offer,
        failure,
        detail,
    })
}

/// What a part handed back, for the turn to gather.
pub fn part_handed(part: &Part) -> PartHanded {
    match part {
        Part::Message(message) => PartHanded {
            id: message.id.clone(),
            pictures: message.pictures.clone(),
            files: message.files.clone(),
            ..PartHanded::default()
        },
        Part::Tool(tool) => PartHanded {
            id: tool.id.clone(),
            pictures: tool.pictures.clone(),
            files: tool.files.clone(),
            undone: tool.state != ToolState::Done,
            target: Some(tool.target.clone()),
        },
        other => PartHanded {
            id: other.id().to_owned(),
            ..PartHanded::default()
        },
    }
}

/// Whether a part is open under the fold, however the turn went: pictures, canvases and artifacts it showed.
fn shown(part: &Part) -> bool {
    matches!(
        part,
        Part::Pictures { .. } | Part::Canvas { .. } | Part::Artifact { .. }
    )
}

/// A turn's work and what it said: all but its last message folds, and all of it before a step's result; while it runs,
/// all but what it is writing now. Pictures it showed the person never fold.
pub fn split_of(parts: &[Part], before_step: bool, running: bool) -> (Vec<Part>, Vec<Part>) {
    // A turn an error ended says so in the open: there's no answer to come.
    let ending = parts.last();
    let failed = match ending {
        Some(Part::Notice(notice)) if notice.tone == NoticeItemContentSeverity::Error => {
            Some(parts.len() - 1)
        }
        _ => None,
    };
    let last = if running {
        matches!(ending, Some(Part::Message(_))).then(|| parts.len() - 1)
    } else if before_step {
        None
    } else {
        parts
            .iter()
            .rposition(|part| matches!(part, Part::Message(_)))
    };
    let open =
        |part: &Part, index: usize| Some(index) == last || Some(index) == failed || shown(part);
    let said: Vec<Part> = parts
        .iter()
        .enumerate()
        .filter(|(index, part)| open(part, *index))
        .map(|(_, part)| part.clone())
        .collect();
    let work = parts
        .iter()
        .enumerate()
        .filter(|(index, part)| !open(part, *index))
        .map(|(_, part)| part.clone())
        .collect();
    // An artifact it started shows under what it said of it, however the turn went.
    let (artifacts, rest): (Vec<Part>, Vec<Part>) = said
        .into_iter()
        .partition(|part| matches!(part, Part::Artifact { .. }));
    (work, rest.into_iter().chain(artifacts).collect())
}

/// A turn's parts, each thought with how long it took, until the next part or, for its last, until the turn ended; and
/// the part a running turn is on now, live.
pub fn timed(
    parts: &[Part],
    at_of: &HashMap<String, String>,
    running: bool,
    ended: Option<&str>,
) -> Vec<Part> {
    parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let last = index + 1 == parts.len();
            let live = running && last;
            match part {
                Part::Message(message) if live => Part::Message(MessagePart {
                    live,
                    ..message.clone()
                }),
                Part::Thought(thought) => {
                    let from = at_of.get(&thought.id);
                    let to = if last {
                        if running { None } else { ended }
                    } else {
                        parts
                            .get(index + 1)
                            .and_then(|next| at_of.get(next.id()))
                            .map(String::as_str)
                    };
                    let took = match (from, to) {
                        (Some(from), Some(to))
                            if millis(to) - millis(from) >= 1000.0
                                || millis(to).is_nan()
                                || millis(from).is_nan() =>
                        {
                            Some(took(from, to))
                        }
                        _ => None,
                    };
                    Part::Thought(ThoughtPart {
                        took,
                        live,
                        ..thought.clone()
                    })
                }
                other => other.clone(),
            }
        })
        .collect()
}

/// What a running turn is doing now, as its one line says it: a step, by the kind of tool it is, or what it thinks about.
#[derive(Clone, Debug, PartialEq)]
pub struct Doing {
    /// The kind of tool it is running, for its icon; none while it thinks.
    pub tool: Option<ToolKind>,
    pub text: String,
}

/// A target as the row shows it: its first line, and an ellipsis when there are more.
pub fn one_line(target: &str) -> String {
    let mut lines = target.split('\n');
    let first = lines.next().unwrap_or("");
    if lines.any(|line| !line.trim().is_empty()) {
        format!("{} …", first.trim_end())
    } else {
        first.to_owned()
    }
}

/// How long the line of a thought may be, in characters.
const LONG: usize = 90;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern")
}

fn plain(text: &str) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| pattern(r"`([^`]*)`"));
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r"\[([^\]]*)\]\([^)]*\)"));
    static MARKS: LazyLock<Regex> = LazyLock::new(|| pattern(r"[*_~#>]+"));
    static SPACE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s+"));
    let code = CODE.replace_all(text, "$1");
    let links = LINK.replace_all(&code, "$1");
    let marks = MARKS.replace_all(&links, "");
    SPACE.replace_all(&marks, " ").trim().to_owned()
}

fn short(line: &str) -> String {
    let units: Vec<char> = line.chars().collect();
    if units.len() <= LONG {
        return line.to_owned();
    }
    let cut: String = units[..LONG - 1].iter().collect();
    let space = cut.rfind(' ').map(|at| cut[..at].chars().count());
    let kept = match space {
        Some(space) if space as f64 > LONG as f64 / 2.0 => cut.chars().take(space).collect(),
        _ => cut,
    };
    static END: LazyLock<Regex> = LazyLock::new(|| pattern(r"[\s,;:–—-]+$"));
    format!("{}…", END.replace(&kept, ""))
}

/// The words of a line that is a heading and nothing else, bold as Codex's are or a markdown heading, a colon after it
/// or not: none for any other.
fn heading_in(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let whole = trimmed
        .strip_suffix(':')
        .map_or(trimmed, |without| without.trim_end());
    if whole.chars().count() > 4 && whole.starts_with("**") && whole.ends_with("**") {
        let words = &whole[2..whole.len() - 2];
        return (!words.contains('*')).then(|| words.to_owned());
    }
    static HASHES: LazyLock<Regex> = LazyLock::new(|| pattern(r"^#{1,6}\s"));
    let hashes = HASHES.find(whole)?;
    Some(whole[hashes.end()..].to_owned())
}

/// The latest whole heading in a thought, as its model titled what it is on: none where it has none.
pub fn heading_of(text: &str) -> Option<String> {
    text.split('\n').rev().find_map(|line| {
        let words = heading_in(line)?;
        let said = plain(&words);
        (!said.is_empty()).then(|| short(&said))
    })
}

/// What a running turn is doing now, from its latest step: the tool it runs, or ran last, as it runs ("Reading
/// MEMORY.md"), until the next replaces it; a thought by its latest heading, where it has one (Codex's), else Thinking;
/// Thinking too before any step. What it says, its plan and Althar's notes aren't steps. While it writes, none: its words
/// are.
pub fn doing_of(work: &[Part], writing: bool) -> Option<Doing> {
    if writing {
        return None;
    }
    let text = &words().app.conversation.thread;
    let step = work
        .iter()
        .rfind(|part| matches!(part, Part::Tool(_) | Part::Thought(_)));
    Some(match step {
        Some(Part::Tool(tool)) => Doing {
            tool: Some(tool.tool_kind),
            text: text.doing(verbs(tool.tool_kind).running, &one_line(&tool.target)),
        },
        Some(Part::Thought(thought)) => Doing {
            tool: None,
            text: heading_of(&thought.text).unwrap_or_else(|| text.thinking.to_owned()),
        },
        _ => Doing {
            tool: None,
            text: text.thinking.to_owned(),
        },
    })
}

/// How long what an agent writes after its steps may grow, where it doesn't say whether it is its answer (Claude Code,
/// OpenCode), before it reads as one: what an agent says between its steps is a sentence or two.
const NOTE_LENGTH: usize = 280;

/// What a turn writes after its steps is its answer, ending its turn, rather than a word on the way to its next step:
/// where the agent says which (Codex), as it says; else once it is more than a note, longer than a sentence or two, or
/// with a list, a heading, a table or code. Should a step follow after all, it was a word on the way, and its work goes
/// on.
pub fn answers(text: &str, answer: Option<bool>) -> bool {
    // A list, a heading, a table or code: what an answer has, and a word on the way between steps doesn't.
    static BLOCK: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?m)^ {0,3}(?:[-*+] |\d{1,3}[.)] |#{1,6} |```|~~~|\|)"));
    answer.unwrap_or_else(|| length(text.trim()) > NOTE_LENGTH || BLOCK.is_match(text))
}

/// A turn's parts with each sub-agent's calls under it: a call made by a sub-agent of the same turn (`parent`) goes from
/// the turn's own steps into its sub-agent's, in order. One whose sub-agent isn't in the turn stays where it is.
pub fn nested(parts: Vec<Part>) -> Vec<Part> {
    let agents: HashSet<&str> = parts
        .iter()
        .filter_map(|part| match part {
            Part::Tool(tool) if tool.sub_agent.is_some() => Some(tool.id.as_str()),
            _ => None,
        })
        .collect();
    if agents.is_empty() {
        return parts;
    }
    let parent_of: HashMap<String, String> = parts
        .iter()
        .filter_map(|part| match part {
            Part::Tool(tool) => tool
                .parent
                .as_ref()
                .filter(|parent| agents.contains(parent.as_str()))
                .map(|parent| (tool.id.clone(), parent.clone())),
            _ => None,
        })
        .collect();
    // A call goes under its sub-agent where following its sub-agents up ends at one of the turn's own steps: calls that
    // name each other in a ring stay where they are, all of them shown.
    let rooted = |id: &str| {
        let mut seen: HashSet<&str> = HashSet::from([id]);
        let mut up = parent_of.get(id);
        while let Some(parent) = up {
            if !seen.insert(parent.as_str()) {
                return false;
            }
            up = parent_of.get(parent.as_str());
        }
        true
    };
    let mut under: HashMap<String, Vec<ToolPart>> = HashMap::new();
    let mut top: Vec<Part> = Vec::new();
    for part in parts {
        match &part {
            Part::Tool(tool) if parent_of.contains_key(&tool.id) && rooted(&tool.id) => {
                under
                    .entry(parent_of[&tool.id].clone())
                    .or_default()
                    .push((**tool).clone());
            }
            _ => top.push(part),
        }
    }
    // A sub-agent's own sub-agents keep theirs under them, as deep as they go: what is nested is a tree, so this ends.
    fn with_calls(tool: &ToolPart, under: &HashMap<String, Vec<ToolPart>>) -> ToolPart {
        let mut tool = tool.clone();
        if let Some(sub_agent) = tool.sub_agent.as_mut() {
            sub_agent.calls = under
                .get(&tool.id)
                .map(|calls| calls.iter().map(|call| with_calls(call, under)).collect())
                .unwrap_or_default();
        }
        tool
    }
    top.into_iter()
        .map(|part| match part {
            Part::Tool(tool) if tool.sub_agent.is_some() => {
                Part::Tool(Box::new(with_calls(&tool, &under)))
            }
            other => other,
        })
        .collect()
}
