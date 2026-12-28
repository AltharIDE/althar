//! What a tool call's events say of it beyond what it is, as its item keeps it: the MCP call it is, the web page or the
//! search, and the sub-agent. Their inputs and results themselves aren't kept (docs/architecture/07).

use std::collections::HashMap;

use althar_agents::connection::{Held, ToolCallUpdate, ToolContent, WebCall};
use althar_agents::servers::{McpCall, server_of_call};
use althar_kit::js::{self, patterns};
use althar_record::fields;
use althar_record::json::Json;
use althar_rules::json::Json as Asked;
use althar_rules::mcp::mcp_act_of;
use althar_rules::tools::phrase_of;
use serde::Deserialize;

use super::{json_of, word_of};
use crate::items::Content;

/// How long the words an MCP call posted are kept on its item: what it said, at a glance.
const WORDS_KEPT: usize = 600;

/// How much of what a sub-agent reported back is kept on its call: what it found, at a glance.
const REPORT_KEPT: usize = 600;

patterns! {
    // Where to see what a call did: the first web address its result names, a review's or a comment's.
    LINK = new(r#"https:\/\/[^\s"'<>)\\]+"#);
}

/// `{ ...under, ...over }`.
pub(super) fn over(under: &mut Json, fields: Json) {
    if let Json::Fields(fields) = fields {
        for (name, value) in fields {
            under.set_before(&name, value, &[]);
        }
    }
}

/// An object a call keeps under a name, to go on from; an empty one where it keeps none.
fn had(stored: Option<&Content>, name: &str) -> Json {
    let had = stored.and_then(|stored| stored.get(name));
    let object = had.filter(|had| matches!(had, Json::Fields(_)));
    object.cloned().unwrap_or(Json::Fields(Vec::new()))
}

/// The words in what a call holds.
pub(super) fn words_in(said: &ToolCallUpdate) -> Vec<&str> {
    let content = said.says.content.as_deref().unwrap_or_default();
    let words = content.iter().filter_map(|entry| match entry {
        ToolContent::Held(Held::Text { text }) => Some(text.as_str()),
        _ => None,
    });
    words.collect()
}

fn status_of(said: &ToolCallUpdate) -> Option<String> {
    said.status.as_ref().map(word_of)
}

/// What a call to one of the person's MCP servers did (ADR-097): its server and tool, whether it acts, in a few words, the
/// words it posted and where to see it, read from its result.
pub(super) fn mcp_kept(said: &ToolCallUpdate, stored: Option<&Content>) -> Option<Json> {
    let mut kept = had(stored, "mcp");
    let known = || {
        let (server, tool) = (kept.text_of("server")?, kept.text_of("tool")?);
        Some(McpCall {
            server: server.to_owned(),
            tool: tool.to_owned(),
        })
    };
    let call = said.says.mcp.clone().or_else(known)?;
    let act = said.raw_input.as_ref().map(|input| {
        let input = Asked::deserialize(input).unwrap_or_default();
        let call = althar_rules::request::McpCall {
            server: call.server.clone(),
            tool: call.tool.clone(),
        };
        mcp_act_of(&call, Some(&input))
    });
    let link = said.raw_output.as_ref().and_then(|output| {
        let text = match output {
            serde_json::Value::String(text) => text.clone(),
            other => Json::from(other.clone()).text(),
        };
        let (from, to) = LINK.find(&text)?;
        text.get(from..to).map(str::to_owned)
    });
    kept.set_before("server", call.server.as_str(), &[]);
    kept.set_before("tool", call.tool.as_str(), &[]);
    match act {
        Some(act) => {
            kept.set_before("acts", act.acts, &[]);
            kept.set_before("did", act.done, &[]);
            if let Some(words) = act.words {
                kept.set_before("words", js::slice_to(&words, WORDS_KEPT), &[]);
            }
        }
        None if kept.get("acts").is_none() => {
            kept.set_before("acts", false, &[]);
            kept.set_before("did", phrase_of(&call.server, &call.tool), &[]);
        }
        None => {}
    }
    if let Some(link) = link {
        kept.set_before("link", link, &[]);
    }
    Some(kept)
}

/// What a sub-agent's call keeps: what it was asked, its kind and model, and, once it ended, the start of what it reported
/// back. Its prompt itself isn't kept.
pub(super) fn sub_agent_kept(said: &ToolCallUpdate, stored: Option<&Content>) -> Option<Json> {
    let known = stored.is_some_and(|stored| stored.get("subAgent").is_some());
    if said.says.sub_agent.is_none() && !known {
        return None;
    }
    let ended = matches!(status_of(said).as_deref(), Some("completed" | "failed"));
    let report = if ended {
        js::trim(&words_in(said).join("\n")).to_owned()
    } else {
        String::new()
    };
    // What it was asked, as the agent last said it; a label that only stands in for it (`guessed`) never replaces one it
    // had.
    let had = had(stored, "subAgent");
    let mut now = said
        .says
        .sub_agent
        .as_ref()
        .map_or(Json::Fields(Vec::new()), json_of);
    let guessed = said
        .says
        .sub_agent
        .as_ref()
        .is_none_or(|one| one.guessed == Some(true));
    now.remove("guessed");
    let mut kept = if guessed {
        over(&mut now, had);
        now
    } else {
        let mut kept = had;
        over(&mut kept, now);
        kept
    };
    if !report.is_empty() {
        let said = if js::length(&report) > REPORT_KEPT {
            format!("{}…", js::slice_to(&report, REPORT_KEPT - 1))
        } else {
            report
        };
        kept.set_before("said", said, &[]);
    }
    Some(kept)
}

/// A web call as it stands: a search an update says no query of keeps the query it had.
pub(super) fn web_kept(said: &ToolCallUpdate, stored: Option<&Content>) -> Option<Json> {
    let web = said.says.web.as_ref()?;
    let empty = matches!(web, WebCall::Search { query } if query.is_empty());
    let had = had(stored, "web");
    let searched = had.text_of("action") == Some("search")
        && had.text_of("query").is_some_and(|query| !query.is_empty());
    (!(empty && searched)).then(|| json_of(web))
}

/// A call to a server that was down, once it failed: which, and how, for the thread to say under it.
pub(super) fn server_down(
    said: &ToolCallUpdate,
    servers: &mut HashMap<String, String>,
    down: &HashMap<String, &'static str>,
    lead_id: Option<&str>,
) -> Option<Json> {
    if let Some(server) = &said.says.server {
        servers.insert(said.tool_call_id.clone(), server.clone());
    }
    let named = said.says.server.clone();
    let name = named
        .or_else(|| servers.get(&said.tool_call_id).cloned())
        .or_else(|| server_of_call(said.title.as_deref().unwrap_or_default(), None))?;
    let how = *down.get(&name)?;
    (status_of(said).as_deref() == Some("failed"))
        .then(|| fields! { "name" => name, "down" => how, "agentId" if lead_id })
}
