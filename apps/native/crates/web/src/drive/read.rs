//! What the in-page driver may answer, read as untrusted, as anything from a page is: each reader gives the answer
//! whole, with every part what it should be, or `None`. Ports the "What the in-page driver may answer" part of
//! `apps/desktop/src/main/browser/drive.ts`.

use serde_json::Value;

use crate::driving::{
    Chosen, Described, Failed, Filled, Found, Layout, Located, Point, Scrolled, ScrolledTo,
    Snapshot,
};
use crate::picked::{BoxRect, is_record, picked_of, text_in, units};

use super::LONGEST_ANSWER;

const SIDE: f64 = 100_000.0;

fn number_in(value: Option<&Value>) -> Option<f64> {
    let n = value?.as_f64()?;
    (-SIDE * 10.0..=SIDE * 10.0).contains(&n).then_some(n)
}

fn box_in(value: Option<&Value>) -> Option<BoxRect> {
    let value = value?;
    if !is_record(value) {
        return None;
    }
    Some(BoxRect {
        x: number_in(value.get("x"))?,
        y: number_in(value.get("y"))?,
        width: number_in(value.get("width"))?,
        height: number_in(value.get("height"))?,
    })
}

/// `e12`: an `e` and one to nine digits.
fn is_ref(text: &str) -> bool {
    text.strip_prefix('e').is_some_and(|digits| {
        (1..=9).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
    })
}

fn why_of(value: &Value) -> Option<String> {
    text_in(value.get("why"), 500).map(str::to_string)
}

/// `{ ok: false, why }` read; `Some(None)`'s inner part is the failure, or `None` where it isn't one.
fn failure(value: &Value) -> Option<Option<Failed>> {
    if value.get("ok") == Some(&Value::Bool(false)) {
        return Some(why_of(value).map(|why| Failed { why }));
    }
    None
}

fn is_true(value: &Value) -> bool {
    value.get("ok") == Some(&Value::Bool(true))
}

/// The driver's answer to `locate`, where every part is what it should be; `None` for anything else.
pub fn located_of(value: &Value) -> Option<Located> {
    if !is_record(value) {
        return None;
    }
    if let Some(failed) = failure(value) {
        return failed.map(Err);
    }
    if !is_true(value) {
        return None;
    }
    let r#ref = text_in(value.get("ref"), 12)?;
    let role = text_in(value.get("role"), 60)?;
    let name = text_in(value.get("name"), 300)?;
    let rect = box_in(value.get("rect"))?;
    let at = value.get("at").filter(|at| is_record(at))?;
    let (x, y) = (number_in(at.get("x"))?, number_in(at.get("y"))?);
    let picked = picked_of(value.get("picked")?)?;
    let covered = match value.get("covered")? {
        Value::Null => None,
        other => Some(text_in(Some(other), 120)?.to_string()),
    };
    if !is_ref(r#ref) {
        return None;
    }
    Some(Ok(Found {
        r#ref: r#ref.to_string(),
        role: role.to_string(),
        name: name.to_string(),
        rect,
        at: Point { x, y },
        picked,
        covered,
        disabled: value.get("disabled")?.as_bool()?,
        editable: value.get("editable")?.as_bool()?,
        in_view: value.get("inView")?.as_bool()?,
    }))
}

const LONGEST_SNAPSHOT: usize = 200_000;

pub fn snapshot_of(value: &Value) -> Option<Result<Snapshot, Failed>> {
    if !is_record(value) {
        return None;
    }
    if let Some(failed) = failure(value) {
        return failed.map(Err);
    }
    let text = text_in(value.get("text"), LONGEST_SNAPSHOT)?;
    let nodes = number_in(value.get("nodes"))?;
    if !is_true(value) {
        return None;
    }
    Some(Ok(Snapshot {
        text: text.to_string(),
        nodes,
        truncated: value.get("truncated")?.as_bool()?,
    }))
}

pub fn layout_of(value: &Value) -> Option<Layout> {
    if !is_record(value) {
        return None;
    }
    Some(Layout {
        width: number_in(value.get("width"))?,
        height: number_in(value.get("height"))?,
        scroll_x: number_in(value.get("scrollX"))?,
        scroll_y: number_in(value.get("scrollY"))?,
        content_width: number_in(value.get("contentWidth"))?,
        content_height: number_in(value.get("contentHeight"))?,
    })
}

pub fn scrolled_of(value: &Value) -> Option<Scrolled> {
    if !is_record(value) {
        return None;
    }
    if let Some(failed) = failure(value) {
        return failed.map(Err);
    }
    let (x, y) = (number_in(value.get("x"))?, number_in(value.get("y"))?);
    if !is_true(value) {
        return None;
    }
    Some(Ok(ScrolledTo {
        x,
        y,
        at_start: value.get("atStart")?.as_bool()?,
        at_end: value.get("atEnd")?.as_bool()?,
    }))
}

pub fn filled_of(value: &Value) -> Option<Filled> {
    if !is_record(value) {
        return None;
    }
    if let Some(failed) = failure(value) {
        return failed.map(Err);
    }
    let text = text_in(value.get("value"), LONGEST_ANSWER)?;
    is_true(value).then(|| Ok(text.to_string()))
}

pub fn chosen_of(value: &Value) -> Option<Chosen> {
    if !is_record(value) {
        return None;
    }
    if let Some(failed) = failure(value) {
        return failed.map(Err);
    }
    let list = value
        .get("chosen")?
        .as_array()
        .filter(|list| list.len() <= 100)?;
    if !is_true(value) {
        return None;
    }
    let chosen = list
        .iter()
        .map(|one| text_in(Some(one), 500).map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    Some(Ok(chosen))
}

pub fn described_of(value: &Value) -> Option<Described> {
    if !is_record(value) {
        return None;
    }
    if let Some(failed) = failure(value) {
        return failed.map(Err);
    }
    let picked = picked_of(value.get("picked")?)?;
    is_true(value).then_some(Ok(picked))
}

/// The driver's plain yes or no, `{ ok: true }` or `{ ok: false, why }`.
pub fn done_of(value: &Value) -> Option<Result<crate::driving::Done, Failed>> {
    if !is_record(value) {
        return None;
    }
    if is_true(value) {
        return Some(Ok(crate::driving::Done));
    }
    failure(value)?.map(Err)
}

/// The count of real presses, keys and wheel turns; `None` where the page didn't answer with a count.
pub fn input_of(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

/// A script's answer as text, cut where it is long. `None` is JavaScript's `undefined`.
pub fn answer_of(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "undefined".to_string();
    };
    let text = match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other)
            .unwrap_or_else(|_| "(a value that can’t be shown as text)".to_string()),
    };
    if units(&text) > LONGEST_ANSWER {
        format!(
            "{}\n… (cut at {LONGEST_ANSWER} characters)",
            crate::picked::cut(&text, LONGEST_ANSWER)
        )
    } else {
        text
    }
}
