//! How a session can be set: whether it only reads, its model, and how hard that tries.

use serde_json::{Value, json};

use super::NativeModel;
use super::session::{Session, Settings};

fn select(id: &str, name: &str, category: &str, current: &str, options: Value) -> Value {
    json!({
        "id": id, "name": name, "category": category, "type": "select",
        "currentValue": current, "options": options,
    })
}

/// A session's options as they stand, as ACP says them.
pub(super) fn options_of(models: &[NativeModel], settings: &Settings) -> Vec<Value> {
    let modes = json!([
        { "value": "ask", "name": "Ask before acting" },
        { "value": "read-only", "name": "Read only" },
    ]);
    let listed = models.iter();
    let listed = listed.map(|model| json!({ "value": model.id, "name": model.name }));
    let mut options = vec![
        select("mode", "Mode", "mode", &settings.mode, modes),
        select("model", "Model", "model", &settings.model, listed.collect()),
    ];
    let model = models.iter().find(|model| model.id == settings.model);
    let efforts = model.and_then(|model| model.efforts.as_deref());
    let efforts = efforts.unwrap_or_default();
    if !efforts.is_empty() {
        let own = json!({ "value": "", "name": "Model default" });
        let efforts = efforts.iter();
        let efforts = efforts.map(|effort| json!({ "value": effort, "name": effort }));
        let choices = std::iter::once(own).chain(efforts).collect();
        options.push(select(
            "effort",
            "Effort",
            "thought_level",
            &settings.effort,
            choices,
        ));
    }
    options
}

/// Sets one, where it is there and takes this value, and gives them all as they then stand.
pub(super) fn set_option(session: &Session, id: &str, value: &str) -> Option<Vec<Value>> {
    let mut settings = session.settings();
    let options = options_of(&session.models, &settings);
    let option = options.iter().find(|option| option["id"] == id)?;
    let choices = option["options"].as_array()?;
    if !choices.iter().any(|choice| choice["value"] == value) {
        return None;
    }
    let value = value.to_owned();
    match id {
        "model" => {
            settings.model = value;
            settings.effort = String::new();
        }
        "mode" => settings.mode = value,
        _ => settings.effort = value,
    }
    let options = options_of(&session.models, &settings);
    session.set(settings);
    Some(options)
}
