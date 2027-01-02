//! What an older Althar left in a store: it shipped 32 skills of its own and installed them as `althar-default`, with the
//! hash of the catalog it came from beside them. Althar ships no skills now, so a store is read without them. Taking them
//! out for good is the TypeScript runtime's, whose releases every such store has been through (docs/plans/native/runtime.md).

use serde_json::{Map, Value};

/// The source an install of a skill Althar shipped had.
const BUNDLED: &str = "althar-default";

fn is_bundled(value: &Value) -> bool {
    value.get("source").and_then(Value::as_str) == Some(BUNDLED)
}

/// A store's JSON without the skills Althar shipped, nor the catalog's hash, nor a rolled-back version of one; anything else
/// as it was.
pub(super) fn without_bundled(mut parsed: Value) -> Value {
    let Some(Value::Array(installs)) = parsed.get_mut("installs") else {
        return parsed;
    };
    installs.retain(|install| !is_bundled(install));
    for install in installs.iter_mut().filter_map(Value::as_object_mut) {
        without_bundled_versions(install);
    }
    if let Some(file) = parsed.as_object_mut() {
        file.shift_remove("catalog");
    }
    parsed
}

fn without_bundled_versions(install: &mut Map<String, Value>) {
    let Some(Value::Array(history)) = install.get_mut("history") else {
        return;
    };
    if !history.iter().any(is_bundled) {
        return;
    }
    history.retain(|past| !is_bundled(past));
    if history.is_empty() {
        install.shift_remove("history");
    }
}
