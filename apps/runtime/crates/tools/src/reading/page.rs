//! What an agent's input to a page tool asks of the page beside its conversation, or why it asks nothing, in words for the
//! agent (`pageCallOf`, packages/runtime/src/coordinator/tools/pageTools.ts).

use althar_kit::js;
use althar_rules::json::Json;

use super::screenshot::rounded;
use crate::json::Fields;

const LONGEST_SELECTOR: usize = 4_000;
const LONGEST_ADDRESS: usize = 8_192;
const LONGEST_WORDS: usize = 500;
const LONGEST_KEY: usize = 60;
const LONGEST_VALUE: usize = 500;
const LONGEST_TEXT: usize = 20_000;
const LONGEST_SCRIPT: usize = 20_000;
const MOST_VALUES: usize = 50;
const FARTHEST: f64 = 100_000.0;
const MOST_SAFE: f64 = 9_007_199_254_740_991.0;

const VIEWPORTS: [&str; 5] = ["fit", "desktop", "laptop", "tablet", "phone"];
const MOVES: [&str; 4] = ["back", "forward", "reload", "stop"];

type Read<T> = Result<T, String>;

pub fn read(tool: &str, input: &Json) -> Read<Json> {
    let asks = |op: &str| Fields::default().with("op", op);
    let asked = match tool {
        "page_state" => asks("state"),
        "page_open" => {
            let url = text(input, "url", LONGEST_ADDRESS)?.unwrap_or_default();
            let url = js::trim(url);
            if url.is_empty() {
                return unclear("Give the url of the page, such as http://localhost:5173/.");
            }
            asks("open").with("url", url)
        }
        "page_move" => match one_of(input, "move", &MOVES)? {
            Some(to) => asks("move").with("move", to),
            None => return unclear(format!("Say how to move: {}.", MOVES.join(", "))),
        },
        "page_viewport" => match one_of(input, "viewport", &VIEWPORTS)? {
            Some(viewport) => asks("viewport").with("viewport", viewport),
            None => return unclear(format!("Say which viewport: {}.", VIEWPORTS.join(", "))),
        },
        "page_snapshot" => asks("snapshot").with("target", target(input)?),
        "page_screenshot" => asks("screenshot")
            .with("target", target(input)?)
            .with("fullPage", flag(input, "full_page", false)?),
        "page_logs" => asks("logs")
            .with(
                "since",
                whole(input, "since", 0.0, MOST_SAFE)?.unwrap_or(0.0),
            )
            .with(
                "kind",
                one_of(input, "kind", &["all", "console", "network"])?.unwrap_or("all"),
            ),
        "page_click" => asks("click")
            .with("target", needed(input)?)
            .with(
                "button",
                one_of(input, "button", &["left", "right", "middle"])?.unwrap_or("left"),
            )
            .with("double", flag(input, "double", false)?),
        "page_hover" => asks("hover").with("target", needed(input)?),
        "page_type" => {
            let target = needed(input)?;
            let Some(text) = text(input, "text", LONGEST_TEXT)? else {
                return unclear("Give the text to type.");
            };
            asks("type")
                .with("target", target)
                .with("text", text)
                .with("replace", flag(input, "replace", true)?)
                .with("submit", flag(input, "submit", false)?)
        }
        "page_press" => {
            let key = js::trim(text(input, "key", LONGEST_KEY)?.unwrap_or_default());
            if key.is_empty() {
                return unclear("Say which key, such as Enter, Escape or Control+A.");
            }
            if key.contains(|c: char| c.is_ascii_control()) {
                return unclear(
                    "key should be a key’s name, such as Enter or Control+A. To enter text, use page_type.",
                );
            }
            asks("press")
                .with("key", key)
                .with("target", target(input)?)
        }
        "page_scroll" => {
            let target = target(input)?;
            let to = one_of(input, "to", &["top", "bottom", "up", "down"])?;
            let by = whole(input, "by", -FARTHEST, FARTHEST)?;
            if to.is_some() && by.is_some() {
                return unclear("Give to or by, not both.");
            }
            if to.is_none() && by.is_none() && target.is_none() {
                return unclear(
                    "Say where to scroll: to (top, bottom, up or down) or by (pixels, positive is down), or an element to bring into view.",
                );
            }
            asks("scroll")
                .with("target", target)
                .with("to", to)
                .with("by", by)
        }
        "page_select" => {
            let target = needed(input)?;
            let given = input
                .field("values")
                .and_then(Json::array)
                .unwrap_or_default();
            if given.is_empty() {
                return unclear("Give values: the text or value of each option to choose.");
            }
            if given.len() > MOST_VALUES {
                return unclear(format!("At most {MOST_VALUES} options go in one call."));
            }
            let fits = |one: &Json| {
                (one.text())
                    .is_some_and(|text| !text.is_empty() && js::length(text) <= LONGEST_VALUE)
            };
            if !given.iter().all(fits) {
                return unclear("Each of values should be some text of at most 500 characters.");
            }
            asks("select")
                .with("target", target)
                .with("values", Json::Array(given.to_vec()))
        }
        "page_wait" => {
            let filled =
                |name| Ok(text(input, name, LONGEST_WORDS)?.filter(|text| !text.is_empty()));
            let words: Read<Option<&str>> = filled("text");
            let (words, gone) = (words?, filled("gone")?);
            let target = target(input)?;
            if words.is_none() && gone.is_none() && target.is_none() {
                return unclear(
                    "Say what to wait for: text that shows, gone for text that goes, or an element by ref or selector.",
                );
            }
            asks("wait")
                .with("text", words)
                .with("gone", gone)
                .with("target", target)
                .with(
                    "seconds",
                    whole(input, "seconds", 1.0, 60.0)?.unwrap_or(10.0),
                )
        }
        "page_evaluate" => {
            let script = text(input, "script", LONGEST_SCRIPT)?.unwrap_or_default();
            if js::trim(script).is_empty() {
                return unclear("Give the script to run.");
            }
            asks("evaluate").with("script", script)
        }
        "page_dialog" => asks("dialog")
            .with("accept", flag(input, "accept", true)?)
            .with("text", text(input, "text", LONGEST_TEXT)?),
        _ => return unclear(format!("Althar can’t read what {tool} is given yet.")),
    };
    Ok(asked.object())
}

fn unclear<T>(why: impl Into<String>) -> Read<T> {
    Err(why.into())
}

/// What an input gives a field: none where it is absent or null.
fn given<'a>(input: &'a Json, name: &str) -> Option<&'a Json> {
    input.field(name).filter(|value| **value != Json::Null)
}

fn text<'a>(input: &'a Json, name: &str, longest: usize) -> Read<Option<&'a str>> {
    let Some(value) = given(input, name) else {
        return Ok(None);
    };
    let Some(text) = value.text() else {
        return unclear(format!("{name} should be text."));
    };
    let long = js::length(text);
    if long > longest {
        return unclear(format!(
            "{name} is {long} characters long; at most {} go in one call.",
            in_thousands(longest)
        ));
    }
    if text.contains('\0') {
        return unclear(format!("{name} can’t hold a null character."));
    }
    Ok(Some(text))
}

fn flag(input: &Json, name: &str, otherwise: bool) -> Read<bool> {
    match given(input, name) {
        None => Ok(otherwise),
        Some(Json::Bool(value)) => Ok(*value),
        Some(_) => unclear(format!("{name} should be true or false.")),
    }
}

fn one_of<'a>(input: &Json, name: &str, allowed: &[&'a str]) -> Read<Option<&'a str>> {
    let Some(value) = given(input, name) else {
        return Ok(None);
    };
    match allowed.iter().find(|one| value.text() == Some(one)) {
        Some(found) => Ok(Some(found)),
        None => unclear(format!("{name} should be one of {}.", allowed.join(", "))),
    }
}

fn whole(input: &Json, name: &str, least: f64, most: f64) -> Read<Option<f64>> {
    match given(input, name) {
        None => Ok(None),
        Some(Json::Number(value)) if value.is_finite() => {
            Ok(Some(rounded(*value).clamp(least, most)))
        }
        Some(_) => unclear(format!("{name} should be a number.")),
    }
}

/// The element an input names, by `ref` or `selector`, one of the two: none where it names none.
fn target(input: &Json) -> Read<Option<Json>> {
    let named = text(input, "ref", 100)?.filter(|text| !js::trim(text).is_empty());
    let selected = text(input, "selector", LONGEST_SELECTOR)?
        .map(js::trim)
        .filter(|text| !text.is_empty());
    match (named, selected) {
        (Some(_), Some(_)) => unclear("Name the element by ref or by selector, not both."),
        (Some(named), None) => match reference(named) {
            Some(found) => Ok(Some(Fields::default().with("ref", found).object())),
            None => unclear(format!(
                "{named} isn’t a reference. Take one from page_snapshot, such as e12, or give a selector."
            )),
        },
        (None, Some(selector)) => Ok(Some(Fields::default().with("selector", selector).object())),
        (None, None) => Ok(None),
    }
}

fn needed(input: &Json) -> Read<Json> {
    match target(input)? {
        Some(target) => Ok(target),
        None => unclear(
            "Say which element: its ref from page_snapshot, such as e12, or a CSS selector.",
        ),
    }
}

/// A reference as `page_snapshot` writes it, `e12`; `[ref=e12]` and `ref=e12`, as the snapshot prints them, are read as it.
fn reference(raw: &str) -> Option<String> {
    let raw = js::trim(raw).to_lowercase();
    let bare = raw
        .strip_prefix("[ref=")
        .or_else(|| raw.strip_prefix("ref="))
        .unwrap_or(&raw);
    let bare = bare.strip_suffix(']').unwrap_or(bare);
    let digits = bare.strip_prefix('e')?;
    let counts =
        (1..=9).contains(&digits.len()) && digits.bytes().all(|digit| digit.is_ascii_digit());
    counts.then(|| bare.to_owned())
}

/// A whole number as English writes it, with a comma at each thousand.
fn in_thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut written = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            written.push(',');
        }
        written.push(digit);
    }
    written
}
