//! How the runtime's tools reach the page beside a conversation (ADR-100, agents driving pages), as far as it is
//! reading: what comes over the runtime's private line is read as untrusted, as anything crossing a process is. It
//! counts only for a page named by an owner id that is a task's or a project's, and a call that is one of the ones the
//! tools make, every field of it checked. What can't be read is answered in words, never thrown.
//!
//! Ports `apps/desktop/src/main/browser/bridge.ts` and the call types of `packages/runtime/src/kit/bridges/pageBridge.ts`
//! (`PageCall`, `PageTarget`, `WAIT`, `LONGEST_SCRIPT`, `LONGEST_TEXT`, `PAGE_OPS`). What `bridgeOf` does beyond
//! reading, which is Electron's and the runtime's process wiring (who the sender is, the calls under way and their
//! `AbortController`s, driving `Pages`), is not here: this module gives the reads it makes ([`call_of`],
//! [`read_request`], [`parse_message`]) and the words it answers with ([`could_not`]). Lengths are counted in UTF-16
//! code units, as JavaScript counts them. A number the wire can't carry in JSON (`NaN`, infinities) can't arrive here,
//! so no check for one is needed; it would have been refused in any case.
//!
//! The few words of `drive.ts`'s `words` and the viewports of `devices.ts` that the reads need are copied below as
//! private items, as those modules are ported on their own.

use serde::Serialize;
use serde_json::Value;

use crate::cookies::{Owner, owner_of};

const MALFORMED: &str = "That isn’t a request Althar’s pages take.";
const SAY_WHICH: &str = "Say which element: a ref from page_snapshot, or a CSS selector.";
/// An address that isn't a web address, typed in to open (`words.notAnAddress` of `drive.ts`).
const NOT_AN_ADDRESS: &str =
    "That isn’t a web address. Give one such as http://localhost:5173/ or example.com.";
/// A page that isn't one of the owner's (`words.noPage` of `drive.ts`).
const NO_PAGE: &str = "That isn’t a page Althar can open.";

/// The words for a page that couldn't do what was asked (`words.couldNot` of `drive.ts`).
pub fn could_not(why: &str) -> String {
    format!("The page couldn’t do that: {why}")
}

/// The words for an owner that is no task's or project's.
pub fn no_page() -> &'static str {
    NO_PAGE
}

/// A viewport a page is drawn at (`isViewport` of `devices.ts`).
fn viewport_of(value: &Value) -> Option<PageViewport> {
    match value.as_str()? {
        "fit" => Some(PageViewport::Fit),
        "desktop" => Some(PageViewport::Desktop),
        "laptop" => Some(PageViewport::Laptop),
        "tablet" => Some(PageViewport::Tablet),
        "phone" => Some(PageViewport::Phone),
        _ => None,
    }
}

const SELECTOR: usize = 4_000;
const ADDRESS: usize = 8_192;
const WORDS: usize = 500;
const KEY: usize = 64;
const VALUES: usize = 100;

/// The least and most a wait may last, in seconds, and what it lasts without being told.
#[derive(Debug, Clone, Copy)]
pub struct Wait {
    pub least: f64,
    pub most: f64,
    pub usual: f64,
}

pub const WAIT: Wait = Wait {
    least: 1.0,
    most: 60.0,
    usual: 10.0,
};

/// The longest a script an agent runs may be, in characters.
pub const LONGEST_SCRIPT: usize = 20_000;

/// The most text one `type` call may enter, in characters.
pub const LONGEST_TEXT: usize = 20_000;

/// An element the agent names: a reference from its last snapshot (`e12`), or a CSS selector. One of the two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum PageTarget {
    #[serde(rename = "ref")]
    Ref(String),
    #[serde(rename = "selector")]
    Selector(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PageMoveWord {
    Back,
    Forward,
    Reload,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PageViewport {
    Fit,
    Desktop,
    Laptop,
    Tablet,
    Phone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogKind {
    All,
    Console,
    Network,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScrollTo {
    Top,
    Bottom,
    Up,
    Down,
}

/// What an agent asks of a page. Each is checked again where it is carried out. Serialized, it has the shape the
/// runtime sends: `{ "op": "click", "target": { "ref": "e12" }, … }`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum PageCall {
    /// What is open beside the conversation, without waking or opening anything.
    State,
    /// Goes to an address; opens the page beside the conversation where none is open, wakes one asleep.
    Open {
        url: String,
    },
    Move {
        r#move: PageMoveWord,
    },
    Viewport {
        viewport: PageViewport,
    },
    Snapshot {
        target: Option<PageTarget>,
    },
    /// The page at its viewport, or its whole length; or one element.
    #[serde(rename_all = "camelCase")]
    Screenshot {
        target: Option<PageTarget>,
        full_page: bool,
    },
    /// Console messages and failed requests after `since` (0 is from the start); `kind` narrows them.
    Logs {
        since: u64,
        kind: LogKind,
    },
    Click {
        target: PageTarget,
        button: Button,
        double: bool,
    },
    Hover {
        target: PageTarget,
    },
    Type {
        target: PageTarget,
        text: String,
        replace: bool,
        submit: bool,
    },
    /// A key or a chord (`Enter`, `Control+A`, `ControlOrMeta+K`), to the element named, else to whatever has the page's focus.
    Press {
        key: String,
        target: Option<PageTarget>,
    },
    Scroll {
        target: Option<PageTarget>,
        to: Option<ScrollTo>,
        by: Option<f64>,
    },
    Select {
        target: PageTarget,
        values: Vec<String>,
    },
    /// Waits up to `seconds` until the page shows `text`, no longer shows the words in `gone`, and has the element
    /// `target` (those given, all of them), and says whether it came about.
    Wait {
        text: Option<String>,
        gone: Option<String>,
        target: Option<PageTarget>,
        seconds: f64,
    },
    /// Runs a script in an isolated world of the page: its DOM, none of its scripts' variables, nothing of Althar's.
    Evaluate {
        script: String,
    },
    /// Answers the dialog the page shows (an alert, a confirm, a prompt): `accept` is OK, else Cancel; `text` is a
    /// prompt's answer, its own text where `None`.
    Dialog {
        accept: bool,
        text: Option<String>,
    },
}

/// Every operation a call may name.
pub const PAGE_OPS: [&str; 16] = [
    "state",
    "open",
    "move",
    "viewport",
    "snapshot",
    "screenshot",
    "logs",
    "click",
    "hover",
    "type",
    "press",
    "scroll",
    "select",
    "wait",
    "evaluate",
    "dialog",
];

static NULL: Value = Value::Null;

/// A field of a record, `null` where it is missing (JavaScript's `undefined` and `null` read alike here).
fn field<'a>(record: &'a Value, name: &str) -> &'a Value {
    record.get(name).unwrap_or(&NULL)
}

/// A string of `least..=longest` UTF-16 code units with no NUL in it.
fn text_of(value: &Value, longest: usize, least: usize) -> Option<&str> {
    let text = value.as_str()?;
    let length = text.encode_utf16().count();
    (length >= least && length <= longest && !text.contains('\0')).then_some(text)
}

/// `e` and one to nine digits.
fn is_ref(text: &str) -> bool {
    text.strip_prefix('e').is_some_and(|digits| {
        (1..=9).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
    })
}

/// An element as named, exactly one of a ref and a selector: `Ok(None)` where none is named; `Err` where what is named can't be read.
fn target_in(value: &Value) -> Result<Option<PageTarget>, ()> {
    if value.is_null() {
        return Ok(None);
    }
    if !value.is_object() {
        return Err(());
    }
    let (reference, selector) = (field(value, "ref"), field(value, "selector"));
    let (has_ref, has_selector) = (!reference.is_null(), !selector.is_null());
    if has_ref == has_selector {
        return Err(());
    }
    if has_ref {
        return match reference.as_str() {
            Some(found) if is_ref(found) => Ok(Some(PageTarget::Ref(found.to_string()))),
            _ => Err(()),
        };
    }
    text_of(selector, SELECTOR, 1)
        .map(|found| Some(PageTarget::Selector(found.to_string())))
        .ok_or(())
}

/// Text that may be left out: `Ok(None)` where it is; `Err` where what is there can't be read.
fn optional_text(value: &Value) -> Result<Option<String>, ()> {
    if value.is_null() {
        return Ok(None);
    }
    text_of(value, WORDS, 1)
        .map(|found| Some(found.to_string()))
        .ok_or(())
}

/// A finite number.
fn number_of(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite())
}

/// A call as the runtime's tools make it, every field checked; the words of why not, where it can't be read.
pub fn call_of(value: &Value) -> Result<PageCall, &'static str> {
    if !value.is_object() {
        return Err(MALFORMED);
    }
    let Some(op) = field(value, "op").as_str() else {
        return Err(MALFORMED);
    };
    if !PAGE_OPS.contains(&op) {
        return Err(MALFORMED);
    }
    let target = |name: &str| target_in(field(value, name));
    match op {
        "state" => Ok(PageCall::State),
        "open" => match text_of(field(value, "url"), ADDRESS, 1) {
            Some(url) => Ok(PageCall::Open {
                url: url.to_string(),
            }),
            None => Err(NOT_AN_ADDRESS),
        },
        "move" => {
            let r#move = match field(value, "move").as_str() {
                Some("back") => PageMoveWord::Back,
                Some("forward") => PageMoveWord::Forward,
                Some("reload") => PageMoveWord::Reload,
                Some("stop") => PageMoveWord::Stop,
                _ => return Err(MALFORMED),
            };
            Ok(PageCall::Move { r#move })
        }
        "viewport" => match viewport_of(field(value, "viewport")) {
            Some(viewport) => Ok(PageCall::Viewport { viewport }),
            None => Err(MALFORMED),
        },
        "snapshot" => Ok(PageCall::Snapshot {
            target: target("target").map_err(|()| MALFORMED)?,
        }),
        "screenshot" => {
            let target = target("target").map_err(|()| MALFORMED)?;
            match field(value, "fullPage").as_bool() {
                Some(full_page) => Ok(PageCall::Screenshot { target, full_page }),
                None => Err(MALFORMED),
            }
        }
        "logs" => {
            let since = number_of(field(value, "since"))
                .filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n <= 1_000_000_000.0);
            let Some(since) = since else {
                return Err(MALFORMED);
            };
            let kind = match field(value, "kind").as_str() {
                Some("all") => LogKind::All,
                Some("console") => LogKind::Console,
                Some("network") => LogKind::Network,
                _ => return Err(MALFORMED),
            };
            Ok(PageCall::Logs {
                since: since as u64,
                kind,
            })
        }
        "click" => {
            let target = target("target");
            if matches!(target, Ok(None)) {
                return Err(SAY_WHICH);
            }
            let button = match field(value, "button").as_str() {
                Some("left") => Button::Left,
                Some("right") => Button::Right,
                Some("middle") => Button::Middle,
                _ => return Err(MALFORMED),
            };
            match (target, field(value, "double").as_bool()) {
                (Ok(Some(target)), Some(double)) => Ok(PageCall::Click {
                    target,
                    button,
                    double,
                }),
                _ => Err(MALFORMED),
            }
        }
        "hover" => match target("target") {
            Ok(None) => Err(SAY_WHICH),
            Ok(Some(target)) => Ok(PageCall::Hover { target }),
            Err(()) => Err(MALFORMED),
        },
        "type" => {
            let target = target("target");
            if matches!(target, Ok(None)) {
                return Err(SAY_WHICH);
            }
            let text = text_of(field(value, "text"), LONGEST_TEXT, 0);
            match (
                target,
                text,
                field(value, "replace").as_bool(),
                field(value, "submit").as_bool(),
            ) {
                (Ok(Some(target)), Some(text), Some(replace), Some(submit)) => Ok(PageCall::Type {
                    target,
                    text: text.to_string(),
                    replace,
                    submit,
                }),
                _ => Err(MALFORMED),
            }
        }
        "press" => {
            let target = target("target");
            match (target, text_of(field(value, "key"), KEY, 1)) {
                (Ok(target), Some(key)) => Ok(PageCall::Press {
                    key: key.to_string(),
                    target,
                }),
                _ => Err(MALFORMED),
            }
        }
        "scroll" => {
            let target = target("target").map_err(|()| MALFORMED)?;
            let to = match field(value, "to").as_str() {
                None if field(value, "to").is_null() => None,
                Some("top") => Some(ScrollTo::Top),
                Some("bottom") => Some(ScrollTo::Bottom),
                Some("up") => Some(ScrollTo::Up),
                Some("down") => Some(ScrollTo::Down),
                _ => return Err(MALFORMED),
            };
            let by = field(value, "by");
            let by = if by.is_null() {
                None
            } else {
                match number_of(by) {
                    Some(number) if number.abs() <= 100_000.0 => Some(number),
                    _ => return Err(MALFORMED),
                }
            };
            Ok(PageCall::Scroll { target, to, by })
        }
        "select" => {
            let target = target("target");
            if matches!(target, Ok(None)) {
                return Err(SAY_WHICH);
            }
            let (Ok(Some(target)), Some(list)) = (target, field(value, "values").as_array()) else {
                return Err(MALFORMED);
            };
            if list.is_empty() || list.len() > VALUES {
                return Err(MALFORMED);
            }
            let mut values = Vec::with_capacity(list.len());
            for one in list {
                match text_of(one, WORDS, 0) {
                    Some(found) => values.push(found.to_string()),
                    None => return Err(MALFORMED),
                }
            }
            Ok(PageCall::Select { target, values })
        }
        "wait" => {
            let text = optional_text(field(value, "text"));
            let gone = optional_text(field(value, "gone"));
            let target = target("target");
            let (Ok(text), Ok(gone), Ok(target)) = (text, gone, target) else {
                return Err(MALFORMED);
            };
            match number_of(field(value, "seconds")) {
                Some(seconds) if (WAIT.least..=WAIT.most).contains(&seconds) => {
                    Ok(PageCall::Wait {
                        text,
                        gone,
                        target,
                        seconds,
                    })
                }
                _ => Err(MALFORMED),
            }
        }
        "evaluate" => match text_of(field(value, "script"), LONGEST_SCRIPT, 1) {
            Some(script) => Ok(PageCall::Evaluate {
                script: script.to_string(),
            }),
            None => Err(MALFORMED),
        },
        "dialog" => {
            let Some(accept) = field(value, "accept").as_bool() else {
                return Err(MALFORMED);
            };
            let text = field(value, "text");
            if text.is_null() {
                return Ok(PageCall::Dialog { accept, text: None });
            }
            match text_of(text, LONGEST_TEXT, 0) {
                Some(text) => Ok(PageCall::Dialog {
                    accept,
                    text: Some(text.to_string()),
                }),
                None => Err(MALFORMED),
            }
        }
        _ => Err(MALFORMED),
    }
}

/// A page call in words, as far as reading it goes: the owner and the call read, or the words of why not (an
/// `error` for the runtime). What `request` of `bridge.ts` does before it drives the page; the driving is the helper's.
pub fn read_request(owner: &Value, call: &Value) -> Result<(Owner, PageCall), String> {
    let Some(named) = owner_of(owner) else {
        return Err(NO_PAGE.to_string());
    };
    let checked = call_of(call).map_err(str::to_string)?;
    Ok((named, checked))
}

/// What a message that came to main is, once it is known to be from the runtime process (`handle` of `bridge.ts`).
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming<'a> {
    /// Not a page call or a cancel: left alone (`handle` answers `false`).
    NotForPages,
    /// A page message that names no request to answer: ignored (`handle` answers `true`).
    NoRequest,
    /// The runtime giving up on a call: what hasn't begun isn't done.
    Cancel { request_id: &'a str },
    /// A page call to read and drive, and answer under its request id.
    Call {
        request_id: &'a str,
        owner: &'a Value,
        call: &'a Value,
    },
}

/// Reads a message from the runtime: its type and the request it is about.
pub fn parse_message(message: &Value) -> Incoming<'_> {
    if !message.is_object() {
        return Incoming::NotForPages;
    }
    let kind = field(message, "type").as_str();
    if kind != Some("page") && kind != Some("page-cancel") {
        return Incoming::NotForPages;
    }
    let request_id = match field(message, "requestId").as_str() {
        Some(id) if !id.is_empty() && id.encode_utf16().count() <= 100 => id,
        _ => return Incoming::NoRequest,
    };
    if kind == Some("page-cancel") {
        return Incoming::Cancel { request_id };
    }
    Incoming::Call {
        request_id,
        owner: field(message, "owner"),
        call: field(message, "call"),
    }
}
