//! What is wrong with a plugin's `plugin.json`, as Claude Code 2.1.326 reads it.

use althar_agents::json::{Fields, fields, parse};
use althar_kit::js;
use reqwest::Url;
use serde_json::Value;

use super::and_list;

/// Why, and whether the plugin still loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginProblem {
    pub why: String,
    pub loads: bool,
}

pub(super) const REFUSED: &str = "so Claude Code doesn’t load the plugin.";

/// Whether a value has the shape its field takes.
type Fits = fn(&Value) -> bool;

fn author(value: &Value) -> bool {
    let text = |name: &str| value.get(name).is_none_or(Value::is_string);
    let named = value.get("name").and_then(Value::as_str);
    value.is_object() && named.is_some_and(|name| !name.is_empty()) && text("email") && text("url")
}

fn page(value: &Value) -> bool {
    value.as_str().is_some_and(|page| Url::parse(page).is_ok())
}

fn texts(value: &Value) -> bool {
    let all = value.as_array();
    all.is_some_and(|all| all.iter().all(Value::is_string))
}

/// The fields of a plugin's manifest that Claude Code drops where they are malformed, loading the plugin without them (its
/// `manifest-field-ignored`), each with the shape it takes.
const SHOWN: [(&str, Fits); 8] = [
    ("$schema", Value::is_string),
    ("displayName", Value::is_string),
    ("description", Value::is_string),
    ("author", author),
    ("homepage", page),
    ("repository", Value::is_string),
    ("license", Value::is_string),
    ("keywords", texts),
];

/// The fields that keep the plugin from loading where they are of the wrong kind, each with what it must be.
const NEEDED: [(&str, Fits, &str); 3] = [
    ("version", Value::is_string, "isn’t text"),
    ("defaultEnabled", Value::is_boolean, "isn’t true or false"),
    ("dependencies", Value::is_array, "isn’t a list"),
];

/// What keeps a manifest from loading its plugin, in words before "so Claude Code doesn't load the plugin".
fn refused(manifest: Option<&Fields>) -> Option<String> {
    let Some(manifest) = manifest else {
        return Some("Its plugin.json isn’t an object".to_owned());
    };
    let name = manifest.get("name").and_then(Value::as_str);
    let Some(name) = name.filter(|name| !js::trim(name).is_empty()) else {
        return Some("Its plugin.json gives no name".to_owned());
    };
    if name.chars().any(js::is_space) {
        return Some(format!("Its plugin.json’s name “{name}” has a space in it"));
    }
    let wrong =
        |(key, fits, _): &&(&str, Fits, &str)| manifest.get(*key).is_some_and(|value| !fits(value));
    let (key, _, isnt) = NEEDED.iter().find(wrong)?;
    Some(format!("Its plugin.json’s “{key}” {isnt}"))
}

/// What keeps a plugin's `plugin.json` from loading the plugin, or a field of it from counting: none where neither.
pub fn plugin_problem(text: &str) -> Option<PluginProblem> {
    let of = |why: &str| PluginProblem {
        why: format!("{why}, {REFUSED}"),
        loads: false,
    };
    let Ok(parsed) = parse(text) else {
        return Some(of("Its plugin.json isn’t valid JSON"));
    };
    if let Some(why) = refused(parsed.as_object()) {
        return Some(of(&why));
    }
    let mut said: Vec<String> = Vec::new();
    let wrong = |(key, fits): &&(&str, Fits)| parsed.get(*key).is_some_and(|value| !fits(value));
    let shown = SHOWN
        .iter()
        .filter(wrong)
        .map(|(key, _)| format!("“{key}”"));
    let shown: Vec<String> = shown.collect();
    if !shown.is_empty() {
        let (are, them) = match shown.len() {
            1 => ("is", "it"),
            _ => ("are", "them"),
        };
        said.push(format!(
            "{} in its plugin.json {are} malformed, so Claude Code ignores {them}.",
            and_list(&shown)
        ));
    }
    // Its engines: anything but an object is passed over, and a Claude Code range that isn't text is ignored.
    if let Some(engines) = parsed.get("engines") {
        let range = fields(Some(engines)).map(|engines| engines.get("claude-code"));
        match range {
            None => said.push(
                "Its plugin.json’s “engines” isn’t an object, so Claude Code ignores it.".to_owned(),
            ),
            Some(Some(range)) if !range.is_string() => said.push(
                "Its plugin.json’s Claude Code range (“engines”) isn’t text, so Claude Code ignores it."
                    .to_owned(),
            ),
            Some(_) => {}
        }
    }
    (!said.is_empty()).then(|| PluginProblem {
        why: format!("{} The plugin still loads.", said.join(" ")),
        loads: true,
    })
}
