//! The models an account has that can do an agent's work, as Copilot lists them.

use althar_kit::js::patterns;
use serde_json::Value;

use super::super::{NativeModel, Protocol};

patterns! {
    GPT = new(r"^gpt-(\d+)");
}

/// A field of what may be an object: null where it isn't there.
pub(super) fn at<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get(name).unwrap_or(&Value::Null)
}

/// What is in a list; nothing where it is none.
pub(super) fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// A text; empty where it is none.
pub(super) fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// A count; nothing where it is none.
pub(super) fn count(value: &Value) -> f64 {
    let number = value.as_f64().filter(|number| *number > 0.0);
    number.unwrap_or_default()
}

/// The first that is more than nothing: `a || b`.
pub(super) fn or(first: f64, second: f64) -> f64 {
    if first == 0.0 { second } else { first }
}

fn protocol_of(model: &Value) -> Protocol {
    let endpoints = array(at(model, "supported_endpoints"));
    let takes = |path: &str| endpoints.iter().any(|endpoint| endpoint == path);
    if takes("/v1/messages") {
        return Protocol::Messages;
    }
    if takes("/responses") {
        return Protocol::Responses;
    }
    if takes("/chat/completions") {
        return Protocol::Chat;
    }
    let id = text(at(model, "id"));
    let [_, generation] = GPT.exec::<2>(id).unwrap_or_default();
    let generation = generation.and_then(|digits| digits.parse::<f64>().ok());
    let newer = generation.is_some_and(|generation| generation >= 5.0);
    if (newer && !id.starts_with("gpt-5-mini"))
        || id.starts_with("grok-")
        || id.starts_with("mai-code-")
    {
        Protocol::Responses
    } else {
        Protocol::Chat
    }
}

fn model_of(model: &Value) -> Option<NativeModel> {
    let capabilities = at(model, "capabilities");
    let (supports, limits) = (at(capabilities, "supports"), at(capabilities, "limits"));
    let id = text(at(model, "id"));
    let context = or(
        count(at(limits, "max_context_window_tokens")),
        count(at(limits, "max_prompt_tokens")),
    );
    let output = count(at(limits, "max_output_tokens"));
    let usable = !id.is_empty()
        && *at(supports, "tool_calls") == true
        && context > 0.0
        && output > 0.0
        && *at(model, "model_picker_enabled") != false
        && *at(at(model, "policy"), "state") != "disabled";
    if !usable {
        return None;
    }
    let protocol = protocol_of(model);
    let messages = protocol == Protocol::Messages;
    let adaptive = *at(supports, "adaptive_thinking") == true;
    let media = array(at(at(limits, "vision"), "supported_media_types"));
    let efforts = array(at(supports, "reasoning_effort")).iter();
    let efforts = efforts.filter_map(Value::as_str).map(str::to_owned);
    let name = text(at(model, "name"));
    Some(NativeModel {
        id: id.to_owned(),
        name: if name.is_empty() { id } else { name }.to_owned(),
        context,
        output,
        images: *at(supports, "vision") == true
            || media.iter().any(|kind| text(kind).starts_with("image/")),
        protocol: Some(protocol),
        efforts: Some(if messages && !adaptive {
            Vec::new()
        } else {
            efforts.collect()
        }),
        adaptive_thinking: messages && adaptive,
    })
}

/// The models of a listing that take tools, are turned on, and say how much they hold.
pub fn copilot_models(listing: &Value) -> Vec<NativeModel> {
    let models = array(at(listing, "data")).iter();
    models.filter_map(model_of).collect()
}
