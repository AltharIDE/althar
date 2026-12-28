//! An agent's update, as ACP's schema reads it, made what it is inside Althar (`SessionEvent`).

use agent_client_protocol_schema::v1::{
    self as acp, ContentBlock, EmbeddedResourceResource, SessionUpdate,
};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, json};

use super::activity::{parent_of, sub_agent_of, web_call_of};
use super::events::{
    CompactionStatus, Cost, Handed, Held, PlanEntry, Says, ServerNotice, SessionEvent,
    TerminalExit, TerminalReport, TokenUsage, ToolCall, ToolCallUpdate, ToolContent, ToolLocation,
};
use super::options::normalize_options;
use crate::json::{Fields, fields, filled, stringify};
use crate::processes::sha256;
use crate::servers::{
    air_of, althar_tool_of, any_mcp_call_of, commands_among, mcp_call_of, server_of_call,
    server_status_of, skill_loaded_by, skills_among,
};
use crate::usage::claude_rate_limit_windows;

/// A name of the schema's as it is on the wire.
pub(super) fn on_the_wire(name: &impl Serialize) -> String {
    match serde_json::to_value(name) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}

fn text_of(content: &ContentBlock) -> Option<&str> {
    match content {
        ContentBlock::Text(content) => Some(&content.text),
        _ => None,
    }
}

/// A resource's name, from the end of where it is, before any query or fragment.
fn name_of(uri: &str) -> &str {
    let before = uri.split(['?', '#']).next().unwrap_or_default();
    before
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(uri)
}

/// What a content block carries beside words: none for words and sound.
pub fn handed_of(content: &ContentBlock) -> Option<Handed> {
    match content {
        // Claude Code sends a picture it only has the address of with no bytes: it is a link to it.
        ContentBlock::Image(image) if image.data.is_empty() => {
            let uri = image.uri.as_deref().filter(|uri| !uri.is_empty())?;
            Some(Handed::Link {
                uri: uri.to_owned(),
                name: name_of(uri).to_owned(),
                title: None,
                mime_type: Some(image.mime_type.clone()).filter(|kind| !kind.is_empty()),
                size: None,
            })
        }
        ContentBlock::Image(image) => Some(Handed::Image {
            data: image.data.clone(),
            mime_type: image.mime_type.clone(),
            uri: image.uri.clone(),
        }),
        ContentBlock::ResourceLink(link) => Some(Handed::Link {
            uri: link.uri.clone(),
            name: link.name.clone(),
            title: link.title.clone(),
            mime_type: link.mime_type.clone(),
            size: link.size,
        }),
        ContentBlock::Resource(resource) => match &resource.resource {
            EmbeddedResourceResource::TextResourceContents(held) => Some(Handed::Embedded {
                uri: held.uri.clone(),
                mime_type: held.mime_type.clone(),
                text: Some(held.text.clone()),
                blob: None,
            }),
            EmbeddedResourceResource::BlobResourceContents(held) => Some(Handed::Embedded {
                uri: held.uri.clone(),
                mime_type: held.mime_type.clone(),
                text: None,
                blob: Some(held.blob.clone()),
            }),
            _ => None,
        },
        _ => None,
    }
}

/// What a diff changes, as a digest: the same text before and after gives the same digest, and nothing of the text can be
/// read back from it. Claude Code's adapter leaves an edit's text out of its input for a client that asks as Althar does,
/// so the diff is all that tells two edits to a file apart.
pub fn change_of(old: Option<&str>, new: &str) -> String {
    let mut digest = sha256(&stringify(&json!([old, new])));
    digest.truncate(16);
    digest
}

fn content_of(content: &[acp::ToolCallContent]) -> Vec<ToolContent> {
    let held = |entry: &acp::ToolCallContent| {
        Some(match entry {
            acp::ToolCallContent::Content(entry) => match text_of(&entry.content) {
                Some(text) => ToolContent::Held(Held::Text {
                    text: text.to_owned(),
                }),
                None => ToolContent::Handed(handed_of(&entry.content)?),
            },
            acp::ToolCallContent::Diff(diff) => ToolContent::Held(Held::Diff {
                path: diff.path.to_string_lossy().into_owned(),
                created: diff.old_text.is_none(),
                change: change_of(diff.old_text.as_deref(), &diff.new_text),
            }),
            acp::ToolCallContent::Terminal(terminal) => ToolContent::Held(Held::Terminal {
                terminal_id: terminal.terminal_id.to_string(),
            }),
            _ => return None,
        })
    };
    content.iter().filter_map(held).collect()
}

fn locations_of(locations: &[acp::ToolCallLocation]) -> Vec<ToolLocation> {
    locations
        .iter()
        .map(|location| ToolLocation {
            path: location.path.to_string_lossy().into_owned(),
            line: location.line,
        })
        .collect()
}

/// What a tool call's `_meta` says of its command's terminal, where it says anything.
pub fn terminal_of(meta: Option<&Fields>) -> Option<TerminalReport> {
    let meta = meta?;
    let chunk =
        fields(meta.get("terminal_output_delta")).or_else(|| fields(meta.get("terminal_output")));
    let output = chunk
        .and_then(|chunk| filled(chunk.get("data")))
        .map(str::to_owned);
    let exit = fields(meta.get("terminal_exit")).map(|ended| TerminalExit {
        code: ended.get("exit_code").and_then(|code| match code {
            Value::Number(code) => Some(code.clone()),
            _ => None,
        }),
        signal: ended
            .get("signal")
            .and_then(Value::as_str)
            .map(str::to_owned),
    });
    (output.is_some() || exit.is_some()).then_some(TerminalReport { output, exit })
}

/// What a turn used, as its answer says: none where it leaves out what every turn has.
pub fn normalize_usage(usage: Option<&Value>) -> Option<TokenUsage> {
    let usage = fields(usage)?;
    let count = |key: &str| -> Option<Number> { usage.get(key)?.as_number().cloned() };
    Some(TokenUsage {
        input_tokens: count("inputTokens")?,
        output_tokens: count("outputTokens")?,
        total_tokens: count("totalTokens")?,
        thought_tokens: count("thoughtTokens"),
        cached_read_tokens: count("cachedReadTokens"),
        cached_write_tokens: count("cachedWriteTokens"),
    })
}

/// Whether a message is the agent's answer: Codex says of each one whether it is its final answer or commentary on the
/// way, and codex-acp passes that on to an AIR client, as Althar is, on each of its chunks from the first. Claude Code and
/// OpenCode don't say.
pub fn answer_of(meta: Option<&Fields>) -> Option<bool> {
    match air_of(meta)?.get("phase")?.as_str()? {
        "final_answer" => Some(true),
        "commentary" => Some(false),
        _ => None,
    }
}

/// What a call, or an update of one, says beside what each says its own way.
fn says_of(
    title: Option<&str>,
    kind: Option<acp::ToolKind>,
    input: Option<&Value>,
    meta: Option<&Fields>,
    // Only a call's own input is read for the server it calls, never an update's.
    called: Option<&Value>,
) -> Says {
    let titled = title.unwrap_or_default();
    // A call to one of the person's servers, Althar's page tools too, stays theirs: never a web call, whatever it reads.
    let theirs = any_mcp_call_of(titled, meta, called).is_some();
    Says {
        locations: None,
        content: None,
        terminal: terminal_of(meta),
        skill: skill_loaded_by(title, input, meta),
        mcp: mcp_call_of(titled, meta, called),
        server: server_of_call(titled, meta),
        web: (!theirs)
            .then(|| web_call_of(kind, input, meta, title))
            .flatten(),
        sub_agent: sub_agent_of(titled, input, meta),
        parent: parent_of(meta),
    }
}

/// A tool call as it starts. `raw` tells a list the agent left out from an empty one, which the schema reads alike.
fn call_of(call: acp::ToolCall, raw: Option<&Fields>) -> SessionEvent {
    let given = |key: &str| raw.is_some_and(|raw| raw.contains_key(key));
    let (title, input, meta) = (&call.title, call.raw_input.as_ref(), call.meta.as_ref());
    let says = Says {
        locations: given("locations").then(|| locations_of(&call.locations)),
        content: given("content").then(|| content_of(&call.content)),
        ..says_of(Some(title), Some(call.kind), input, meta, input)
    };
    SessionEvent::ToolCall(Box::new(ToolCall {
        tool_call_id: call.tool_call_id.to_string(),
        kind: call.kind,
        status: call.status,
        says,
        althar: althar_tool_of(title, meta, input),
        title: call.title,
        raw_input: call.raw_input,
        raw_output: call.raw_output,
    }))
}

fn update_of(update: acp::ToolCallUpdate) -> SessionEvent {
    let said = update.fields;
    let (title, input) = (said.title.as_deref(), said.raw_input.as_ref());
    let says = Says {
        locations: said.locations.as_deref().map(locations_of),
        content: said.content.as_deref().map(content_of),
        ..says_of(title, said.kind, input, update.meta.as_ref(), None)
    };
    SessionEvent::ToolCallUpdate(Box::new(ToolCallUpdate {
        tool_call_id: update.tool_call_id.to_string(),
        status: said.status,
        says,
        title: said.title,
        raw_input: said.raw_input,
        raw_output: said.raw_output,
    }))
}

fn usage_of(update: acp::UsageUpdate) -> SessionEvent {
    let said = update
        .meta
        .as_ref()
        .and_then(|meta| meta.get("_claude/rateLimit"));
    let windows = claude_rate_limit_windows(said);
    // Althar's patch of Claude Code's adapter sends a rate limit before the session has a context figure, with 0 for it: a
    // context is never empty once the agent has asked its model, so that 0 is no figure, and the meter and the handover
    // check keep theirs.
    if !windows.is_empty() && update.used == 0 {
        return SessionEvent::PlanWindows { windows };
    }
    SessionEvent::ContextUsage {
        used: update.used,
        size: update.size,
        cost: update.cost.map(|cost| Cost {
            amount: cost.amount,
            currency: cost.currency,
        }),
        plan_windows: (!windows.is_empty()).then_some(windows),
    }
}

fn notice_of(notice: acp::Notice) -> SessionEvent {
    let server = server_status_of(notice.meta.as_ref());
    SessionEvent::Notice {
        severity: on_the_wire(&notice.severity),
        title: notice.title,
        description: notice.description,
        // In Claude Code's own `_meta.claudeCode`, so a server Claude Code keeps.
        server: server.map(|(name, status)| ServerNotice {
            name,
            status,
            keeper: "claude",
        }),
    }
}

fn compaction_of(update: acp::CompactionUpdate) -> Option<SessionEvent> {
    let status = match update.status {
        acp::CompactionStatus::InProgress => CompactionStatus::InProgress,
        acp::CompactionStatus::Completed => CompactionStatus::Completed,
        acp::CompactionStatus::Failed => CompactionStatus::Failed,
        acp::CompactionStatus::Cancelled => CompactionStatus::Cancelled,
        _ => return None,
    };
    let summary = update.summary.take().unwrap_or_default();
    let summary: String = summary.iter().filter_map(text_of).collect();
    Some(SessionEvent::Compaction {
        compaction_id: update.compaction_id.to_string(),
        status,
        summary: Some(summary).filter(|summary| !summary.is_empty()),
        error: update.error.take(),
    })
}

/// What an update the schema reads is; none where Althar has nothing it is.
fn known(update: SessionUpdate, raw: Option<&Fields>) -> Option<SessionEvent> {
    Some(match update {
        SessionUpdate::AgentMessageChunk(chunk) => {
            let message_id = chunk.message_id.map(|id| id.to_string());
            match text_of(&chunk.content) {
                Some(text) => SessionEvent::AgentMessage {
                    text: text.to_owned(),
                    message_id,
                    answer: answer_of(chunk.meta.as_ref()),
                },
                None => SessionEvent::AgentContent {
                    content: handed_of(&chunk.content)?,
                    message_id,
                },
            }
        }
        SessionUpdate::AgentThoughtChunk(chunk) => SessionEvent::AgentThought {
            text: text_of(&chunk.content)?.to_owned(),
        },
        SessionUpdate::ToolCall(call) => call_of(call, raw),
        SessionUpdate::ToolCallUpdate(update) => update_of(update),
        SessionUpdate::Plan(plan) => SessionEvent::Plan {
            entries: plan
                .entries
                .iter()
                .map(|entry| PlanEntry {
                    content: entry.content.clone(),
                    status: on_the_wire(&entry.status),
                })
                .collect(),
        },
        SessionUpdate::UsageUpdate(update) => usage_of(update),
        SessionUpdate::ConfigOptionUpdate(update) => SessionEvent::OptionsChanged {
            options: normalize_options(&update.config_options),
        },
        SessionUpdate::CurrentModeUpdate(update) => SessionEvent::ModeChanged {
            mode_id: update.current_mode_id.to_string(),
            by_agent: true,
        },
        // A title that says nothing is no notice's.
        SessionUpdate::Notice(notice) if !notice.title.is_empty() => notice_of(notice),
        SessionUpdate::AvailableCommandsUpdate(update) => {
            let said = &update.available_commands;
            SessionEvent::CommandsSeen {
                commands: commands_among(said.iter().map(|one| {
                    let description = Some(one.description.as_str());
                    (one.name.as_str(), description, one.meta.as_ref())
                })),
                skills: skills_among(
                    said.iter()
                        .map(|one| (one.name.as_str(), one.meta.as_ref())),
                ),
            }
        }
        SessionUpdate::CompactionUpdate(update) => compaction_of(update)?,
        SessionUpdate::CompactionSummaryChunk(chunk) => SessionEvent::CompactionSummary {
            text: text_of(&chunk.content)?.to_owned(),
            compaction_id: chunk.compaction_id.to_string(),
        },
        _ => return None,
    })
}

/// What an update is inside Althar. One that isn't ACP's, or that it doesn't know, is kept as it came.
pub fn normalize(update: Value) -> SessionEvent {
    let read = SessionUpdate::deserialize(&update).ok();
    if let Some(event) = read.and_then(|read| known(read, update.as_object())) {
        return event;
    }
    let name = match update.get("sessionUpdate") {
        Some(Value::String(name)) => name.clone(),
        Some(other) => stringify(other),
        None => "undefined".to_owned(),
    };
    SessionEvent::Other {
        update: name,
        raw: update,
    }
}
