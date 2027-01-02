//! A thread's items as screens show them (packages/runtime/src/read/queries/items.ts, `itemOf`): each kind with its own
//! content, as the contract has it, from what the store keeps of it.
//!
//! What an older release kept is read as the TypeScript's schemas read it (packages/runtime/src/store/threads/
//! itemContent.ts): a field of another shape is absent, and a list goes without an entry of another shape. So a content is
//! read here field by field from its JSON, put together as the contract's, and held to the contract's type at the end.

pub(crate) mod handed;
mod rows;
pub(crate) mod shown;

use althar_record::json::Json;
use althar_rt_store::ReadError;
use althar_rt_store::tools::calls;
use althar_rules::shell::short_command;
use althar_rules::tools::phrase_of;
use althar_wire::generated::{
    AllowedBy, AnsweredFrom, AttachedFile, CheckLogShown, FieldAnswer, GalleryUpdate,
    NoticeItemContentLink, NoticeItemContentOffer, NoticeItemContentStep, ReviewInstructions,
    ThreadItem, Unfurl,
};
use serde_json::{Map, Value, json};

use crate::automations;
use crate::calls::question_of;
use crate::change::{PRODUCTS, change_of};
use crate::json::{decoded, is_true, parse, text, text_or_none, text_or_null};
use crate::nulls::SaysNulls as _;
pub use rows::{ItemRow, Where, item_rows};
pub use shown::{item_shown, shown};

type Object = Map<String, Value>;

/// A key's value, unless it is null.
fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|found| !found.is_null())
}

/// A key's text, unless it is empty.
fn said<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    text_or_none(value, key).filter(|text| !text.is_empty())
}

fn number_or_null(value: &Value, key: &str) -> Value {
    crate::change::number(value, key)
}

/// Puts a key where there is something to say.
fn put(object: &mut Object, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        object.insert(key.to_owned(), value.into());
    }
}

/// Puts `true`, or nothing.
fn put_true(object: &mut Object, key: &str, is: bool) {
    put(object, key, is.then_some(true));
}

/// A text where it is one of `known`, else `or`.
fn one_of<'a>(value: &'a Value, key: &str, known: &[&str], or: &'a str) -> &'a str {
    text_or_none(value, key)
        .filter(|text| known.contains(text))
        .unwrap_or(or)
}

/// The entries of a list the contract reads as `T`.
fn those<T: serde::de::DeserializeOwned + serde::Serialize>(value: Option<&Value>) -> Vec<Value> {
    let reads = |one: &&Value| decoded::<T>(Some(one)).is_some();
    handed::entries(value)
        .iter()
        .filter(reads)
        .cloned()
        .collect()
}

/// A list the contract reads whole as `T`s, or none of it.
fn all<T: serde::de::DeserializeOwned + serde::Serialize>(value: Option<&Value>) -> Vec<Value> {
    let read = those::<T>(value);
    if read.len() == handed::entries(value).len() {
        read
    } else {
        Vec::new()
    }
}

/// A stored item as the contract has it, or none for a kind the thread keeps for Althar, or a card that doesn't read.
/// A task's card isn't read here: it is worked out from the task.
pub fn item_of(row: &ItemRow) -> Result<Option<ThreadItem>, ReadError> {
    let kept = parse(&row.content);
    let content = match row.kind.as_str() {
        "user_message" => Some(user_message(row, &kept)),
        "agent_message" | "agent_thought" => Some(agent_text(&kept)),
        "tool_call" => Some(tool_call(row, &kept)),
        "plan" => Some(plan(&kept)),
        "notice" => notice(&kept),
        "step_result" => Some(step_result(&kept)?),
        "pictures" => Some(json!({ "pictures": handed::shown_of(kept.get("pictures")) })),
        "canvas" => Some(canvas(&kept)),
        "artifact" => Some(json!({
            "taskId": text(&kept, "taskId"),
            "threadId": text(&kept, "threadId"),
            "projectId": text(&kept, "projectId"),
            "title": text(&kept, "title"),
            "version": number_or_null(&kept, "version"),
        })),
        "question" => Some(question(row, &kept)),
        "arrival" => arrival(&kept),
        "run" => Some(run(&kept)),
        "setup" => Some(setup(&kept)),
        "issue_draft" | "review_draft" | "issue_changes" | "automation" | "push_request"
        | "task_ask" | "setting" | "model_move" | "merge_line" => return Ok(card(row, kept)),
        _ => None,
    };
    let Some(content) = content else {
        return Ok(None);
    };
    let run = (row.kind == "run").then(|| content.clone());
    let item = said_as(row, content);
    let mut item: ThreadItem = serde_json::from_value(item)
        .map_err(|error| ReadError::unreadable(format!("the {} {}", row.kind, row.id), error))?;
    if let (Some(run), ThreadItem::RunItem(item)) = (run, &mut item) {
        item.content.say_nulls(&run);
    }
    Ok(Some(item))
}

/// An item of a kind Althar writes whole, as the contract's card: read whole, or left out.
fn card(row: &ItemRow, mut kept: Value) -> Option<ThreadItem> {
    let content = kept.as_object_mut()?;
    // A draft's revision is its row's, where the row is there to say it: a change that writes no card still moves it.
    if ["issue_draft", "review_draft"].contains(&row.kind.as_str()) {
        put(content, "revision", row.draft_revision);
    }
    // Where an automation stood before a change its card shows is kept for Undo, not for the window.
    if row.kind == "automation" {
        content.remove("wasState");
        // Its own rules, as a call's payload is held to them: a card that breaks one doesn't read.
        for key in ["definition", "was", "approved"] {
            if let Some(value) = content.get(key).filter(|value| !value.is_null()) {
                automations::definition(value.clone())?;
            }
        }
    }
    // Nor what a card's move is made with: the person presses it as it reads.
    if row.kind == "task_ask" {
        for key in ["heads", "attentionId", "answer"] {
            content.remove(key);
        }
    }
    let said = said_as(row, kept);
    let mut item: ThreadItem = decoded(Some(&said))?;
    let content = &said["content"];
    match &mut item {
        ThreadItem::ReviewDraftItem(item) => item.content.say_nulls(content),
        ThreadItem::IssueDraftItem(item) => item.content.say_nulls(content),
        ThreadItem::IssueChangesItem(item) => item.content.say_nulls(content),
        _ => {}
    }
    Some(item)
}

fn said_as(row: &ItemRow, content: Value) -> Value {
    let mut item = Object::new();
    put(&mut item, "id", Some(row.id.as_str()));
    put(&mut item, "sequence", Some(row.sequence));
    put(&mut item, "agentId", Some(row.agent_id.clone()));
    put(&mut item, "model", row.model.as_deref());
    put(&mut item, "createdAt", Some(row.created_at.as_str()));
    put(&mut item, "turn", row.delivery_id.as_deref());
    put(&mut item, "kind", Some(row.kind.as_str()));
    put(&mut item, "content", Some(content));
    if row.kind == "user_message" {
        put(&mut item, "input", Some(input(row)));
    }
    Value::Object(item)
}

/// How a message of the person's stands on its way to its agent; null for one that isn't an input.
fn input(row: &ItemRow) -> Value {
    let Some(state) = row.input_state.as_deref() else {
        return Value::Null;
    };
    let mut input = Object::new();
    put(&mut input, "state", Some(state));
    let interrupting = row.disposition.as_deref() == Some("interrupt_and_continue");
    put(&mut input, "interrupting", Some(interrupting));
    put_true(&mut input, "claimed", row.input_claimed);
    put_true(&mut input, "unsent", row.input_unsent);
    put_true(&mut input, "held", state == "queued" && row.input_held);
    put_true(&mut input, "dictated", row.dictated);
    Value::Object(input)
}

fn user_message(row: &ItemRow, kept: &Value) -> Value {
    let mut content = Object::new();
    put(&mut content, "text", Some(text(kept, "text")));
    put(
        &mut content,
        "links",
        Some(all::<Unfurl>(kept.get("links"))),
    );
    let pictures = handed::pictures_of(kept.get("pictures"));
    put(&mut content, "pictures", Some(pictures));
    put(
        &mut content,
        "files",
        Some(all::<AttachedFile>(kept.get("files"))),
    );
    let comments = handed::comments_of(&row.id, kept.get("comments"));
    put(&mut content, "comments", comments);
    Value::Object(content)
}

fn agent_text(kept: &Value) -> Value {
    let mut content = Object::new();
    put(&mut content, "text", Some(text(kept, "text")));
    let pictures = handed::pictures_of(kept.get("pictures"));
    put(&mut content, "pictures", Some(pictures));
    put(
        &mut content,
        "files",
        Some(handed::files_of(kept.get("files"))),
    );
    put(
        &mut content,
        "answer",
        kept.get("answer").and_then(Value::as_bool),
    );
    Value::Object(content)
}

/// The command line in a tool call's raw input, as a shell would read it, where it names one, as the store reads it.
pub fn command_in(raw_input: Option<&Value>) -> Option<String> {
    calls::command_in(&Json::from(raw_input?.clone()))
}

/// Where the person answered a call or a question, where their decision kept it.
fn answered_from(row: &ItemRow) -> Option<Value> {
    let from = parse(row.answered_from.as_deref()?);
    decoded::<AnsweredFrom>(Some(&from)).map(|_| from)
}

fn tool_call(row: &ItemRow, kept: &Value) -> Value {
    let command = command_in(kept.get("rawInput"));
    let label = command.as_deref().map(short_command);
    let label = label.filter(|label| Some(label) != command.as_ref());
    let rejected = row.decision.as_deref() == Some("reject");
    let allowed = (row.decision.as_deref() == Some("allow"))
        .then(|| parse(row.rule.as_deref().unwrap_or("")))
        .and_then(|rules| all::<AllowedBy>(Some(&rules)).into_iter().next());
    let locations: Vec<Value> = handed::entries(kept.get("locations"))
        .iter()
        .filter_map(|at| {
            let mut place = Object::new();
            put(&mut place, "path", Some(said(at, "path")?));
            put(
                &mut place,
                "line",
                at.get("line").filter(|line| line.is_number()).cloned(),
            );
            Some(Value::Object(place))
        })
        .collect();
    let mut content = Object::new();
    put(&mut content, "title", Some(text(kept, "title")));
    put(
        &mut content,
        "toolKind",
        Some(said(kept, "kind").unwrap_or("other")),
    );
    put(
        &mut content,
        "status",
        Some(said(kept, "status").unwrap_or("pending")),
    );
    put(&mut content, "command", Some(command));
    put(&mut content, "label", label);
    put(&mut content, "locations", Some(locations));
    put(&mut content, "declined", Some(rejected));
    if rejected {
        put(&mut content, "declinedBy", row.decided_by.as_deref());
        let why = row.reason.as_deref().filter(|why| !why.is_empty());
        put(&mut content, "declinedWhy", why);
    }
    put(&mut content, "answeredFrom", answered_from(row));
    put_true(&mut content, "asks", row.asks);
    put(&mut content, "allowedBy", allowed);
    put(&mut content, "skill", kept.get("skill").and_then(skill_of));
    put(&mut content, "mcp", kept.get("mcp").and_then(mcp_of));
    put(&mut content, "web", kept.get("web").and_then(web_of));
    put(
        &mut content,
        "subAgent",
        kept.get("subAgent").and_then(sub_agent_of),
    );
    put(&mut content, "parent", said(kept, "parent"));
    let pictures = handed::pictures_of(kept.get("pictures"));
    put(&mut content, "pictures", Some(pictures));
    put(
        &mut content,
        "files",
        Some(handed::files_of(kept.get("files"))),
    );
    put(
        &mut content,
        "output",
        Some(handed::output_of(kept.get("output"))),
    );
    put(&mut content, "exit", Some(number_or_null(kept, "exit")));
    Value::Object(content)
}

fn skill_of(skill: &Value) -> Option<Value> {
    let names = strings(skill.get("names"));
    (!names.is_empty()).then(|| json!({ "names": names, "reported": is_true(skill, "reported") }))
}

/// What a call to one of the person's MCP servers did (ADR-097); nothing for any other call.
fn mcp_of(kept: &Value) -> Option<Value> {
    let (server, tool) = (said(kept, "server")?, said(kept, "tool")?);
    // What it did, in words: a read kept only the tool's own name, which reads as a phrase here.
    let did = said(kept, "did").filter(|did| *did != tool);
    let mut mcp = Object::new();
    put(&mut mcp, "server", Some(server));
    put(&mut mcp, "tool", Some(tool));
    put(&mut mcp, "acts", Some(is_true(kept, "acts")));
    let did = did.map_or_else(|| phrase_of(server, tool), ToOwned::to_owned);
    put(&mut mcp, "did", Some(did));
    put(&mut mcp, "words", said(kept, "words"));
    let link = said(kept, "link").filter(|link| link.starts_with("https://"));
    put(&mut mcp, "link", link);
    Some(Value::Object(mcp))
}

/// A search on the web or a page read; nothing for anything else.
fn web_of(kept: &Value) -> Option<Value> {
    let url = text(kept, "url");
    match text(kept, "action") {
        "search" => Some(json!({ "action": "search", "query": text(kept, "query") })),
        "fetch" if url.starts_with("http://") || url.starts_with("https://") => {
            Some(json!({ "action": "fetch", "url": url }))
        }
        _ => None,
    }
}

/// A sub-agent the agent started.
fn sub_agent_of(kept: &Value) -> Option<Value> {
    let mut agent = Object::new();
    put(&mut agent, "label", Some(said(kept, "label")?));
    for key in ["type", "model", "said"] {
        put(&mut agent, key, said(kept, key));
    }
    Some(Value::Object(agent))
}

fn strings(value: Option<&Value>) -> Vec<&str> {
    let list = handed::entries(value).iter();
    list.filter_map(Value::as_str).collect()
}

fn plan(kept: &Value) -> Value {
    let entries = handed::entries(kept.get("entries")).iter();
    let entries: Vec<Value> = entries
        .filter(|entry| entry.is_object())
        .map(|entry| json!({ "content": text(entry, "content"), "status": text(entry, "status") }))
        .collect();
    json!({ "entries": entries })
}

fn notice(kept: &Value) -> Option<Value> {
    let (source, about) = (text(kept, "source"), text(kept, "about"));
    // Quota belongs in Plan usage, and blocking work keeps its actionable task state; but a handover to another model is
    // always said, where it happens: who ran out, who took over, until when (never a silent switch).
    if source == "runtime" && about == "limit" && !is_true(kept, "handover") {
        return None;
    }
    let (title, description) = (text(kept, "title"), text(kept, "description"));
    let role = text(kept, "role");
    let offer = kept.get("offer");
    // What older threads kept and nothing shows now: the agent's explanation of a refusal, which the refused call's own
    // row says; an offer of a preset, which its task's card says; what a lead's agent could see; what was said of another
    // task, news for the lead; the coordinator's receipt of a denial.
    let denied = title.starts_with("Denied ")
        && description.starts_with("By the coordinator:")
        && about == "permission";
    if title == "Resumed after a rejection."
        || offer.is_some_and(|offer| text(offer, "kind") == "preset")
        || role == "skills"
        || kept.get("situation").is_some()
        || denied
    {
        return None;
    }
    let mut content = Object::new();
    let source = if source == "runtime" {
        "runtime"
    } else {
        "agent"
    };
    put(&mut content, "source", Some(source));
    let severity = one_of(kept, "severity", &["error", "warning"], "info");
    put(&mut content, "severity", Some(severity));
    put(&mut content, "title", Some(title));
    put(
        &mut content,
        "description",
        Some(text_or_null(kept, "description")),
    );
    put(&mut content, "copy", kept.get("copy").and_then(copy_of));
    let roles = ["aside", "relayed", "folder", "compacted", "interrupted"];
    put(
        &mut content,
        "role",
        Some(role).filter(|role| roles.contains(role)),
    );
    if role == "compacted" {
        let compaction = kept.get("compaction").and_then(compaction_of);
        put(&mut content, "compaction", compaction);
    }
    put(&mut content, "failure", said(kept, "failure"));
    put(&mut content, "task", kept.get("task").and_then(linked_task));
    put(&mut content, "details", said(kept, "details"));
    let some = |list: Vec<Value>| Some(list).filter(|list| !list.is_empty());
    put(
        &mut content,
        "logs",
        some(those::<CheckLogShown>(kept.get("logs"))),
    );
    let links = those::<NoticeItemContentLink>(kept.get("links"));
    put(&mut content, "links", some(links));
    let step = kept.get("step");
    let step = step.filter(|step| decoded::<NoticeItemContentStep>(Some(step)).is_some());
    put(&mut content, "step", step.cloned());
    let offer = offer.filter(|offer| decoded::<NoticeItemContentOffer>(Some(offer)).is_some());
    let mut offer = offer.cloned();
    // What didn't come in from other tools is kept with the notice's title, which the notice alone says.
    if let Some(Value::Object(offer)) = &mut offer {
        offer.remove("title");
    }
    put(&mut content, "offer", offer);
    Some(Value::Object(content))
}

/// Which sentence a notice is, so a client says it in its own language; none where it names none.
fn copy_of(copy: &Value) -> Option<Value> {
    let mut named = Object::new();
    put(&mut named, "key", Some(text_or_none(copy, "key")?));
    let with = copy.get("with").and_then(Value::as_object);
    let with = with.filter(|with| with.values().all(Value::is_string));
    put(&mut named, "with", with.cloned());
    Some(Value::Object(named))
}

/// How a compaction stood.
fn compaction_of(kept: &Value) -> Option<Value> {
    let known = ["in_progress", "completed", "failed", "cancelled"];
    let mut compaction = Object::new();
    let status = text_or_none(kept, "status").filter(|status| known.contains(status))?;
    put(&mut compaction, "status", Some(status));
    put(&mut compaction, "summary", said(kept, "summary"));
    put(&mut compaction, "error", said(kept, "error"));
    Some(Value::Object(compaction))
}

fn linked_task(task: &Value) -> Option<Value> {
    let mut linked = Object::new();
    for key in ["taskId", "slug", "title", "threadId"] {
        put(&mut linked, key, Some(text_or_none(task, key)?));
    }
    Some(Value::Object(linked))
}

fn step_result(kept: &Value) -> Result<Value, ReadError> {
    let null = Value::Null;
    let change = kept.get("change").unwrap_or(&null);
    let change = change_of(change, text(change, "product"), false);
    let verdict = text_or_none(kept, "verdict");
    let findings = handed::entries(kept.get("findings")).iter().map(|finding| {
        let mut said_of = Object::new();
        let severity = one_of(finding, "severity", &["blocking", "major", "nit"], "minor");
        put(&mut said_of, "severity", Some(severity));
        put(&mut said_of, "file", Some(text_or_null(finding, "file")));
        put(&mut said_of, "line", Some(number_or_null(finding, "line")));
        put(&mut said_of, "claim", Some(text(finding, "claim")));
        put(&mut said_of, "title", said(finding, "title"));
        Value::Object(said_of)
    });
    let findings: Vec<Value> = findings.collect();
    let mut content = Object::new();
    let step = one_of(kept, "step", &["review", "settle", "publish"], "implement");
    put(&mut content, "step", Some(step));
    let round = field(kept, "round").filter(|round| round.is_number());
    put(
        &mut content,
        "round",
        Some(round.cloned().unwrap_or_else(|| json!(0))),
    );
    put(&mut content, "summary", Some(text(kept, "summary")));
    put(
        &mut content,
        "change",
        Some(change.map_or(Value::Null, Value::Object)),
    );
    let verdict = verdict.filter(|verdict| ["pass", "changes_requested"].contains(verdict));
    put(
        &mut content,
        "verdict",
        Some(verdict.map(ToOwned::to_owned)),
    );
    put(&mut content, "findings", Some(findings));
    let built = althar_kit::js::trim(text(kept, "built"));
    let built = Some(built).filter(|built| !built.is_empty());
    put(&mut content, "built", Some(built.map(ToOwned::to_owned)));
    let evidence = handed::evidence_of(kept.get("evidence"));
    put(&mut content, "evidence", Some(evidence));
    put(
        &mut content,
        "unverified",
        Some(handed::unverified_in(kept.get("unverified"))),
    );
    put(
        &mut content,
        "descriptions",
        handed::descriptions_in(kept.get("descriptions")),
    );
    put(
        &mut content,
        "keptViews",
        handed::kept_views_in(kept.get("keptViews")),
    );
    let gallery = kept.get("gallery");
    let gallery = gallery.filter(|one| decoded::<GalleryUpdate>(Some(one)).is_some());
    put(&mut content, "gallery", gallery.cloned());
    // A review after a merge says which pull request it read.
    if let Some((after, url)) = kept
        .get("afterMerge")
        .and_then(|after| Some((after, said(after, "url")?)))
    {
        let mut merged = Object::new();
        put(&mut merged, "url", Some(url));
        put(&mut merged, "words", Some(text(after, "words")));
        put_true(&mut merged, "kept", is_true(after, "kept"));
        put(&mut content, "afterMerge", Some(merged));
    }
    // A review says which of the repository's own instructions its reviewer went by.
    let instructions = those::<ReviewInstructions>(kept.get("instructions"));
    let instructions = Some(instructions).filter(|list| !list.is_empty());
    put(&mut content, "instructions", instructions);
    put(&mut content, "agentId", Some(text_or_null(kept, "agentId")));
    put(&mut content, "model", said(kept, "model"));
    Ok(Value::Object(content))
}

fn canvas(kept: &Value) -> Value {
    let kinds = ["markdown", "mermaid", "svg", "picture", "boards"];
    let version = field(kept, "version").filter(|version| version.is_number());
    let mut content = Object::new();
    put(&mut content, "canvasId", Some(text(kept, "canvasId")));
    put(&mut content, "name", Some(text(kept, "name")));
    put(&mut content, "title", Some(text(kept, "title")));
    put(
        &mut content,
        "canvasKind",
        Some(one_of(kept, "canvasKind", &kinds, "html")),
    );
    put(&mut content, "entry", text_or_none(kept, "entry"));
    put(
        &mut content,
        "version",
        Some(version.cloned().unwrap_or_else(|| json!(1))),
    );
    put(&mut content, "note", Some(text_or_null(kept, "note")));
    put(
        &mut content,
        "action",
        Some(one_of(kept, "action", &["opened"], "published")),
    );
    put(&mut content, "open", Some(is_true(kept, "open")));
    Value::Object(content)
}

/// A question an agent asked, as its call keeps what became of it.
fn question(row: &ItemRow, kept: &Value) -> Value {
    let payload = parse(row.question_payload.as_deref().unwrap_or("{}"));
    let state = row.question_state.as_deref();
    let state = state.filter(|state| ["answered", "open"].contains(state));
    let state = state.unwrap_or("withdrawn");
    let answered = state == "answered";
    let answers = payload.get("answers").and_then(Value::as_object);
    let answers = answers.filter(|answers| {
        answered
            && answers
                .values()
                .all(|one| decoded::<FieldAnswer>(Some(one)).is_some())
    });
    let withdrawn = match text(&payload, "withdrawn") {
        "turn" => "turn",
        _ => "task",
    };
    let (message, fields) = question_of(kept);
    let mut content = Object::new();
    put(&mut content, "attentionId", Some(text(kept, "attentionId")));
    put(&mut content, "message", Some(message));
    put(&mut content, "fields", serde_json::to_value(fields).ok());
    put(
        &mut content,
        "toolCallId",
        Some(text_or_null(kept, "toolCallId")),
    );
    put(&mut content, "state", Some(state));
    put(
        &mut content,
        "answers",
        Some(answers.cloned().map_or(Value::Null, Value::Object)),
    );
    put(
        &mut content,
        "answeredFrom",
        answered_from(row).filter(|_| answered),
    );
    let withdrawn = (state == "withdrawn").then(|| withdrawn.to_owned());
    put(&mut content, "withdrawn", Some(withdrawn));
    Value::Object(content)
}

/// Something heard from outside, from a product and of a kind this knows.
fn arrival(kept: &Value) -> Option<Value> {
    let kinds = ["comment", "review", "checks", "merged", "closed", "ready"];
    let source = text_or_none(kept, "source").filter(|source| PRODUCTS.contains(source))?;
    let kind = text_or_none(kept, "kind").filter(|kind| kinds.contains(kind))?;
    let verdicts = ["approved", "changes_requested", "commented"];
    let verdict = text_or_none(kept, "verdict").filter(|verdict| verdicts.contains(verdict));
    let mut content = Object::new();
    put(&mut content, "source", Some(source));
    put(&mut content, "kind", Some(kind));
    put(&mut content, "where", Some(text(kept, "where")));
    for key in ["from", "text", "path", "url"] {
        put(&mut content, key, Some(text_or_null(kept, key)));
    }
    put(
        &mut content,
        "verdict",
        Some(verdict.map(ToOwned::to_owned)),
    );
    for key in ["line", "passed", "failed"] {
        put(&mut content, key, Some(number_or_null(kept, key)));
    }
    put(&mut content, "failing", Some(strings(kept.get("failing"))));
    let optional = Some(strings(kept.get("optional"))).filter(|names| !names.is_empty());
    put(&mut content, "optional", optional);
    put(
        &mut content,
        "logs",
        Some(those::<CheckLogShown>(kept.get("logs"))),
    );
    put(&mut content, "outsider", Some(is_true(kept, "outsider")));
    // Only one known by its login can be trusted.
    let bot = kept
        .get("bot")
        .and_then(|bot| Some((bot, said(bot, "login")?)));
    let bot = bot.map(|(bot, login)| {
        let name = said(bot, "name").unwrap_or(login);
        json!({ "login": login, "name": name, "trusted": is_true(bot, "trusted") })
    });
    put(&mut content, "bot", bot);
    Some(Value::Object(content))
}

/// How a run or a setup ended, but for what only one of them says; none while it goes on.
fn ended(kept: &Value) -> Option<Object> {
    let ended = kept.get("ended").filter(|ended| ended.is_object())?;
    let mut said_of = Object::new();
    put(&mut said_of, "at", Some(text(ended, "at")));
    put(&mut said_of, "code", Some(number_or_null(ended, "code")));
    put(&mut said_of, "stopped", Some(is_true(ended, "stopped")));
    put(&mut said_of, "last", Some(text_or_null(ended, "last")));
    Some(said_of)
}

fn run(kept: &Value) -> Value {
    let asked = kept.get("ref").and_then(|asked| {
        let kind =
            text_or_none(asked, "kind").filter(|k| ["branch", "pull_request"].contains(k))?;
        Some(json!({ "kind": kind, "which": text(asked, "which") }))
    });
    let mut content = Object::new();
    for key in ["launchId", "where", "command", "startedAt"] {
        put(&mut content, key, Some(text(kept, key)));
    }
    for key in ["taskId", "runnableId", "name", "branch", "url"] {
        put(&mut content, key, Some(text_or_null(kept, key)));
    }
    put(&mut content, "ref", Some(asked.unwrap_or(Value::Null)));
    // A run on a worker: where it answers there, as the person reads it.
    put(&mut content, "shown", said(kept, "shown"));
    put(
        &mut content,
        "ended",
        Some(ended(kept).map_or(Value::Null, Value::Object)),
    );
    Value::Object(content)
}

fn setup(kept: &Value) -> Value {
    let ended = ended(kept).map(|mut said_of| {
        let how = kept.get("ended").unwrap_or(&Value::Null);
        put(&mut said_of, "timedOut", Some(is_true(how, "timedOut")));
        // The files a recorded setup names that it couldn't copy, which fail it as they fail the lead's.
        let missing = Some(strings(how.get("missing"))).filter(|files| !files.is_empty());
        put(&mut said_of, "missing", missing);
        said_of
    });
    let mut content = Object::new();
    for key in ["repository", "command", "startedAt"] {
        put(&mut content, key, Some(text(kept, key)));
    }
    put(&mut content, "kept", Some(is_true(kept, "kept")));
    put(
        &mut content,
        "ended",
        Some(ended.map_or(Value::Null, Value::Object)),
    );
    Value::Object(content)
}
