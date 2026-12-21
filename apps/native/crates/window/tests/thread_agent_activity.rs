//! `tests/renderer/shared/thread/agentActivity.test.tsx`: what an agent does beyond the repository, as the thread has it: a
//! web search and a page it read, from outside the repository; a sub-agent, with the calls it made under it and what it
//! reported back; its context compacted, a line that opens to the summary it kept; and the person stopping its turn. Where
//! an agent says none of these, its calls are the calls they were.
//!
//! The test renders `ThreadBlocks`; what is ported is what its blocks hold, and what only a view can check is listed: that
//! the web call shows its host and path apart and a link out (`shows a search and a page read…`, `opens a page read to
//! where it is…`), the MCP row's server name and its `DEV-25` as a link, the sub-agents list and its `Explore · 1 call`
//! row opening to the report's markdown, that a refused sub-agent has no row of its own (its `Sub-agents` list is
//! empty), that the compaction's row is a button with `aria-expanded`, and that a call with no web, sub-agent or MCP is
//! drawn as an ordinary row (`queryByRole('list', { name: 'Sub-agents' })`).

mod thread_fixtures;

use althar_contract::{ThreadItem, ToolCallItemContentWeb};
use althar_window::shared::items::model::id_of;
use althar_window::shared::thread::blocks::{Block, ThreadSource, blocks_of};
use althar_window::shared::thread::lines::fold_lines::{LineMore, fold_lines, words_of};
use althar_window::shared::thread::model::{ToolKind, ToolState};
use althar_window::shared::thread::parts::{Part, ToolPart, nested};
use althar_window::shared::thread::rounds::{RoundBlock, rounds_of};
use indexmap::IndexMap;
use serde_json::{Value, json};
use thread_fixtures::*;

fn at(_: &str) -> String {
    "just now".to_owned()
}

fn blocks(thread: &[ThreadItem], running: bool) -> Vec<Block> {
    let source = ThreadSource {
        items: thread,
        turn_running: running,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    };
    blocks_of(&source, &IndexMap::new(), &at, NOW)
}

fn parts_of(thread: &[ThreadItem], running: bool) -> Vec<Part> {
    blocks(thread, running)
        .iter()
        .find_map(|block| block.as_turn().map(|turn| turn.parts.clone()))
        .unwrap_or_default()
}

fn tools(parts: &[Part]) -> Vec<ToolPart> {
    parts
        .iter()
        .filter_map(|part| part.as_tool().cloned())
        .collect()
}

fn search(query: &str, status: &str) -> ThreadItem {
    tool(json!({
        "title": format!("Search \"{query}\""), "toolKind": "fetch", "status": status,
        "web": { "action": "search", "query": query },
    }))
}

fn page(url: &str) -> ThreadItem {
    tool(json!({
        "title": format!("Fetch {url}"), "toolKind": "fetch", "status": "completed",
        "web": { "action": "fetch", "url": url },
    }))
}

fn sub_agent(status: &str, said: Option<&str>) -> ThreadItem {
    let mut agent = json!({ "label": "Find the readers", "type": "Explore" });
    if let Some(said) = said {
        agent["said"] = json!(said);
    }
    tool(
        json!({ "title": "Find the readers", "toolKind": "think", "status": status, "subAgent": agent }),
    )
}

fn compaction(status: &str, extra: Value, span: Option<&str>) -> ThreadItem {
    let mut compaction = json!({ "status": status });
    for (key, value) in extra.as_object().into_iter().flatten() {
        compaction[key] = value.clone();
    }
    notice(
        json!({
            "source": "runtime", "role": "compacted", "title": "Context compacted.", "description": span,
            "compaction": compaction,
        }),
        None,
    )
}

fn interrupted() -> ThreadItem {
    notice(
        json!({ "source": "runtime", "role": "interrupted", "title": "Interrupted by you." }),
        None,
    )
}

#[test]
fn a_web_call_as_its_turn_has_it_is_a_search_by_its_query_or_a_page_read_by_where_it_is_whatever_kind_its_agent_gave_it()
 {
    let found = tools(&parts_of(
        &[
            search("acp compaction", "completed"),
            page("https://effect.website/docs"),
        ],
        false,
    ));
    let (searched, read) = (&found[0], &found[1]);
    assert_eq!(
        (searched.tool_kind, searched.verb.as_str()),
        (ToolKind::Search, "Searched")
    );
    let Some(ToolCallItemContentWeb::Search(web)) = &searched.web else {
        panic!("a search")
    };
    assert_eq!(web.query, "acp compaction");
    assert_eq!(
        (read.tool_kind, read.verb.as_str(), read.target.as_str()),
        (ToolKind::Fetch, "Fetched", "https://effect.website/docs")
    );
}

#[test]
fn a_web_call_as_its_turn_has_it_says_what_it_searches_for_while_it_runs() {
    let found = tools(&parts_of(&[search("acp compaction", "in_progress")], true));
    let searching = &found[0];
    assert_eq!(
        (
            searching.verb.as_str(),
            searching.target.as_str(),
            searching.state
        ),
        (
            "Searching",
            "the web for “acp compaction”",
            ToolState::Running
        )
    );
}

fn ids(calls: &[ToolPart]) -> Vec<&str> {
    calls.iter().map(|call| call.id.as_str()).collect()
}

#[test]
fn a_sub_agent_as_its_turn_has_it_has_the_calls_it_made_under_it_in_order_out_of_the_turns_own_steps()
 {
    let agent = sub_agent("in_progress", None);
    let agent_id = id_of(&agent).to_owned();
    let first = tool(json!({ "title": "Read a.ts", "parent": agent_id }));
    let own = tool(json!({ "title": "Read b.ts" }));
    let second = tool(json!({ "title": "Read c.ts", "parent": agent_id }));
    let found = tools(&parts_of(
        &[agent.clone(), first.clone(), own.clone(), second.clone()],
        true,
    ));
    assert_eq!(ids(&found), [id_of(&agent), id_of(&own)]);
    let under = &found[0].sub_agent.as_ref().unwrap().calls;
    assert_eq!(ids(under), [id_of(&first), id_of(&second)]);
    assert_eq!(
        (
            found[0].tool_kind,
            found[0].verb.as_str(),
            found[0].target.as_str()
        ),
        (ToolKind::Agent, "Starting", "Find the readers")
    );
}

#[test]
fn a_sub_agent_as_its_turn_has_it_keeps_a_sub_agents_own_sub_agents_calls_under_it() {
    let agent = sub_agent("in_progress", None);
    let inner = tool(json!({
        "title": "Look deeper", "toolKind": "think", "parent": id_of(&agent), "subAgent": { "label": "Look deeper" },
    }));
    let deep = tool(json!({ "title": "Read d.ts", "parent": id_of(&inner) }));
    let found = tools(&parts_of(
        &[agent.clone(), inner.clone(), deep.clone()],
        true,
    ));
    assert_eq!(ids(&found), [id_of(&agent)]);
    let under = &found[0].sub_agent.as_ref().unwrap().calls[0];
    assert_eq!(under.id, id_of(&inner));
    assert_eq!(
        ids(&under.sub_agent.as_ref().unwrap().calls),
        [id_of(&deep)]
    );
}

fn count(calls: &[ToolPart]) -> usize {
    calls
        .iter()
        .map(|call| {
            1 + call
                .sub_agent
                .as_ref()
                .map_or(0, |agent| count(&agent.calls))
        })
        .sum()
}

#[test]
fn a_sub_agent_as_its_turn_has_it_keeps_every_call_of_a_chain_of_sub_agents_however_deep_and_leaves_calls_that_name_each_other_in_a_ring_where_they_are()
 {
    let mut made: Vec<ThreadItem> = Vec::new();
    for i in 0..10 {
        let mut content = json!({
            "title": format!("Look {i}"), "toolKind": "think", "subAgent": { "label": format!("Look {i}") },
        });
        if let Some(parent) = made.last() {
            content["parent"] = json!(id_of(parent));
        }
        made.push(tool(content));
    }
    let deep = tools(&parts_of(&made, true));
    assert_eq!(ids(&deep), [id_of(&made[0])]);
    assert_eq!(count(&deep), 10);
    // Two sub-agents that say each is the other's, and one under itself: each stays where it is.
    let a = tool(json!({ "title": "A", "toolKind": "think", "subAgent": { "label": "A" } }));
    let b = tool(json!({
        "title": "B", "toolKind": "think", "subAgent": { "label": "B" }, "parent": id_of(&a),
    }));
    let ringed = with(&a, json!({ "content": { "parent": id_of(&b) } }));
    let single = tool(json!({ "title": "C", "toolKind": "think", "subAgent": { "label": "C" } }));
    let own = with(&single, json!({ "content": { "parent": id_of(&single) } }));
    assert_eq!(count(&tools(&parts_of(&[ringed, b, own], true))), 3);
}

#[test]
fn a_sub_agent_as_its_turn_has_it_leaves_a_call_whose_sub_agent_isnt_in_the_turn_where_it_is() {
    let lost = tool(json!({ "title": "Read a.ts", "parent": "gone" }));
    let kept = nested(parts_of(std::slice::from_ref(&lost), false));
    assert_eq!(
        kept.iter().map(Part::id).collect::<Vec<_>>(),
        [id_of(&lost)]
    );
}

#[test]
fn a_compaction_and_a_stop_as_the_thread_has_them_are_lines_of_their_own_between_turns_the_compaction_with_its_summary_and_how_far_it_took_the_context()
 {
    let thread = [
        says("Working."),
        compaction(
            "completed",
            json!({ "summary": "We were fixing the retry." }),
            Some("412k → 38k tokens"),
        ),
        says("Carrying on."),
        interrupted(),
    ];
    let drawn = blocks(&thread, false);
    assert_eq!(
        drawn.iter().map(Block::kind).collect::<Vec<_>>(),
        ["turn", "compacted", "turn", "interrupted"]
    );
    let Block::Compacted(compacted) = &drawn[1] else {
        panic!("compacted")
    };
    assert_eq!(compacted.status.as_str(), "completed");
    assert_eq!(
        compacted.summary.as_deref(),
        Some("We were fixing the retry.")
    );
    assert_eq!(compacted.span.as_deref(), Some("412k → 38k tokens"));
}

#[test]
fn a_compaction_and_a_stop_as_the_thread_has_them_stand_between_a_tasks_rounds_too() {
    let thread = [
        says("Working."),
        compaction("completed", json!({}), None),
        interrupted(),
    ];
    let source = ThreadSource {
        items: &thread,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    };
    let rounds = rounds_of(&source, &IndexMap::new(), &at, NOW);
    let kinds: Vec<&str> = rounds
        .iter()
        .map(|block| match block {
            RoundBlock::Round(_) => "round",
            RoundBlock::Block(block) => block.kind(),
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["round", "compacted", "interrupted"]);
}

#[test]
fn drawn_in_the_thread_shows_a_search_and_a_page_read_from_outside_the_repository_and_one_still_running_as_the_call_it_is()
 {
    let found = tools(&parts_of(
        &[
            search("acp compaction", "completed"),
            page("https://effect.website/docs/schema"),
            search("effect layers", "in_progress"),
        ],
        true,
    ));
    assert_eq!(
        found
            .iter()
            .map(|call| (call.verb.as_str(), call.target.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Searched", "the web for “acp compaction”"),
            ("Fetched", "https://effect.website/docs/schema"),
            ("Searching", "the web for “effect layers”"),
        ]
    );
}

#[test]
fn drawn_in_the_thread_shows_a_call_to_an_mcp_server_by_the_server_and_what_its_tool_did() {
    let found = tools(&parts_of(
        &[tool(json!({
            "title": "mcp__linear__get_issue", "toolKind": "other",
            "mcp": { "server": "linear", "tool": "get_issue", "acts": false, "did": "Read DEV-25" },
        }))],
        false,
    ));
    let call = &found[0];
    assert_eq!(call.mcp.as_ref().unwrap().server, "linear");
    assert_eq!(
        (call.tool_kind, call.verb.as_str(), call.target.as_str()),
        (ToolKind::Mcp, "Read", "DEV-25")
    );
}

#[test]
fn drawn_in_the_thread_keeps_a_refused_sub_agent_the_call_it_is_saying_who_refused_it() {
    let found = tools(&parts_of(
        &[tool(json!({
            "title": "Task", "toolKind": "think", "status": "failed", "declined": true, "declinedBy": "rules",
            "declinedWhy": "Not in this folder", "subAgent": { "label": "Find the readers" },
        }))],
        false,
    ));
    assert_eq!(found[0].state, ToolState::Declined);
    assert_eq!(
        found[0].why.as_deref(),
        Some("Althar’s rules: Not in this folder")
    );
    assert_eq!(found[0].tool_kind, ToolKind::Agent);
}

fn fold(thread: &[ThreadItem]) -> Vec<Block> {
    fold_lines(blocks(thread, false), thread, None)
}

fn line_of(thread: &[ThreadItem]) -> (String, Option<LineMore>) {
    let folded = fold(thread);
    let lines = folded
        .iter()
        .find_map(|block| match block {
            Block::Lines(lines) => Some(lines),
            _ => None,
        })
        .expect("a line");
    (words_of(&lines.lines[0]), lines.lines[0].more.clone())
}

#[test]
fn drawn_in_the_thread_shows_a_compaction_as_a_line_that_opens_to_the_summary_it_kept() {
    let (words, more) = line_of(&[
        says("Working."),
        compaction(
            "completed",
            json!({ "summary": "We were fixing the retry." }),
            Some("412k → 38k tokens"),
        ),
    ]);
    assert_eq!(words, "Compacted the context · 412k → 38k tokens");
    assert_eq!(
        more,
        Some(LineMore::Summary {
            text: "We were fixing the retry.".to_owned()
        })
    );
}

#[test]
fn drawn_in_the_thread_says_a_compaction_under_way_one_that_failed_with_why_and_one_with_no_summary_has_nothing_to_open()
 {
    let (words, _) = line_of(&[compaction("in_progress", json!({}), None)]);
    assert_eq!(words, "Compacting the context");
    // One that failed stands in the open, as a block of its own, with why in the agent's words.
    let thread = [compaction(
        "failed",
        json!({ "error": "Prompt too long" }),
        None,
    )];
    let folded = fold(&thread);
    let Block::Compacted(failed) = &folded[0] else {
        panic!("a compaction that failed stays a block of its own")
    };
    assert_eq!(failed.status.as_str(), "failed");
    assert_eq!(failed.error.as_deref(), Some("Prompt too long"));
    let (words, more) = line_of(&[compaction("completed", json!({}), None)]);
    assert_eq!(words, "Compacted the context");
    assert_eq!(more, None);
}

#[test]
fn drawn_in_the_thread_says_where_the_person_interrupted_the_turn() {
    let drawn = blocks(&[says("Working."), interrupted()], false);
    assert!(matches!(drawn.last(), Some(Block::Interrupted { .. })));
}

#[test]
fn drawn_in_the_thread_shows_a_call_its_agent_said_none_of_this_of_as_the_call_it_is() {
    let found = tools(&parts_of(
        &[tool(json!({ "title": "websearch", "toolKind": "other" }))],
        false,
    ));
    let call = &found[0];
    assert_eq!(call.target, "websearch");
    assert!(call.web.is_none() && call.sub_agent.is_none() && call.mcp.is_none());
}
