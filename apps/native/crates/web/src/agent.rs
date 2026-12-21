//! An agent driving a page over CEF's DevTools API, as `main/browser/pages.ts` drove Electron's
//! `webContents.debugger`: the same in-page driver (Electron's overlay bundle, `src/overlay/driver.ts`, built to
//! `dist/overlay/overlay.js`) run in an isolated world of the page, asked for what it reads and answering with plain
//! data read as untrusted ([`crate::drive`]'s readers); and real input through `Input.*`, as Chromium takes a device's.
//!
//! What is the window's to do (opening a page beside the conversation, moving it, its viewport, its line) stays with
//! the caller: [`Agent::run`] carries out the calls that read or drive an open page, and says so for the others.
//!
//! Not yet ported from pages.ts: yielding to the person mid-action (`personUsed`), the comment overlay's marks, and
//! the console and network logs, which need the page's events kept from the moment it opens (`Runtime.enable`,
//! `Network.enable`) by whoever holds the page.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::bridge::{Button, PageCall, PageTarget, ScrollTo};
use crate::drive::keys::{chord_of, key_events};
use crate::drive::read::{
    chosen_of, done_of, filled_of, layout_of, located_of, scrolled_of, snapshot_of,
};
use crate::drive::{LONGEST_ANSWER, PACE, TALLEST};
use crate::driving::{Done, Failed, Layout, Located, Target};
use crate::web::Devtools;

/// What an agent's call to a page gives back: words, and for a screenshot, the picture (a PNG as base64).
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    pub picture: Option<Picture>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub png: String,
    pub width: u32,
    pub height: u32,
}

/// A page's DevTools, as the agent needs them; a test gives its own.
pub trait Cdp {
    fn call(&self, method: &str, params: Value, within: Duration) -> Result<Value, String>;
}

impl Cdp for Devtools {
    fn call(&self, method: &str, params: Value, within: Duration) -> Result<Value, String> {
        Devtools::call(self, method, params, within)
    }
}

/// The isolated world the in-page driver runs in, as Electron's `WORLD` (neither the page's nor a preload's).
const DRIVER_WORLD: &str = "althar-driver";
/// The isolated world an agent's own scripts run in (`page_evaluate`), apart from the driver's.
const EVAL_WORLD: &str = "althar-evaluate";

const UNREADABLE: &str = "Althar couldn’t read the page’s answer.";

/// An agent's hold on one page.
pub struct Agent<'a, C: Cdp> {
    cdp: &'a C,
    overlay: &'a str,
    mac: bool,
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn failed(why: impl Into<String>) -> Failed {
    Failed { why: why.into() }
}

fn target_json(target: &Target) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(found) = &target.r#ref {
        out.insert("ref".into(), json!(found));
    }
    if let Some(selector) = &target.selector {
        out.insert("selector".into(), json!(selector));
    }
    Value::Object(out)
}

fn target_of(target: &PageTarget) -> Target {
    match target {
        PageTarget::Ref(found) => Target {
            r#ref: Some(found.clone()),
            selector: None,
        },
        PageTarget::Selector(selector) => Target {
            r#ref: None,
            selector: Some(selector.clone()),
        },
    }
}

fn cut(text: String) -> String {
    if text.chars().count() <= LONGEST_ANSWER {
        return text;
    }
    let mut out: String = text.chars().take(LONGEST_ANSWER).collect();
    out.push('…');
    out
}

impl<'a, C: Cdp> Agent<'a, C> {
    /// `overlay` is the in-page driver's script; `mac` whether `ControlOrMeta` means Meta.
    pub fn new(cdp: &'a C, overlay: &'a str, mac: bool) -> Self {
        Self { cdp, overlay, mac }
    }

    fn cdp(&self, method: &str, params: Value) -> Result<Value, String> {
        self.cdp.call(method, params, ms(PACE.script))
    }

    /// A fresh isolated world in the page's main frame: a world lasts as long as its document.
    fn world(&self, name: &str) -> Result<i64, String> {
        let tree = self.cdp("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"]
            .as_str()
            .ok_or(UNREADABLE)?
            .to_owned();
        let made = self.cdp(
            "Page.createIsolatedWorld",
            json!({ "frameId": frame, "worldName": name }),
        )?;
        made["executionContextId"]
            .as_i64()
            .ok_or_else(|| UNREADABLE.to_owned())
    }

    fn evaluate_in(&self, context: i64, expression: &str, gesture: bool) -> Result<Value, String> {
        let answer = self.cdp(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "contextId": context,
                "returnByValue": true,
                "awaitPromise": true,
                "userGesture": gesture,
            }),
        )?;
        if let Some(thrown) = answer.get("exceptionDetails") {
            let words = thrown["exception"]["description"]
                .as_str()
                .or_else(|| thrown["text"].as_str())
                .unwrap_or("the script threw");
            return Err(words.to_owned());
        }
        Ok(answer["result"]["value"].clone())
    }

    /// Asks the in-page driver: its world made and its script run where the document has none yet.
    pub fn ask(&self, method: &str, args: &[Value]) -> Result<Value, String> {
        let context = self.world(DRIVER_WORLD)?;
        let installed = self.evaluate_in(
            context,
            "typeof globalThis.__altharDriver === 'object'",
            false,
        )?;
        if installed != Value::Bool(true) {
            self.evaluate_in(context, &format!("{}\n;true", self.overlay), false)?;
        }
        let args: Vec<String> = args.iter().map(Value::to_string).collect();
        self.evaluate_in(
            context,
            &format!("globalThis.__altharDriver.{method}({})", args.join(", ")),
            false,
        )
    }

    fn mouse(
        &self,
        kind: &str,
        x: f64,
        y: f64,
        button: &str,
        clicks: u32,
    ) -> Result<Value, String> {
        let buttons = match (kind, button) {
            ("mousePressed", "left") => 1,
            ("mousePressed", "right") => 2,
            ("mousePressed", "middle") => 4,
            _ => 0,
        };
        self.cdp(
            "Input.dispatchMouseEvent",
            json!({ "type": kind, "x": x, "y": y, "button": button, "buttons": buttons, "clickCount": clicks, "pointerType": "mouse" }),
        )
    }

    /// Finds an element, scrolled into view, or why not.
    pub fn locate(&self, target: &Target) -> Located {
        let value = self
            .ask("locate", &[target_json(target), json!(true)])
            .map_err(failed)?;
        located_of(&value).unwrap_or_else(|| Err(failed(UNREADABLE)))
    }

    pub fn layout(&self) -> Option<Layout> {
        self.ask("layout", &[]).ok().as_ref().and_then(layout_of)
    }

    fn done(&self, method: &str, target: &Target) -> Result<Done, Failed> {
        let value = self.ask(method, &[target_json(target)]).map_err(failed)?;
        done_of(&value).unwrap_or_else(|| Err(failed(UNREADABLE)))
    }

    fn strike(&self, key: &str) -> Result<(), String> {
        let chord = chord_of(key, self.mac);
        let strokes = chord?;
        for event in key_events(&strokes, self.mac) {
            self.cdp("Input.dispatchKeyEvent", event)?;
        }
        Ok(())
    }

    /// Carries out a call on the open page, in words for the agent; one that is the window's says so.
    pub fn run(&self, call: &PageCall) -> Result<Answer, String> {
        let said = |text: String| {
            Ok(Answer {
                text: cut(text),
                picture: None,
            })
        };
        match call {
            PageCall::Snapshot { target } => {
                let scope = target
                    .as_ref()
                    .map(|target| target_json(&target_of(target)))
                    .unwrap_or(Value::Null);
                let value = self.ask("snapshot", &[scope])?;
                match snapshot_of(&value) {
                    Some(Ok(snapshot)) => said(snapshot.text),
                    Some(Err(why)) => Err(why.why),
                    None => Err(UNREADABLE.into()),
                }
            }
            PageCall::Screenshot { target, full_page } => {
                self.screenshot(target.as_ref().map(target_of), *full_page)
            }
            PageCall::Click {
                target,
                button,
                double,
            } => {
                let found = self.locate(&target_of(target)).map_err(|why| why.why)?;
                let button = match button {
                    Button::Left => "left",
                    Button::Right => "right",
                    Button::Middle => "middle",
                };
                let (x, y) = (found.at.x, found.at.y);
                self.mouse("mouseMoved", x, y, "none", 0)?;
                let times = if *double { 2 } else { 1 };
                for count in 1..=times {
                    self.mouse("mousePressed", x, y, button, count)?;
                    self.mouse("mouseReleased", x, y, button, count)?;
                }
                said(format!("Clicked {} “{}”.", found.role, found.name))
            }
            PageCall::Hover { target } => {
                let found = self.locate(&target_of(target)).map_err(|why| why.why)?;
                self.mouse("mouseMoved", found.at.x, found.at.y, "none", 0)?;
                said(format!("Hovering over {} “{}”.", found.role, found.name))
            }
            PageCall::Type {
                target,
                text,
                replace,
                submit,
            } => {
                let target = target_of(target);
                self.done("focus", &target).map_err(|why| why.why)?;
                if *replace {
                    self.done("selectAll", &target).map_err(|why| why.why)?;
                }
                self.cdp("Input.insertText", json!({ "text": text }))?;
                // Where real typing didn't take (a field that ignores inserted text), the value is set as typing would.
                let now = self.ask("valueOf", &[target_json(&target)])?;
                if !now
                    .as_str()
                    .is_some_and(|value| value.contains(text.as_str()))
                {
                    let value =
                        self.ask("fill", &[target_json(&target), json!(text), json!(replace)])?;
                    filled_of(&value)
                        .unwrap_or_else(|| Err(failed(UNREADABLE)))
                        .map_err(|why| why.why)?;
                }
                if *submit {
                    self.strike("Enter")?;
                }
                said(format!(
                    "Typed {} characters{}.",
                    text.chars().count(),
                    if *submit { " and pressed Enter" } else { "" }
                ))
            }
            PageCall::Press { key, target } => {
                if let Some(target) = target {
                    self.done("focus", &target_of(target))
                        .map_err(|why| why.why)?;
                }
                self.strike(key)?;
                said(format!("Pressed {key}."))
            }
            PageCall::Scroll { target, to, by } => {
                let scope = target
                    .as_ref()
                    .map(|target| target_json(&target_of(target)))
                    .unwrap_or(Value::Null);
                let to = to.map(|to| match to {
                    ScrollTo::Top => "top",
                    ScrollTo::Bottom => "bottom",
                    ScrollTo::Up => "up",
                    ScrollTo::Down => "down",
                });
                let value = self.ask("scroll", &[scope, json!(to), json!(by)])?;
                let scrolled = scrolled_of(&value)
                    .unwrap_or_else(|| Err(failed(UNREADABLE)))
                    .map_err(|why| why.why)?;
                said(format!(
                    "Scrolled to {}, {}.",
                    scrolled.x.round(),
                    scrolled.y.round()
                ))
            }
            PageCall::Select { target, values } => {
                let value =
                    self.ask("select", &[target_json(&target_of(target)), json!(values)])?;
                let chosen = chosen_of(&value)
                    .unwrap_or_else(|| Err(failed(UNREADABLE)))
                    .map_err(|why| why.why)?;
                said(format!("Chose {}.", chosen.join(", ")))
            }
            PageCall::Wait {
                text,
                gone,
                target,
                seconds,
            } => {
                let has = |query: Value| {
                    self.ask("has", &[query])
                        .map(|found| found == Value::Bool(true))
                };
                // What the wait still lacks, each asked as its own query, as pages.ts's `unmet` asks.
                let unmet = || -> Result<Vec<String>, String> {
                    let mut lacking = Vec::new();
                    if let Some(text) = text
                        && !has(json!({ "text": text }))?
                    {
                        lacking.push(format!("the words “{text}” haven’t shown"));
                    }
                    if let Some(gone) = gone
                        && has(json!({ "text": gone }))?
                    {
                        lacking.push(format!("the words “{gone}” are still there"));
                    }
                    if let Some(target) = target
                        && !has(target_json(&target_of(target)))?
                    {
                        lacking.push("the element isn’t on the page".to_owned());
                    }
                    Ok(lacking)
                };
                let by = Instant::now() + Duration::from_secs_f64(*seconds);
                loop {
                    let lacking = unmet()?;
                    if lacking.is_empty() {
                        return said("It came about.".into());
                    }
                    if Instant::now() >= by {
                        return said(format!(
                            "After {seconds} seconds, {}.",
                            lacking.join(", and ")
                        ));
                    }
                    std::thread::sleep(ms(PACE.poll));
                }
            }
            PageCall::Evaluate { script } => {
                let context = self.world(EVAL_WORLD)?;
                let value = self.evaluate_in(context, script, true)?;
                said(match value {
                    Value::Null => "undefined".into(),
                    Value::String(text) => text,
                    other => other.to_string(),
                })
            }
            PageCall::Dialog { accept, text } => {
                let mut params = json!({ "accept": accept });
                if let Some(text) = text {
                    params["promptText"] = json!(text);
                }
                self.cdp("Page.handleJavaScriptDialog", params)?;
                said(
                    if *accept {
                        "Accepted the dialog."
                    } else {
                        "Dismissed the dialog."
                    }
                    .into(),
                )
            }
            PageCall::State
            | PageCall::Open { .. }
            | PageCall::Move { .. }
            | PageCall::Viewport { .. }
            | PageCall::Logs { .. } => Err("That is the window’s to do, not the page’s.".into()),
        }
    }

    /// The page at its viewport or its whole length (cut at [`TALLEST`]), or one element, at 1×.
    fn screenshot(&self, target: Option<Target>, full_page: bool) -> Result<Answer, String> {
        let layout = self.layout().ok_or(UNREADABLE)?;
        let clip = match &target {
            Some(target) => {
                let found = self.locate(target).map_err(|why| why.why)?;
                let rect = found.rect;
                Some(
                    json!({ "x": rect.x + layout.scroll_x, "y": rect.y + layout.scroll_y, "width": rect.width.max(1.0), "height": rect.height.max(1.0), "scale": 1 }),
                )
            }
            None if full_page => Some(json!({
                "x": 0, "y": 0,
                "width": layout.content_width.max(1.0),
                "height": layout.content_height.min(TALLEST as f64).max(1.0),
                "scale": 1,
            })),
            None => None,
        };
        let mut params = json!({ "format": "png", "captureBeyondViewport": clip.is_some() });
        if let Some(clip) = clip {
            params["clip"] = clip;
        }
        let shot = self.cdp("Page.captureScreenshot", params)?;
        let png = shot["data"].as_str().ok_or(UNREADABLE)?.to_owned();
        let (width, height) = crate::drive::png_size(&png).ok_or(UNREADABLE)?;
        Ok(Answer {
            text: format!("A screenshot, {width} by {height}."),
            picture: Some(Picture { png, width, height }),
        })
    }
}
