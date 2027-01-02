//! What an agent hands back beside its words, as a thread's items show it (packages/runtime/src/store/artifacts/
//! {handed,evidence}.ts): pictures, files, a command's output, a step's evidence; and the comments the person sent on a
//! diff (packages/runtime/src/connections/codeHosts/lineComments.ts). Each as JSON of the contract's shape, what doesn't
//! read left out, as the TypeScript leaves it.

use serde_json::{Map, Value, json};

use althar_kit::js;

use super::{field, number_or_null, put, put_true, said};
use crate::json::{is_true, text_or_none};

/// What a list keeps: nothing where it isn't one.
pub fn entries(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn count(value: &Value, key: &str) -> Value {
    match number_or_null(value, key) {
        Value::Null => json!(0),
        found => found,
    }
}

/// The pictures an item keeps, each by its digest, or why it wasn't kept (`picturesOf`).
pub fn pictures_of(value: Option<&Value>) -> Vec<Value> {
    entries(value).iter().filter_map(picture_of).collect()
}

fn picture_of(picture: &Value) -> Option<Value> {
    let why = text_or_none(picture, "why")
        .filter(|why| ["too_large", "unsupported", "unkept"].contains(why));
    let digest = text_or_none(picture, "sha256");
    if digest.is_none() && why.is_none() {
        return None;
    }
    Some(json!({
        "digest": digest.filter(|_| why.is_none()),
        "mediaType": text_or_none(picture, "mediaType").unwrap_or(""),
        "bytes": count(picture, "bytes"),
        "width": number_or_null(picture, "width"),
        "height": number_or_null(picture, "height"),
        "name": text_or_none(picture, "name"),
        "unkept": why,
    }))
}

/// The files an item names (`filesOf`).
pub fn files_of(value: Option<&Value>) -> Vec<Value> {
    let file = |file: &Value| {
        let path = said(file, "path")?;
        let how = text_or_none(file, "how").filter(|how| ["wrote", "linked"].contains(how))?;
        Some(json!({
            "path": path,
            "how": how,
            "mediaType": text_or_none(file, "mediaType"),
            "bytes": number_or_null(file, "bytes"),
            "title": text_or_none(file, "title"),
        }))
    };
    entries(value).iter().filter_map(file).collect()
}

/// A command's output, as an item keeps it once it ended (`outputOf`); null before, or for a call that isn't a command.
pub fn output_of(value: Option<&Value>) -> Value {
    let Some(output) = value.filter(|output| output.is_object()) else {
        return Value::Null;
    };
    json!({
        "kept": text_or_none(output, "sha256").is_some(),
        "lines": count(output, "lines"),
        "bytes": count(output, "bytes"),
        "dropped": count(output, "dropped"),
        "error": text_or_none(output, "error"),
    })
}

/// The pictures an item shows, each with its caption (`shownOf`).
pub fn shown_of(value: Option<&Value>) -> Vec<Value> {
    let shown = |piece: &Value| {
        let caption = said(piece, "caption")?;
        let picture = picture_of(field(piece, "picture")?)?;
        Some(json!({ "caption": caption, "picture": picture }))
    };
    entries(value).iter().filter_map(shown).collect()
}

const EVIDENCE_KINDS: [&str; 7] = [
    "screenshot",
    "recording",
    "command",
    "test_run",
    "response",
    "log",
    "note",
];

/// The evidence a step result keeps (`evidenceOf`).
pub fn evidence_of(value: Option<&Value>) -> Vec<Value> {
    let evidence = |piece: &Value| {
        let kind = text_or_none(piece, "kind").filter(|kind| EVIDENCE_KINDS.contains(kind))?;
        let mut shown = Map::new();
        put(&mut shown, "kind", Some(kind));
        put(&mut shown, "caption", Some(said(piece, "caption")?));
        let picture = field(piece, "picture").and_then(picture_of);
        shown.insert("picture".to_owned(), picture.unwrap_or(Value::Null));
        shown.insert("command".to_owned(), said(piece, "command").into());
        shown.insert("exit".to_owned(), number_or_null(piece, "exit"));
        shown.insert("text".to_owned(), said(piece, "text").into());
        shown.insert("dropped".to_owned(), count(piece, "dropped"));
        put(&mut shown, "view", said(piece, "view"));
        put_true(&mut shown, "option", is_true(piece, "option"));
        put_true(&mut shown, "before", is_true(piece, "before"));
        Some(Value::Object(shown))
    };
    entries(value).iter().filter_map(evidence).collect()
}

/// The views from earlier a step result says still hold, each once (`keptViewsIn`); none where it named none.
pub fn kept_views_in(value: Option<&Value>) -> Option<Vec<String>> {
    let mut views: Vec<String> = Vec::new();
    for view in entries(value).iter().filter_map(Value::as_str) {
        let view = js::trim(view);
        if !view.is_empty() && !views.iter().any(|one| one == view) {
            views.push(view.to_owned());
        }
    }
    Some(views).filter(|views| !views.is_empty())
}

/// What a step result says couldn't be shown (`unverifiedIn`); null where it didn't say.
pub fn unverified_in(value: Option<&Value>) -> Value {
    let Some(lines) = value.and_then(Value::as_array) else {
        return Value::Null;
    };
    let lines = lines
        .iter()
        .filter(|line| line.as_str().is_some_and(|line| !line.is_empty()));
    Value::Array(lines.cloned().collect())
}

/// The descriptions a step result gave its pull requests, by repository (`descriptionsIn`).
pub fn descriptions_in(value: Option<&Value>) -> Option<Map<String, Value>> {
    let given = value.and_then(Value::as_object)?.iter();
    let given =
        given.filter(|(_, text)| text.as_str().is_some_and(|text| !js::trim(text).is_empty()));
    let given: Map<String, Value> = given
        .map(|(slug, text)| (slug.clone(), text.clone()))
        .collect();
    Some(given).filter(|given| !given.is_empty())
}

/// A message's comments on the diff as the thread shows them, each by its id, without the tree it was made on (`keptIn`,
/// `sentOf`); none where it has none that read.
pub fn comments_of(item_id: &str, value: Option<&Value>) -> Option<Vec<Value>> {
    let kept = |one: &Value| {
        let path = text_or_none(one, "path")?;
        let side = text_or_none(one, "side").filter(|side| ["new", "old"].contains(side))?;
        let (start, end) = (number_or_null(one, "start"), number_or_null(one, "end"));
        let note = text_or_none(one, "note")?;
        let code = one.get("code")?.as_array()?;
        if start.is_null() || end.is_null() {
            return None;
        }
        let line = |line: &Value| {
            let kind = text_or_none(line, "kind")
                .filter(|kind| ["context", "added", "removed"].contains(kind))?;
            Some(json!({ "kind": kind, "text": text_or_none(line, "text")? }))
        };
        let code: Vec<Value> = code.iter().filter_map(line).collect();
        let mut comment = Map::new();
        put(&mut comment, "path", Some(path));
        put(&mut comment, "side", Some(side));
        put(&mut comment, "start", Some(start));
        put(&mut comment, "end", Some(end));
        let under = Some(number_or_null(one, "under")).filter(|under| !under.is_null());
        put(&mut comment, "under", under);
        put(&mut comment, "code", Some(code));
        put(&mut comment, "note", Some(note));
        Some(comment)
    };
    let kept = entries(value).iter().filter_map(kept);
    let sent: Vec<Value> = kept
        .enumerate()
        .map(|(index, mut comment)| {
            put(&mut comment, "id", Some(format!("{item_id}:{}", index + 1)));
            Value::Object(comment)
        })
        .collect();
    Some(sent).filter(|sent| !sent.is_empty())
}
