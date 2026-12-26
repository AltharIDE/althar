//! An agent driving a page over CEF's DevTools API, as `main/browser/pages.ts` drove Electron's
//! `webContents.debugger`: the same in-page driver (Electron's overlay bundle, `src/overlay/driver.ts`, built to
//! `dist/overlay/overlay.js`) run in an isolated world of the page, asked for what it reads and answering with plain
//! data read as untrusted ([`crate::drive`]'s readers); and real input through `Input.*`, as Chromium takes a device's.
//!
//! What an agent does with it, an action at a time, is [`crate::acting`]; what is the window's to do (opening a page beside
//! the conversation, moving it, its viewport, its line) is [`crate::beside`]'s.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::acting::DIALOG_OPEN;
use crate::drive::PACE;
use crate::drive::words::{UNREADABLE, could_not};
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

/// How long the page may take to answer one thing asked of it.
const ANSWERS: Duration = Duration::from_secs(15);
/// How long a document is waited for to have its root before the driver is asked.
const ROOTED: Duration = Duration::from_secs(5);

/// An agent's hold on one page.
pub struct Agent<'a, C: Cdp> {
    cdp: &'a C,
    overlay: &'a str,
    pub(crate) mac: bool,
    /// When it gives up on what isn't answered, where that is sooner.
    by: Option<Instant>,
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// What a script in the page came to.
pub enum Script {
    /// What it gave; none is JavaScript's `undefined`.
    Gave(Option<Value>),
    /// What it threw, in its words.
    Threw(String),
}

/// Why the page didn't do what was asked of it, in the agent's words; that a dialog stopped it stays as it is.
fn wrong(why: String) -> String {
    if why == DIALOG_OPEN {
        why
    } else {
        could_not(&why)
    }
}

/// What a script threw, as its message says it; none where it didn't.
fn thrown_in(answer: &Value) -> Option<String> {
    let thrown = answer.get("exceptionDetails")?;
    let exception = &thrown["exception"];
    let said = (exception["description"].as_str())
        .or_else(|| exception["value"].as_str())
        .or_else(|| thrown["text"].as_str())
        .unwrap_or("the script threw");
    let first = said.lines().next().unwrap_or(said);
    let kind = exception["className"].as_str().unwrap_or("");
    let message = first
        .strip_prefix(kind)
        .and_then(|rest| rest.strip_prefix(": "));
    Some(message.unwrap_or(first).to_owned())
}

impl<'a, C: Cdp> Agent<'a, C> {
    /// `overlay` is the in-page driver's script; `mac` whether `ControlOrMeta` means Meta.
    pub fn new(cdp: &'a C, overlay: &'a str, mac: bool) -> Self {
        Self {
            cdp,
            overlay,
            mac,
            by: None,
        }
    }

    /// The same, giving up on whatever isn't answered by then.
    pub(crate) fn until(&self, by: Instant) -> Agent<'a, C> {
        Agent {
            by: Some(by),
            cdp: self.cdp,
            overlay: self.overlay,
            mac: self.mac,
        }
    }

    pub(crate) fn cdp(&self, method: &str, params: Value) -> Result<Value, String> {
        self.cdp_for(method, params, ANSWERS)
    }

    fn cdp_for(&self, method: &str, params: Value, within: Duration) -> Result<Value, String> {
        let left = (self.by).map_or(within, |by| {
            (by.saturating_duration_since(Instant::now())).clamp(ms(1), within)
        });
        self.cdp.call(method, params, left).map_err(wrong)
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
        self.evaluate_for(context, expression, gesture, ANSWERS)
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
        match thrown_in(&answer) {
            Some(why) => Err(could_not(&why)),
            None => Ok(answer["result"]["value"].clone()),
        }
    }

    /// Runs an agent's own script in its world, apart from the driver's; a `gesture` where it may do what a press of the
    /// person's lets one.
    pub(crate) fn script(&self, code: &str, gesture: bool) -> Result<Script, String> {
        let context = self.world(EVAL_WORLD)?;
        let how = json!({
            "expression": code, "contextId": context, "returnByValue": true, "awaitPromise": true,
            "userGesture": gesture,
        });
        let started = Instant::now();
        let answer = match self.cdp_for("Runtime.evaluate", how, ms(PACE.script)) {
            Ok(answer) => answer,
            Err(_) if started.elapsed() >= ms(PACE.script) => {
                return Err(could_not(&format!(
                    "the script ran longer than {} seconds, so Althar stopped waiting; it may still be running in the page",
                    PACE.script / 1_000
                )));
            }
            Err(why) => return Err(why),
        };
        Ok(match thrown_in(&answer) {
            Some(why) => Script::Threw(why),
            None => Script::Gave(answer["result"].get("value").cloned()),
        })
    }

    /// Runs a script of Althar's own in the driver's world.
    pub(crate) fn in_driver(&self, code: &str) -> Result<Value, String> {
        let context = self.rooted_world()?;
        self.evaluate_in(context, code, false)
    }

    /// The driver's world, in a document that has its root. One still being made (a page just opened, or loading
    /// again after its viewport changed) has nothing for the driver to read, so it is waited for a little: sooner
    /// there on Linux than on Windows. Asked anyway once the wait is over, and the driver says what it can't read.
    fn rooted_world(&self) -> Result<i64, String> {
        let started = Instant::now();
        let over = |started: Instant| {
            started.elapsed() >= ROOTED || self.by.is_some_and(|by| Instant::now() >= by)
        };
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
                Ok((context, false)) if over(started) => return Ok(context),
                Err(why) if over(started) => return Err(why),
                _ => std::thread::sleep(Duration::from_millis(30)),
            }
        }
    }

    /// Asks the in-page driver: its world made and its script run where the document has none yet.
    pub fn ask(&self, method: &str, args: &[Value]) -> Result<Value, String> {
        self.asks("__altharDriver", method, args, ANSWERS)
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

    /// Asks the overlay what it answers only later, saying once it is at it: what reaches the page from then on finds it.
    pub fn overlay_at(
        &self,
        method: &str,
        within: Duration,
        at_it: impl FnOnce(),
    ) -> Result<Value, String> {
        let context = self.driven_world()?;
        let answers = "globalThis.__altharAnswers";
        self.evaluate_in(
            context,
            &format!("{answers} = globalThis.__altharOverlay.{method}(); true"),
            false,
        )?;
        at_it();
        self.evaluate_for(context, answers, false, within)
    }

    fn asks(
        &self,
        of: &str,
        method: &str,
        args: &[Value],
        within: Duration,
    ) -> Result<Value, String> {
        let context = self.driven_world()?;
        let args: Vec<String> = args.iter().map(Value::to_string).collect();
        self.evaluate_for(
            context,
            &format!("globalThis.{of}.{method}({})", args.join(", ")),
            false,
            within,
        )
    }

    /// The world the driver and the overlay are in, put there where they aren't yet.
    fn driven_world(&self) -> Result<i64, String> {
        let context = self.rooted_world()?;
        let installed = self.evaluate_in(
            context,
            "typeof globalThis.__altharDriver === 'object'",
            false,
        )?;
        if installed != Value::Bool(true) {
            self.evaluate_in(context, &format!("{}\n;true", self.overlay), false)?;
        }
        Ok(context)
    }
}
