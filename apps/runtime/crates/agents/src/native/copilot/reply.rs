//! An answer of the model's, put together from its events as they come: what it says is said at once, and what it asks
//! for is asked only once the whole of it has come.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};

use super::super::{Continuation, Failed, NativeCall, NativeReply, NativeRequest, NativeUsage};
use super::super::{Protocol, StopReason};
use super::CopilotResponse;
use super::events::Events;
use super::models::{array, at, count, or, text};
use crate::json::{Fields, parse};

/// Whether JavaScript takes it for true.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(said) => *said,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The first unless it is nothing: `a ?? b`.
fn either<'a>(first: &'a Value, second: &'a Value) -> &'a Value {
    if first.is_null() { second } else { first }
}

/// What a tool is called with: an object, or JSON of one.
fn input_of(value: &Value) -> Result<Fields, Failed> {
    let parsed = match value {
        Value::String(text) => parse(text).unwrap_or_default(),
        value => value.clone(),
    };
    match parsed {
        Value::Object(input) => Ok(input),
        _ => Err(Failed::new("Copilot returned invalid tool arguments.")),
    }
}

/// A place in an answer, as a key that sorts as its number does.
fn slot(value: &Value) -> u64 {
    // Never less than nothing, so its bits are in the order of its numbers.
    count(value).to_bits()
}

/// Adds a piece to a text of a block's.
fn grow(block: &mut Fields, name: &str, piece: &Value) {
    let whole = text(block.get(name).unwrap_or(&Value::Null)).to_owned() + text(piece);
    block.insert(name.to_owned(), whole.into());
}

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    arguments: String,
}

/// An answer so far.
struct Reply<'a> {
    request: &'a NativeRequest,
    text: String,
    /// Chat's calls, by their place, in the order each was first heard of.
    calls: Vec<(u64, Call)>,
    /// Messages' blocks, by their place.
    blocks: BTreeMap<u64, Fields>,
    /// What each tool of Messages' is called with, as JSON still coming.
    json: BTreeMap<u64, String>,
    output: Vec<Value>,
    usage: NativeUsage,
    ended: bool,
    stopped: Option<StopReason>,
}

impl Reply<'_> {
    fn say(&mut self, delta: &Value) {
        let delta = text(delta);
        if !delta.is_empty() {
            self.text.push_str(delta);
            (self.request.on_text)(delta);
        }
    }

    fn chat(&mut self, event: &Value) {
        let usage = at(event, "usage");
        self.usage.input = or(count(at(usage, "prompt_tokens")), self.usage.input);
        self.usage.output = or(count(at(usage, "completion_tokens")), self.usage.output);
        for choice in array(at(event, "choices")) {
            let delta = either(at(choice, "delta"), at(choice, "message"));
            self.say(at(delta, "content"));
            for (index, call) in array(at(delta, "tool_calls")).iter().enumerate() {
                let own = at(call, "index").as_f64();
                #[expect(clippy::cast_precision_loss, reason = "a list is never that long")]
                let place = (own.unwrap_or(index as f64) + 0.0).to_bits();
                let known = self.calls.iter().position(|(at, _)| *at == place);
                let known = known.unwrap_or_else(|| {
                    self.calls.push((place, Call::default()));
                    self.calls.len() - 1
                });
                let Some((_, old)) = self.calls.get_mut(known) else {
                    continue;
                };
                let function = at(call, "function");
                old.id.push_str(text(at(call, "id")));
                old.name.push_str(text(at(function, "name")));
                old.arguments.push_str(text(at(function, "arguments")));
            }
            let finish = at(choice, "finish_reason");
            if truthy(finish) {
                self.ended = true;
                match text(finish) {
                    "length" => self.stopped = Some(StopReason::MaxTokens),
                    "content_filter" => self.stopped = Some(StopReason::Refusal),
                    _ => {}
                }
            }
        }
    }

    fn responses(&mut self, event: &Value) {
        let kind = text(at(event, "type"));
        if kind == "response.output_text.delta" {
            self.say(at(event, "delta"));
        }
        let last = matches!(kind, "response.completed" | "response.incomplete");
        if !last && *at(event, "object") != "response" {
            return;
        }
        let whole = either(at(event, "response"), event);
        self.output = array(at(whole, "output")).to_vec();
        self.usage = usage_of(at(whole, "usage"));
        if self.text.is_empty() {
            for item in array(at(whole, "output")) {
                for part in array(at(item, "content")) {
                    if *at(part, "type") == "output_text" {
                        self.say(at(part, "text"));
                    }
                }
            }
        }
        self.ended = true;
        if *at(whole, "status") == "incomplete" {
            self.stopped = Some(StopReason::MaxTokens);
        }
    }

    fn messages(&mut self, event: &Value) -> Result<(), Failed> {
        match text(at(event, "type")) {
            "message_start" => {
                let usage = at(at(event, "message"), "usage");
                self.usage.input = count(at(usage, "input_tokens"));
            }
            "content_block_start" => {
                let block = at(event, "content_block").as_object().cloned();
                let block = block.unwrap_or_default();
                self.blocks.insert(slot(at(event, "index")), block);
            }
            "content_block_delta" => {
                let index = slot(at(event, "index"));
                let delta = at(event, "delta");
                let block = self.blocks.get_mut(&index).ok_or_else(|| {
                    Failed::new("Copilot sent a content delta without a content block.")
                })?;
                match text(at(delta, "type")) {
                    "text_delta" => {
                        grow(block, "text", at(delta, "text"));
                        self.say(at(delta, "text"));
                    }
                    "input_json_delta" => {
                        let piece = text(at(delta, "partial_json"));
                        self.json.entry(index).or_default().push_str(piece);
                    }
                    "thinking_delta" => grow(block, "thinking", at(delta, "thinking")),
                    "signature_delta" => grow(block, "signature", at(delta, "signature")),
                    _ => {}
                }
            }
            "message_delta" => {
                self.usage.output = count(at(at(event, "usage"), "output_tokens"));
                match text(at(at(event, "delta"), "stop_reason")) {
                    "max_tokens" => self.stopped = Some(StopReason::MaxTokens),
                    "refusal" => self.stopped = Some(StopReason::Refusal),
                    _ => {}
                }
            }
            "message_stop" => self.ended = true,
            "message" => {
                self.output = array(at(event, "content")).to_vec();
                self.usage = usage_of(at(event, "usage"));
                for part in array(at(event, "content")) {
                    if *at(part, "type") == "text" {
                        self.say(at(part, "text"));
                    }
                }
                self.ended = true;
            }
            _ => {}
        }
        Ok(())
    }

    /// What it asks for, and what it said in its model's own form.
    fn asked(&mut self, protocol: Protocol) -> Result<Vec<NativeCall>, Failed> {
        let mut tools = Vec::new();
        if protocol == Protocol::Chat {
            for (_, call) in self.calls.drain(..) {
                let arguments = match call.arguments.as_str() {
                    "" => Map::new(),
                    arguments => input_of(&arguments.into())?,
                };
                tools.push(NativeCall {
                    id: call.id,
                    name: call.name,
                    input: arguments,
                });
            }
            return Ok(tools);
        }
        if protocol == Protocol::Messages && !self.blocks.is_empty() {
            self.output.clear();
            for (index, mut block) in std::mem::take(&mut self.blocks) {
                let called = block.get("type").is_some_and(|kind| kind == "tool_use");
                if let Some(json) = self.json.get(&index).filter(|_| called) {
                    let input = input_of(&json.as_str().into())?;
                    block.insert("input".to_owned(), Value::Object(input));
                }
                self.output.push(Value::Object(block));
            }
        }
        for item in &self.output {
            if matches!(text(at(item, "type")), "function_call" | "tool_use") {
                tools.push(NativeCall {
                    id: text(either(at(item, "call_id"), at(item, "id"))).to_owned(),
                    name: text(at(item, "name")).to_owned(),
                    input: input_of(either(at(item, "arguments"), at(item, "input")))?,
                });
            }
        }
        Ok(tools)
    }
}

fn usage_of(usage: &Value) -> NativeUsage {
    NativeUsage {
        input: count(at(usage, "input_tokens")),
        output: count(at(usage, "output_tokens")),
    }
}

/// Reads an answer to its end, saying what it says as it comes.
pub async fn copilot_reply(
    response: CopilotResponse,
    request: &NativeRequest,
) -> Result<NativeReply, Failed> {
    let protocol = request.model.protocol.unwrap_or(Protocol::Chat);
    let mut reply = Reply {
        request,
        text: String::new(),
        calls: Vec::new(),
        blocks: BTreeMap::new(),
        json: BTreeMap::new(),
        output: Vec::new(),
        usage: NativeUsage::default(),
        ended: false,
        stopped: None,
    };
    let mut events = Events::of(response)?;
    while let Some(event) = events.next().await? {
        let kind = text(at(&event, "type"));
        if truthy(at(&event, "error")) || matches!(kind, "error" | "response.failed") {
            let why = "GitHub Copilot could not finish this response. Try again.";
            return Err(Failed::new(why));
        }
        match protocol {
            Protocol::Chat => reply.chat(&event),
            Protocol::Responses => reply.responses(&event),
            Protocol::Messages => reply.messages(&event)?,
        }
    }
    if !reply.ended {
        return Err(Failed::new(
            "GitHub Copilot’s stream ended before the response completed. Try again.",
        ));
    }
    let tools = reply.asked(protocol)?;
    let ids: HashSet<&str> = tools.iter().map(|call| call.id.as_str()).collect();
    let nameless = |call: &NativeCall| call.id.is_empty() || call.name.is_empty();
    if ids.len() != tools.len() || tools.iter().any(nameless) {
        return Err(Failed::new(
            "Copilot returned invalid or duplicate tool calls.",
        ));
    }
    drop(ids);
    Ok(NativeReply {
        text: reply.text,
        tools,
        continuation: (protocol != Protocol::Chat).then(|| Continuation {
            model: request.model.id.clone(),
            protocol,
            items: reply.output,
        }),
        usage: Some(reply.usage),
        stopped: reply.stopped,
    })
}
