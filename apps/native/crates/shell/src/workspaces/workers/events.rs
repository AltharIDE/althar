//! What a worker's events say, kept to what the window shows, as `workerSetup.ts`'s `checkOf` and `reachOf` read them: a
//! worker's own words are never trusted past their shape, a size or a set of values.

use althar_client::elsewhere::model::{
    CheckedAgent, WorkerAgent, WorkerCheck, WorkerOwnNetwork, WorkerReach, WorkerReachResult,
    WorkerReachTried, WorkerSandbox,
};
use althar_contract::transport::ssh::js_length;
use serde_json::Value;

use crate::workspaces::setup::steps::Event;

/// The first `units` UTF-16 units of text, as JavaScript's `slice(0, n)` cuts it.
pub fn slice_js(text: &str, units: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for character in text.chars() {
        used += character.len_utf16();
        if used > units {
            break;
        }
        out.push(character);
    }
    out
}

/// A field as text: its string, else nothing.
pub fn text_of(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or("")
}

/// What an object, or an array (which JavaScript's `typeof` calls one too), holds: whether it is one.
fn is_object(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Object(_) | Value::Array(_)))
}

/// The worker's check, from its `check done` event: kept to what the window shows.
pub fn check_of(event: Option<&Event>) -> Option<WorkerCheck> {
    let event = event?;
    if !is_object(event.0.get("sandbox")) {
        return None;
    }
    let sandbox = event.0.get("sandbox").and_then(Value::as_object);
    let field = |name: &str| sandbox.and_then(|one| one.get(name));
    let sandbox = if field("starts") == Some(&Value::Bool(true)) {
        WorkerSandbox::Starts {
            starts: althar_client::elsewhere::model::True,
        }
    } else {
        WorkerSandbox::Fails {
            starts: althar_client::elsewhere::model::False,
            problem: field("problem")
                .and_then(Value::as_str)
                .unwrap_or("Failed")
                .to_owned(),
            fix: field("fix")
                .and_then(Value::as_str)
                .filter(|fix| js_length(fix) <= 4_096 && !fix.contains('\n'))
                .map(str::to_owned),
        }
    };
    let agents = match event.0.get("agents") {
        Some(Value::Array(agents)) => agents.iter().filter_map(checked_agent).collect(),
        _ => Vec::new(),
    };
    Some(WorkerCheck {
        sandbox,
        agents,
        allowed: None,
    })
}

fn checked_agent(agent: &Value) -> Option<CheckedAgent> {
    let agent = agent.as_object()?;
    Some(CheckedAgent {
        id: agent.get("id")?.as_str()?.to_owned(),
        name: agent.get("name")?.as_str()?.to_owned(),
        signed_in: agent.get("signedIn")?.as_bool()?,
        started: agent.get("started").and_then(Value::as_bool),
        message: agent
            .get("message")
            .and_then(Value::as_str)
            .map(|message| slice_js(message, 300)),
    })
}

/// The agents a worker has, as it says them: each with its id, its name and whether it is signed in.
pub fn agents_of(value: Option<&Value>) -> Vec<WorkerAgent> {
    let Some(Value::Array(agents)) = value else {
        return Vec::new();
    };
    agents
        .iter()
        .filter_map(|one| {
            let one = one.as_object()?;
            Some(WorkerAgent {
                id: one.get("id")?.as_str()?.to_owned(),
                name: one.get("name")?.as_str()?.to_owned(),
                signed_in: one.get("signedIn")?.as_bool()?,
            })
        })
        .collect()
}

fn result_of(text: &str) -> Option<WorkerReachResult> {
    serde_json::from_value(Value::String(text.to_owned())).ok()
}

/// Whether a detail is plain words: letters, digits, space and `_ . -`, at most 120.
fn is_plain_detail(detail: &str) -> bool {
    (1..=120).contains(&detail.chars().count())
        && detail
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '.' | '-'))
}

/// Whether the worker reaches its workspace, from its `reach done` event: kept to what the window shows, and checked.
pub fn reach_of(event: Option<&Event>) -> Option<WorkerReach> {
    let event = event?;
    let Some(Value::Array(tried)) = event.0.get("tried") else {
        return None;
    };
    if !is_object(event.0.get("own")) {
        return None;
    }
    let own = event.0.get("own").and_then(Value::as_object);
    let tried = tried
        .iter()
        .take(16)
        .filter_map(|one| {
            let one = one.as_object()?;
            let address = one.get("address")?.as_str()?;
            let result = result_of(one.get("result")?.as_str()?)?;
            if js_length(address) > 270 {
                return None;
            }
            Some(WorkerReachTried {
                address: address.to_owned(),
                result,
                detail: one
                    .get("detail")
                    .and_then(Value::as_str)
                    .filter(|detail| is_plain_detail(detail))
                    .map(str::to_owned),
            })
        })
        .collect();
    let addresses = match own.and_then(|own| own.get("addresses")) {
        Some(Value::Array(addresses)) => addresses
            .iter()
            .filter_map(Value::as_str)
            .filter(|address| js_length(address) <= 64)
            .take(8)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    };
    let tailscale = own.and_then(|own| own.get("tailscale")) == Some(&Value::Bool(true));
    Some(WorkerReach {
        tried,
        own: WorkerOwnNetwork {
            addresses,
            tailscale,
        },
    })
}
