//! A preset as the app says it (`shared/words/presets.ts`). A built-in one is named by its id in the language in use; the
//! person's own keeps the name they gave it. What it holds is said from its parts, its models named as the workspace
//! names them; from an older workspace that names none, as the workspace said it. The English name stays what a plan
//! records and a preset is applied by.

use althar_contract::{Preset, PresetParts, PresetPartsChecked};
use althar_words::{types::AppSettingsPresetsAboutInput, words};

use super::device::device;

/// `BUILT_IN_PRESETS` (contracts): each built-in preset's id and the English name a plan records.
const BUILT_IN: [(&str, &str); 5] = [
    ("builtin:chat", "Chat"),
    ("builtin:change", "Change"),
    ("builtin:small-change", "Small change"),
    ("builtin:review", "Review a PR"),
    ("builtin:prototype", "Prototype"),
];

/// A built-in preset's name in the language in use, by its entry in the table.
fn built_in_words(id: &str) -> &'static str {
    let names = words().app.settings.presets.built_ins;
    match id {
        "builtin:chat" => names.chat,
        "builtin:change" => names.change,
        "builtin:small-change" => names.small_change,
        "builtin:review" => names.review,
        _ => names.prototype,
    }
}

/// A preset's name, as the app says it.
pub fn preset_name(id: &str, name: &str, builtin: bool) -> String {
    if builtin && BUILT_IN.iter().any(|(each, _)| *each == id) {
        built_in_words(id).to_string()
    } else {
        name.to_string()
    }
}

/// A preset a plan names, by the name it records, as the app says it: a built-in one's in the language in use. A preset
/// of the person's that shares a built-in's name is the built-in, as the runtime finds it by that name.
pub fn preset_name_of(name: &str) -> String {
    let wanted = name.trim().to_lowercase();
    match BUILT_IN
        .iter()
        .find(|(_, recorded)| recorded.to_lowercase() == wanted)
    {
        Some((id, _)) => built_in_words(id).to_string(),
        None => name.to_string(),
    }
}

/// What a set of parts holds, in a line, its lead and reviewer named as given (none where they're picked for each task).
pub fn parts_about(parts: &PresetParts, lead: Option<&str>, reviewer: Option<&str>) -> String {
    words()
        .app
        .settings
        .presets
        .about(&AppSettingsPresetsAboutInput {
            folder: parts.folder.as_str(),
            checked: parts.checked.as_str(),
            end: parts.end.as_ref().map_or("project", |end| end.as_str()),
            device: device().this,
            lead,
            effort: parts.effort.as_ref().and_then(|effort| effort.as_deref()),
            reviewer,
            reviewer_effort: parts
                .reviewer_effort
                .as_ref()
                .and_then(|effort| effort.as_deref()),
        })
}

/// What a preset holds, in a line; as the workspace said it where it names a lead or reviewer the workspace didn't name.
/// A name is said only where its parts name that model: parts that pick for each task say so, whatever names came with
/// them.
pub fn preset_about(preset: &Preset) -> String {
    let parts = &preset.parts;
    let reviewed = parts.reviewer.is_some() && parts.checked != PresetPartsChecked::None;
    if (parts.lead.is_some() && preset.lead_name.is_none())
        || (reviewed && preset.reviewer_name.is_none())
    {
        return preset.about.clone();
    }
    parts_about(
        parts,
        if parts.lead.is_none() {
            None
        } else {
            preset.lead_name.as_deref()
        },
        if reviewed {
            preset.reviewer_name.as_deref()
        } else {
            None
        },
    )
}
