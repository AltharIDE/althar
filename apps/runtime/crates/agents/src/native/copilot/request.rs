//! A request as each of Copilot's three ways of asking takes it.

use serde_json::{Value, json};

use super::super::{
    Content, NativeCall, NativeContent, NativeMessage, NativeRequest, Protocol, Role,
};
use crate::json::{number_value, stringify};

fn image_url(mime_type: &str, data: &str) -> String {
    format!("data:{mime_type};base64,{data}")
}

/// What it says, without its images.
fn words(content: &Content) -> String {
    match content {
        Content::Text(text) => text.clone(),
        Content::Parts(parts) => {
            let texts = parts.iter().filter_map(NativeContent::text);
            texts.collect::<Vec<_>>().join("\n")
        }
    }
}

/// Its parts, a text alone being one, but for those that say nothing.
fn said(content: &Content) -> Vec<NativeContent> {
    let parts = match content {
        Content::Text(text) => vec![NativeContent::Text { text: text.clone() }],
        Content::Parts(parts) => parts.clone(),
    };
    let filled = |part: &NativeContent| part.text() != Some("");
    parts.into_iter().filter(filled).collect()
}

/// Its calls, none where it has none.
fn calls(message: &NativeMessage) -> &[NativeCall] {
    message.tools.as_deref().unwrap_or_default()
}

/// Adds the fields of an object to another.
fn with(body: &mut Value, more: Value) {
    if let (Value::Object(body), Value::Object(more)) = (body, more) {
        body.extend(more);
    }
}

fn chat_part(part: &NativeContent) -> Value {
    match part {
        NativeContent::Text { text } => json!({ "type": "text", "text": text }),
        NativeContent::Image { data, mime_type } => {
            json!({ "type": "image_url", "image_url": { "url": image_url(mime_type, data) } })
        }
    }
}

fn chat_messages(messages: &[std::sync::Arc<NativeMessage>]) -> Vec<Value> {
    fn flush(result: &mut Vec<Value>, images: &mut Vec<Value>) {
        if !images.is_empty() {
            let images = std::mem::take(images);
            result.push(json!({ "role": "user", "content": images }));
        }
    }
    let mut result = Vec::new();
    let mut images = Vec::new();
    for message in messages {
        if message.role == Role::Tool {
            if let Content::Parts(parts) = &message.content {
                let own = parts.iter().filter(|part| part.text().is_none());
                images.extend(own.map(chat_part));
            }
            let mut one = json!({ "role": "tool" });
            if let Some(id) = &message.tool_call_id {
                with(&mut one, json!({ "tool_call_id": id }));
            }
            with(&mut one, json!({ "content": words(&message.content) }));
            result.push(one);
            continue;
        }
        // Chat wants every call answered before another message of the person's, the tools' own images among them.
        flush(&mut result, &mut images);
        let content = match &message.content {
            Content::Text(text) => json!(text),
            Content::Parts(parts) => parts.iter().map(chat_part).collect(),
        };
        let mut one = json!({ "role": message.role, "content": content });
        if !calls(message).is_empty() {
            let calls = calls(message).iter().map(|call| {
                let function = json!({ "name": call.name, "arguments": arguments(call) });
                json!({ "id": call.id, "type": "function", "function": function })
            });
            with(&mut one, json!({ "tool_calls": calls.collect::<Value>() }));
        }
        result.push(one);
    }
    flush(&mut result, &mut images);
    result
}

fn arguments(call: &NativeCall) -> String {
    stringify(&Value::Object(call.input.clone()))
}

/// What the model that made a message said in its own form, where this request goes to the same one.
fn continued<'a>(message: &'a NativeMessage, request: &NativeRequest) -> Option<&'a [Value]> {
    let kept = message.continuation.as_ref()?;
    let protocol = request.model.protocol.unwrap_or(Protocol::Chat);
    let same = kept.model == request.model.id && kept.protocol == protocol;
    same.then_some(&kept.items)
}

fn response_messages(request: &NativeRequest) -> Vec<Value> {
    let mut result = Vec::new();
    for message in &request.messages {
        if message.role == Role::Tool {
            let output = match &message.content {
                Content::Text(text) => json!(text),
                Content::Parts(parts) => parts
                    .iter()
                    .map(|part| input_part(part, "input_text"))
                    .collect(),
            };
            let mut one = json!({ "type": "function_call_output" });
            if let Some(id) = &message.tool_call_id {
                with(&mut one, json!({ "call_id": id }));
            }
            with(&mut one, json!({ "output": output }));
            result.push(one);
            continue;
        }
        if let Some(items) = continued(message, request) {
            result.extend_from_slice(items);
            continue;
        }
        let content = said(&message.content);
        if !content.is_empty() {
            let kind = match message.role {
                Role::Assistant => "output_text",
                _ => "input_text",
            };
            let role = match message.role {
                Role::System => json!("developer"),
                role => json!(role),
            };
            let content: Value = content.iter().map(|part| input_part(part, kind)).collect();
            result.push(json!({ "role": role, "content": content }));
        }
        result.extend(calls(message).iter().map(|call| {
            json!({
                "type": "function_call", "call_id": call.id, "name": call.name,
                "arguments": arguments(call),
            })
        }));
    }
    result
}

fn input_part(part: &NativeContent, text_kind: &str) -> Value {
    match part {
        NativeContent::Text { text } => json!({ "type": text_kind, "text": text }),
        NativeContent::Image { data, mime_type } => {
            json!({ "type": "input_image", "image_url": image_url(mime_type, data) })
        }
    }
}

fn anthropic_messages(request: &NativeRequest) -> Vec<Value> {
    let content_of = |content: &Content| -> Vec<Value> {
        let parts = said(content);
        let parts = parts.iter().map(|part| match part {
            NativeContent::Text { text } => json!({ "type": "text", "text": text }),
            NativeContent::Image { data, mime_type } => {
                let source = json!({ "type": "base64", "media_type": mime_type, "data": data });
                json!({ "type": "image", "source": source })
            }
        });
        parts.collect()
    };
    let mut messages: Vec<(&str, Vec<Value>)> = Vec::new();
    for message in &request.messages {
        let role = match message.role {
            Role::System => continue,
            Role::Assistant => "assistant",
            Role::User | Role::Tool => "user",
        };
        let content = if message.role == Role::Tool {
            let mut one = json!({ "type": "tool_result" });
            if let Some(id) = &message.tool_call_id {
                with(&mut one, json!({ "tool_use_id": id }));
            }
            with(&mut one, json!({ "content": content_of(&message.content) }));
            vec![one]
        } else if let Some(items) = continued(message, request) {
            items.to_vec()
        } else {
            let mut content = content_of(&message.content);
            content.extend(calls(message).iter().map(|call| {
                json!({ "type": "tool_use", "id": call.id, "name": call.name, "input": call.input })
            }));
            content
        };
        match messages.last_mut() {
            Some((last, all)) if *last == role => all.extend(content),
            _ => messages.push((role, content)),
        }
    }
    let messages = messages.into_iter();
    let messages = messages.map(|(role, content)| json!({ "role": role, "content": content }));
    messages.collect()
}

/// Where a request goes, and its body, in the form its model takes.
pub fn copilot_request(request: &NativeRequest) -> (&'static str, Value) {
    let model = &request.model;
    let (id, output) = (&model.id, number_value(model.output));
    let effort = request
        .effort
        .as_deref()
        .filter(|effort| !effort.is_empty());
    let tools = |make: fn(&super::super::OfferedTool) -> Value| -> Value {
        request.tools.iter().map(make).collect()
    };
    match model.protocol.unwrap_or(Protocol::Chat) {
        Protocol::Responses => {
            let mut body = json!({
                "model": id,
                "input": response_messages(request),
                "stream": true,
                "store": false,
                "max_output_tokens": output,
                "tools": tools(|tool| json!({
                    "type": "function",
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": tool.input_schema,
                    "strict": false,
                })),
                "include": ["reasoning.encrypted_content"],
            });
            if let Some(effort) = effort {
                let reasoning = json!({ "effort": effort, "summary": "auto" });
                with(&mut body, json!({ "reasoning": reasoning }));
            }
            ("/responses", body)
        }
        Protocol::Messages => {
            let system = request.messages.iter();
            let system = system.filter(|message| message.role == Role::System);
            let system: Vec<_> = system.map(|message| words(&message.content)).collect();
            let mut body = json!({
                "model": id,
                "system": system.join("\n\n"),
                "messages": anthropic_messages(request),
                "stream": true,
                "max_tokens": output,
                "tools": tools(|tool| json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": tool.input_schema,
                })),
            });
            if let Some(effort) = effort.filter(|_| model.adaptive_thinking) {
                let config = json!({ "effort": effort });
                let thinking = json!({ "type": "adaptive" });
                with(
                    &mut body,
                    json!({ "thinking": thinking, "output_config": config }),
                );
            }
            ("/v1/messages", body)
        }
        Protocol::Chat => {
            let mut body = json!({
                "model": id,
                "messages": chat_messages(&request.messages),
                "stream": true,
                "stream_options": { "include_usage": true },
                "max_tokens": output,
            });
            if !request.tools.is_empty() {
                let tools = tools(|tool| {
                    let function = json!({
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.input_schema,
                    });
                    json!({ "type": "function", "function": function })
                });
                with(&mut body, json!({ "tools": tools }));
            }
            if let Some(effort) = effort {
                with(&mut body, json!({ "reasoning_effort": effort }));
            }
            ("/chat/completions", body)
        }
    }
}
