//! An agent driving a page over CEF's DevTools API, as `main/browser/pages.ts` drove Electron's
//! `webContents.debugger`: the same in-page driver (Electron's overlay bundle, `src/overlay/driver.ts`, built to
//! `dist/overlay/overlay.js`) run in an isolated world of the page, asked for what it reads and answering with plain
//! data read as untrusted ([`crate::drive`]'s readers); and real input through `Input.*`, as Chromium takes a device's.
//!
//! What is the window's to do (opening a page beside the conversation, moving it, its viewport, its line) stays with
//! the caller: [`Agent::run`] carries out the calls that read or drive an open page, and says so for the others.
//!
//! An action that the person interrupts (a press, a key or a wheel turn of theirs in the page while it acts) stops
//! there, as pages.ts's `yielded` stops it. Not yet ported from pages.ts: the comment overlay's marks, and what an
//! action set going (`aftermath`).

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::bridge::{Button, PageCall, PageTarget, ScrollTo};
use crate::drive::keys::{chord_of, key_events, keydowns};
use crate::drive::read::{
    chosen_of, done_of, filled_of, input_of, layout_of, located_of, scrolled_of, snapshot_of,
};
use crate::drive::words::yielded;
use crate::drive::{Hand, LONGEST_ANSWER, PACE, TALLEST, person_used};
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
/// How long a document is waited for to have its root before the driver is asked.
const ROOTED: Duration = Duration::from_secs(5);

/// That an answer couldn't be read, with what came instead on the error stream where a fault is being found
/// (`ALTHAR_WEB_DEBUG`).
fn unread(what: &str, found: &str) -> String {
    if std::env::var_os("ALTHAR_WEB_DEBUG").is_some() {
        let found: String = found.chars().take(300).collect();
        eprintln!("althar-web: couldn't read {what}: {found}");
    }
    UNREADABLE.to_owned()
}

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
        self.cdp_for(method, params, ms(PACE.script))
    }

    fn cdp_for(&self, method: &str, params: Value, within: Duration) -> Result<Value, String> {
        self.cdp.call(method, params, within)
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
        self.evaluate_for(context, expression, gesture, ms(PACE.script))
    }

    fn evaluate_for(
        &self,
        context: i64,
        expression: &str,
        gesture: bool,
        within: Duration,
    ) -> Result<Value, String> {
        let answer = self.cdp_for(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "contextId": context,
                "returnByValue": true,
                "awaitPromise": true,
                "userGesture": gesture,
            }),
            within,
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

    /// The driver's world, in a document that has its root. One still being made (a page just opened, or loading
    /// again after its viewport changed) has nothing for the driver to read, so it is waited for a little: sooner
    /// there on Linux than on Windows. Asked anyway once the wait is over, and the driver says what it can't read.
    fn rooted_world(&self) -> Result<i64, String> {
        let started = Instant::now();
        loop {
            let rooted = self.world(DRIVER_WORLD).and_then(|context| {
                self.evaluate_in(
                    context,
                    "typeof document === 'object' && document.documentElement !== null && document.body !== null",
                    false,
                )
                .map(|rooted| (context, rooted == Value::Bool(true)))
            });
            match rooted {
                Ok((context, true)) => return Ok(context),
                Ok((context, false)) if started.elapsed() >= ROOTED => return Ok(context),
                Err(why) if started.elapsed() >= ROOTED => return Err(why),
                _ => std::thread::sleep(Duration::from_millis(30)),
            }
        }
    }

    /// Asks the in-page driver: its world made and its script run where the document has none yet.
    pub fn ask(&self, method: &str, args: &[Value]) -> Result<Value, String> {
        self.asks("__altharDriver", method, args, ms(PACE.script))
    }

    /// Asks the overlay, the driver's other half, which the person points and comments through; so long for its answer.
    pub fn ask_overlay(
        &self,
        method: &str,
        args: &[Value],
        within: Duration,
    ) -> Result<Value, String> {
        self.asks("__altharOverlay", method, args, within)
    }

    fn asks(
        &self,
        of: &str,
        method: &str,
        args: &[Value],
        within: Duration,
    ) -> Result<Value, String> {
        let context = self.rooted_world()?;
        let installed = self.evaluate_in(
            context,
            "typeof globalThis.__altharDriver === 'object'",
            false,
        )?;
        if installed != Value::Bool(true) {
            self.evaluate_in(context, &format!("{}\n;true", self.overlay), false)?;
        }
        let args: Vec<String> = args.iter().map(Value::to_string).collect();
        self.evaluate_for(
            context,
            &format!("globalThis.{of}.{method}({})", args.join(", ")),
            false,
            within,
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

    /// How many presses, keys and wheel turns the page has had from a real device since its document began.
    fn input_now(&self) -> Option<f64> {
        self.ask("input", &[]).ok().as_ref().and_then(input_of)
    }

    /// The person's hand on the page as an action begins.
    fn hand(&self) -> Hand {
        Hand {
            baseline: self.input_now().unwrap_or(0.0),
            injected: 0.0,
        }
    }

    /// Stops the action where the person used the page since it began (pages.ts's `yielded`), saying how far it went.
    fn yielded(&self, hand: &mut Hand, done: &str) -> Result<(), String> {
        if person_used(hand, self.input_now()) {
            Err(yielded(done))
        } else {
            Ok(())
        }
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

    /// Presses a key or a chord, as real keys; how many keydowns that was, as the page counts them.
    fn strike(&self, key: &str) -> Result<usize, String> {
        let chord = chord_of(key, self.mac);
        let strokes = chord?;
        for event in key_events(&strokes, self.mac) {
            self.cdp("Input.dispatchKeyEvent", event)?;
        }
        Ok(keydowns(&strokes))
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
                let mut hand = self.hand();
                let found = self.locate(&target_of(target)).map_err(|why| why.why)?;
                self.yielded(&mut hand, "")?;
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
                    hand.injected += 1.0;
                }
                self.yielded(&mut hand, "the press had been made")?;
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
                let mut hand = self.hand();
                self.done("focus", &target).map_err(|why| why.why)?;
                self.yielded(&mut hand, "")?;
                if *replace {
                    self.done("selectAll", &target).map_err(|why| why.why)?;
                }
                #[cfg(feature = "test-hooks")]
                let held = crate::held::text();
                #[cfg(not(feature = "test-hooks"))]
                let held = false;
                if !held {
                    self.cdp("Input.insertText", json!({ "text": text }))?;
                }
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
                    self.yielded(&mut hand, "it was typed")?;
                    self.strike("Enter")?;
                }
                said(format!(
                    "Typed {} characters{}.",
                    text.chars().count(),
                    if *submit { " and pressed Enter" } else { "" }
                ))
            }
            PageCall::Press { key, target } => {
                let mut hand = self.hand();
                if let Some(target) = target {
                    self.done("focus", &target_of(target))
                        .map_err(|why| why.why)?;
                }
                self.yielded(&mut hand, "")?;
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
            PageCall::State
            | PageCall::Dialog { .. }
            | PageCall::Open { .. }
            | PageCall::Move { .. }
            | PageCall::Viewport { .. }
            | PageCall::Logs { .. } => Err("That is the window’s to do, not the page’s.".into()),
        }
    }

    /// The page at its viewport or its whole length (cut at [`TALLEST`]), or one element, at 1×.
    fn screenshot(&self, target: Option<Target>, full_page: bool) -> Result<Answer, String> {
        let layout = match self.ask("layout", &[]) {
            Ok(value) => {
                layout_of(&value).ok_or_else(|| unread("the layout", &value.to_string()))?
            }
            Err(why) => return Err(unread("the layout", &why)),
        };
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
        let png = shot["data"]
            .as_str()
            .ok_or_else(|| unread("the screenshot", &shot.to_string()))?
            .to_owned();
        let (width, height) =
            crate::drive::png_size(&png).ok_or_else(|| unread("the screenshot's size", &png))?;
        Ok(Answer {
            text: format!("A screenshot, {width} by {height}."),
            picture: Some(Picture { png, width, height }),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// DevTools as a page answers them: the in-page driver's answers by the method asked, the person's presses
    /// counted as the test says.
    struct Page {
        input: RefCell<Vec<f64>>,
        sent: RefCell<Vec<String>>,
    }

    impl Cdp for Page {
        fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, String> {
            self.sent.borrow_mut().push(method.to_owned());
            Ok(match method {
                "Page.getFrameTree" => json!({ "frameTree": { "frame": { "id": "f" } } }),
                "Page.createIsolatedWorld" => json!({ "executionContextId": 1 }),
                "Runtime.evaluate" => {
                    let script = params["expression"].as_str().unwrap_or("");
                    let value = if script.starts_with("typeof") {
                        json!(true)
                    } else if script.contains(".input(") {
                        let mut input = self.input.borrow_mut();
                        json!(if input.len() > 1 {
                            input.remove(0)
                        } else {
                            input[0]
                        })
                    } else if script.contains(".locate(") {
                        json!({
                            "ok": true, "ref": "e1", "role": "button", "name": "Save",
                            "rect": { "x": 0, "y": 0, "width": 10, "height": 10 }, "at": { "x": 5, "y": 5 },
                            "picked": {
                                "selector": "button", "label": "button", "text": "Save",
                                "rect": { "x": 0, "y": 0, "width": 10, "height": 10 }, "font": "14px", "colour": "#000000",
                                "background": "#ffffff", "page": { "width": 100, "height": 100 }
                            },
                            "covered": null, "disabled": false, "editable": false, "inView": true
                        })
                    } else {
                        Value::Null
                    };
                    json!({ "result": { "value": value } })
                }
                _ => json!({}),
            })
        }
    }

    fn click() -> PageCall {
        crate::bridge::call_of(&json!({ "op": "click", "target": { "selector": "#save" }, "button": "left", "double": false }))
            .unwrap()
    }

    #[test]
    fn an_action_the_person_interrupts_stops_there() {
        // The person pressed in the page as the element was found: nothing is pressed.
        let page = Page {
            input: RefCell::new(vec![3.0, 4.0]),
            sent: RefCell::default(),
        };
        let stopped = Agent::new(&page, "", false).run(&click()).unwrap_err();
        assert!(
            stopped.starts_with("The person clicked, typed or scrolled in the page"),
            "{stopped}"
        );
        assert!(
            !page
                .sent
                .borrow()
                .iter()
                .any(|sent| sent == "Input.dispatchMouseEvent")
        );
    }

    #[test]
    fn the_agent_s_own_presses_are_not_taken_for_the_person_s() {
        // Its own press counted once: the page's count goes up by exactly that.
        let page = Page {
            input: RefCell::new(vec![3.0, 3.0, 4.0]),
            sent: RefCell::default(),
        };
        let done = Agent::new(&page, "", false).run(&click()).unwrap();
        assert_eq!(done.text, "Clicked button “Save”.");
        // And one the person adds after the press stops it, saying the press was made.
        let page = Page {
            input: RefCell::new(vec![3.0, 3.0, 5.0]),
            sent: RefCell::default(),
        };
        let stopped = Agent::new(&page, "", false).run(&click()).unwrap_err();
        assert!(stopped.contains("(the press had been made)"), "{stopped}");
    }
}
