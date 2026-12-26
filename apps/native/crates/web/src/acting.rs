//! What an agent does on an open page (`main/browser/pages.ts`'s `doing` and what it carries out): reading it, a picture of
//! it, and real presses, keys and scrolls in it, each answered in the words the page tools have ([`crate::drive::words`]).
//!
//! An action takes the page's focus as a person's click would, emulated so Althar's own window keeps the keyboard; stops
//! where the person used the page since it began; and says what it set going: a page that went on, what the guards did,
//! what went wrong in it, a dialog it opened. A dialog holds the page: a call under way as one opens stops there
//! ([`DIALOG_OPEN`]).

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::agent::{Agent, Answer, Cdp, Picture, Script};
use crate::bridge::{Button, PageCall, PageTarget, ScrollTo};
use crate::devices::Viewport;
use crate::drive::keys::{KeyStroke, chord_of, key_events, keydowns};
use crate::drive::read::{
    answer_of, chosen_of, done_of, filled_of, input_of, layout_of, located_of, scrolled_of,
    snapshot_of,
};
use crate::drive::words::{
    self, GAVE_UP, LEFT_UNSAVED, PageDialog, PageLine, STILL_LOADING, UNANSWERED, UNREADABLE,
    acted, covered_words, dialog_words, line_words, moved_words, named, page_header,
    scrolled_words, shown, snapshot_words, target_words, viewport_words,
};
use crate::drive::{Hand, PACE, SNAPSHOT_LIMIT, TALLEST, person_used, png_size};
use crate::driving::{Found, Layout, Target};
use crate::picked::{PageSize, crop_of};

/// Why a call into a page stopped: the page opened a dialog, or shows one.
pub(crate) const DIALOG_OPEN: &str = "\u{0}a dialog is open";

/// The page drawn again, or a moment for it.
const REPAINTED: &str = "new Promise((done) => { requestAnimationFrame(() => requestAnimationFrame(() => done(true))); setTimeout(() => done(true), 150) })";

/// How a page stands now.
#[derive(Clone, Debug, Default)]
pub(crate) struct Now {
    pub address: String,
    pub title: String,
    pub loading: bool,
    pub line: Option<PageLine>,
    pub viewport: Viewport,
    /// How much smaller than its size it is drawn.
    pub scale: f64,
    /// Laid out as a touch screen.
    pub mobile: bool,
    pub pointing: bool,
    pub dialog: Option<PageDialog>,
    /// It asked to stay as the action left it.
    pub left_unsaved: bool,
    /// The window draws it.
    pub shown: bool,
    /// Which document it shows, counted.
    pub document: u64,
}

/// What an action needs of the page's holder.
pub(crate) trait Around {
    fn now(&self) -> Now;
    /// Where its log stands.
    fn mark(&self) -> u64;
    /// What went wrong in it since a mark, in words.
    fn trouble(&self, since: u64) -> String;
    /// It stops saying the agent is at work.
    fn stands(&self) {}
    /// The person used the page: it stops saying the agent is at work, and what waits its turn isn't done.
    fn yields(&self);
    /// The runtime gave up on the call: an action stops at its next step.
    fn gave_up(&self) -> bool {
        false
    }
    /// It closed, or another took its place.
    fn gone(&self) -> bool {
        false
    }
    /// The document its last snapshot's references are of; none where it went meanwhile.
    fn read(&self, document: Option<u64>);
}

/// What an action starts from: how many real inputs the page had, where it was, what its line said, where its log stood.
struct Run {
    hand: Hand,
    address: String,
    line: Option<PageLine>,
    mark: u64,
}

type Done = Result<Answer, String>;

fn said(text: impl Into<String>) -> Done {
    Ok(Answer {
        text: text.into(),
        picture: None,
    })
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Waits for the page to stop loading, as long as a load may take: whether it did.
pub(crate) fn settled(page: &dyn Around) -> bool {
    let by = Instant::now() + ms(PACE.load);
    while page.now().loading {
        if Instant::now() >= by {
            return false;
        }
        std::thread::sleep(ms(30));
    }
    true
}

/// The lines there are something in.
pub(crate) fn lines(parts: Vec<String>) -> String {
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("\n")
}

pub(crate) fn target_of(target: &PageTarget) -> Target {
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

/// The element a call names, where it names one.
pub(crate) fn named_in(call: &PageCall) -> Option<&PageTarget> {
    match call {
        PageCall::Snapshot { target }
        | PageCall::Screenshot { target, .. }
        | PageCall::Press { target, .. }
        | PageCall::Scroll { target, .. }
        | PageCall::Wait { target, .. } => target.as_ref(),
        PageCall::Click { target, .. }
        | PageCall::Hover { target }
        | PageCall::Type { target, .. }
        | PageCall::Select { target, .. } => Some(target),
        _ => None,
    }
}

/// An agent at one open page.
pub(crate) struct Acting<'a, C: Cdp> {
    pub agent: Agent<'a, C>,
    pub around: &'a dyn Around,
}

impl<C: Cdp> Acting<'_, C> {
    /// Carries out a call that reads or drives the page.
    pub fn run(&self, call: &PageCall) -> Done {
        match call {
            PageCall::Snapshot { target } => self.reading(target.as_ref().map(target_of)),
            PageCall::Screenshot { target, full_page } => {
                self.shooting(target.as_ref().map(target_of), *full_page)
            }
            PageCall::Click {
                target,
                button,
                double,
            } => self.clicking(&target_of(target), *button, *double),
            PageCall::Hover { target } => self.hovering(&target_of(target)),
            PageCall::Type {
                target,
                text,
                replace,
                submit,
            } => self.typing(&target_of(target), text, *replace, *submit),
            PageCall::Press { key, target } => {
                self.pressing(key, target.as_ref().map(target_of).as_ref())
            }
            PageCall::Scroll { target, to, by } => {
                self.scrolling(target.as_ref().map(target_of).as_ref(), *to, *by)
            }
            PageCall::Select { target, values } => self.selecting(&target_of(target), values),
            PageCall::Wait {
                text,
                gone,
                target,
                seconds,
            } => self.waiting(
                text.as_deref(),
                gone.as_deref(),
                target.as_ref().map(target_of).as_ref(),
                *seconds,
            ),
            PageCall::Evaluate { script } => self.evaluating(script),
            PageCall::State
            | PageCall::Dialog { .. }
            | PageCall::Open { .. }
            | PageCall::Move { .. }
            | PageCall::Viewport { .. }
            | PageCall::Logs { .. } => Err("That is the window’s to do, not the page’s.".into()),
        }
    }

    /// Asks for something whose answer doesn't matter: a page a dialog holds isn't asked.
    pub fn quietly(&self, method: &str, params: Value) {
        let _ = self.agent.cdp(method, params);
    }

    /// The person's mouse made a finger on a touch screen's viewport, or as it is.
    fn touches(&self, on: bool) {
        let params = if on {
            json!({ "enabled": true, "configuration": "mobile" })
        } else {
            json!({ "enabled": false })
        };
        self.quietly("Emulation.setEmitTouchEventsForMouse", params);
    }

    fn focused(&self, on: bool) {
        self.quietly(
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": on }),
        );
    }

    /// Gives the page back its focus, and a touch screen its mouse, once what held it is over.
    pub fn relax(&self) {
        self.focused(false);
        let now = self.around.now();
        if now.mobile && !now.pointing {
            self.touches(true);
        }
    }

    fn run_from(&self) -> Run {
        let now = self.around.now();
        Run {
            hand: Hand {
                baseline: self.input_now().unwrap_or(0.0),
                injected: 0.0,
            },
            address: now.address,
            line: now.line,
            mark: self.around.mark(),
        }
    }

    fn doing(&self, body: impl FnOnce(&mut Run) -> Done) -> Done {
        self.focused(true);
        // On a touch screen's viewport the person's mouse is made a finger; the agent's presses go in as they are.
        if self.around.now().mobile {
            self.touches(false);
        }
        let done = body(&mut self.run_from());
        // The action opened a dialog (a confirm on Delete, an alert on submit): it went as far as that, and the agent hears
        // what the dialog asks. The page is left as it is, which can't be told anything until the dialog is answered.
        if let (Err(why), Some(dialog)) = (&done, self.around.now().dialog)
            && why == DIALOG_OPEN
        {
            return said(dialog_words(&dialog, true));
        }
        self.relax();
        done
    }

    /// How many presses, keys and wheel turns the page has had from a real device since its document began.
    fn input_now(&self) -> Option<f64> {
        (self.agent.ask("input", &[]).ok().as_ref()).and_then(input_of)
    }

    /// Stops the action where the person used the page since it began, or started pointing at it to comment, saying how far
    /// it went.
    fn yielded(&self, run: &mut Run, done: &str) -> Result<(), String> {
        if self.around.now().dialog.is_some() {
            return Err(DIALOG_OPEN.to_owned());
        }
        if self.around.gave_up() {
            self.around.stands();
            return Err(GAVE_UP.to_owned());
        }
        let pointing = self.around.now().pointing;
        if !pointing && !person_used(&mut run.hand, self.input_now()) {
            return Ok(());
        }
        self.around.yields();
        Err(if pointing {
            words::POINTING.to_owned()
        } else {
            words::yielded(done)
        })
    }

    /// What an action set going, once it has had a moment.
    fn aftermath(&self, run: &Run) -> Vec<String> {
        self.after(&run.address, run.line.as_ref(), run.mark)
    }

    pub fn after(&self, address: &str, line: Option<&PageLine>, mark: u64) -> Vec<String> {
        std::thread::sleep(ms(PACE.settle));
        settled(self.around);
        let now = self.around.now();
        vec![
            moved_words(address, &now.address, &now.title),
            if now.left_unsaved {
                LEFT_UNSAVED.to_owned()
            } else {
                String::new()
            },
            if now.line.as_ref() == line {
                String::new()
            } else {
                line_words(now.line.as_ref()).unwrap_or_default()
            },
            self.around.trouble(mark),
            (now.dialog.as_ref()).map_or_else(String::new, |dialog| dialog_words(dialog, true)),
        ]
    }

    fn log_mark(&self) -> String {
        format!("Log mark: {}.", self.around.mark())
    }

    fn finding(&self, target: &Target) -> Result<Found, String> {
        let value = self
            .agent
            .ask("locate", &[target_json(target), json!(true)])?;
        match located_of(&value) {
            Some(found) => found.map_err(|why| why.why),
            None => Err(UNREADABLE.to_owned()),
        }
    }

    fn layout(&self) -> Result<Option<Layout>, String> {
        Ok(layout_of(&self.agent.ask("layout", &[])?))
    }

    /// Outlines what the agent is at, for the person to see.
    fn outline(&self, found: &Found) {
        let at = found.rect;
        let rect = json!({ "x": at.x, "y": at.y, "width": at.width, "height": at.height });
        let _ = self.agent.ask("mark", &[rect]);
    }

    fn mouse(&self, kind: &str, found: &Found, button: &str, clicks: u32) -> Result<Value, String> {
        let buttons = match (kind, button) {
            ("mousePressed", "left") => 1,
            ("mousePressed", "right") => 2,
            ("mousePressed", "middle") => 4,
            _ => 0,
        };
        // Where the page takes a point of its own pixels: it is drawn `scale` times its size in a smaller viewport.
        let scale = self.around.now().scale;
        self.agent.cdp(
            "Input.dispatchMouseEvent",
            json!({
                "type": kind, "x": found.at.x * scale, "y": found.at.y * scale, "button": button,
                "buttons": buttons, "clickCount": clicks, "pointerType": "mouse",
            }),
        )
    }

    fn strike(&self, run: &mut Run, strokes: &[KeyStroke]) -> Result<(), String> {
        for event in key_events(strokes, self.agent.mac) {
            self.agent.cdp("Input.dispatchKeyEvent", event)?;
        }
        run.hand.injected += keydowns(strokes) as f64;
        Ok(())
    }

    fn done(&self, method: &str, target: &Target) -> Result<Option<()>, String> {
        let value = self.agent.ask(method, &[target_json(target)])?;
        match done_of(&value) {
            None => Ok(None),
            Some(Ok(_)) => Ok(Some(())),
            Some(Err(why)) => Err(why.why),
        }
    }

    fn reading(&self, target: Option<Target>) -> Done {
        let loaded = settled(self.around);
        let document = self.around.now().document;
        let scope = target.as_ref().map_or(Value::Null, target_json);
        let value = self
            .agent
            .ask("snapshot", &[scope, json!(SNAPSHOT_LIMIT)])?;
        let snapshot = match snapshot_of(&value) {
            None => return Err(UNREADABLE.to_owned()),
            Some(Err(why)) => return Err(why.why),
            Some(Ok(snapshot)) => snapshot,
        };
        // Its refs name elements of the document it read; one that loaded while it read gets read again before they are
        // used.
        let now = self.around.now();
        self.around
            .read((now.document == document).then_some(document));
        let header = page_header(&now.address, &now.title, now.viewport);
        let mut text = snapshot_words(&header, &snapshot, target.as_ref());
        if !loaded {
            text = format!("{text}\n{STILL_LOADING}");
        }
        said(text)
    }

    /// The page as it shows, its whole length (cut at [`TALLEST`]), or one element, at 1×.
    fn shooting(&self, target: Option<Target>, full_page: bool) -> Done {
        settled(self.around);
        // The agent's own outlines aren't the page: they go first, and the page is drawn again without them.
        let outlines = self.agent.ask("unmark", &[]).ok();
        if outlines
            .and_then(|count| count.as_f64())
            .is_some_and(|count| count > 0.0)
        {
            let _ = self.agent.in_driver(REPAINTED);
        }
        let now = self.around.now();
        // At 1×: a screen at 2× draws twice as many pixels, which the agent would read for nothing.
        let ratio = (self.agent.in_driver("devicePixelRatio").ok())
            .and_then(|ratio| ratio.as_f64())
            .filter(|ratio| *ratio > 1.0)
            .unwrap_or(1.0);
        let once = 1.0 / ratio;
        let place = if now.shown {
            "beside the conversation"
        } else {
            "off screen"
        };
        let head = format!(
            "A screenshot of {}, as drawn {place}",
            shown(&now.address, &now.title)
        );
        let tail = format!("at viewport {}", viewport_words(now.viewport));
        let layout = self.layout()?.ok_or(UNREADABLE)?;
        let (clip, what) = match &target {
            Some(target) => {
                let found = self.finding(target)?;
                // Found, it may have scrolled into view.
                let layout = self.layout()?.ok_or(UNREADABLE)?;
                let size = PageSize {
                    width: layout.width,
                    height: layout.height,
                };
                let crop = crop_of(found.rect, size, 0.0, f64::from(TALLEST)).ok_or_else(|| {
                    format!(
                        "{} takes up no space on the page, or none of it shows in the viewport.",
                        named(&found)
                    )
                })?;
                let clip = json!({
                    "x": crop.x + layout.scroll_x, "y": crop.y + layout.scroll_y,
                    "width": crop.width, "height": crop.height, "scale": once,
                });
                (
                    Some(clip),
                    format!(", the element {}", target_words(Some(target))),
                )
            }
            // A page drawn smaller than its size (a device in a narrow panel) has no whole page to take this way.
            None if full_page && now.scale == 1.0 => {
                let clip = json!({
                    "x": 0, "y": 0, "width": layout.content_width.ceil().max(1.0),
                    "height": layout.content_height.ceil().clamp(1.0, f64::from(TALLEST)), "scale": once,
                });
                (Some(clip), ", the whole page".to_owned())
            }
            None => (None, String::new()),
        };
        let whole = target.is_none() && full_page;
        let taken = |clip: Option<&Value>, beyond: bool| -> Result<Option<Picture>, String> {
            let mut params = json!({ "format": "png", "captureBeyondViewport": beyond });
            if let Some(clip) = clip {
                params["clip"] = clip.clone();
            }
            let shot = self.agent.cdp("Page.captureScreenshot", params)?;
            Ok(shot["data"].as_str().and_then(|png| {
                let (width, height) = png_size(png)?;
                Some(Picture {
                    png: png.to_owned(),
                    width,
                    height,
                })
            }))
        };
        let first = match &clip {
            // One that can't be taken whole is what shows.
            Some(clip) if whole => match taken(Some(clip), true) {
                Err(why) if why == DIALOG_OPEN => return Err(why),
                picture => picture.ok().flatten(),
            },
            Some(clip) => taken(Some(clip), true)?,
            None => None,
        };
        let (what, note) = if whole && first.is_none() {
            (
                String::new(),
                " The whole page couldn’t be taken, so this is what shows.",
            )
        } else {
            (what, "")
        };
        let picture = match first {
            Some(picture) => Some(picture),
            None if target.is_some() => None,
            None => {
                let shows = json!({
                    "x": layout.scroll_x, "y": layout.scroll_y,
                    "width": layout.width, "height": layout.height, "scale": once,
                });
                taken((ratio > 1.0 && now.scale == 1.0).then_some(&shows), false)?
            }
        };
        let Some(picture) = picture else {
            return Err("The page drew nothing to take a picture of. If it is loading or blank, wait a moment and try again.".into());
        };
        Ok(Answer {
            text: format!(
                "{head}{what}, {tail}: {}×{} pixels, at 1×.{note}",
                picture.width, picture.height
            ),
            picture: Some(picture),
        })
    }

    fn clicking(&self, target: &Target, button: Button, double: bool) -> Done {
        self.doing(|run| {
            let found = self.finding(target)?;
            if found.disabled {
                return Err(format!(
                    "{} is disabled, so clicking it does nothing.",
                    named(&found)
                ));
            }
            if !found.in_view {
                return Err(format!(
                    "{} is outside the viewport even scrolled to, so it can’t be pressed.",
                    named(&found)
                ));
            }
            self.outline(&found);
            self.mouse("mouseMoved", &found, "none", 0)?;
            self.yielded(run, "")?;
            let pressed = match button {
                Button::Left => "left",
                Button::Right => "right",
                Button::Middle => "middle",
            };
            for count in 1..=if double { 2 } else { 1 } {
                self.mouse("mousePressed", &found, pressed, count)?;
                run.hand.injected += 1.0;
                self.mouse("mouseReleased", &found, pressed, count)?;
                self.yielded(run, "the press had been made")?;
            }
            let verb = match (double, button) {
                (true, _) => "Double-clicked",
                (_, Button::Right) => "Right-clicked",
                (_, Button::Middle) => "Middle-clicked",
                _ => "Clicked",
            };
            let mut notes = vec![covered_words(found.covered.as_deref())];
            notes.extend(self.aftermath(run));
            notes.push(self.log_mark());
            said(did(verb, Some(&found), &notes))
        })
    }

    fn hovering(&self, target: &Target) -> Done {
        self.doing(|run| {
            let found = self.finding(target)?;
            if !found.in_view {
                return Err(format!(
                    "{} is outside the viewport even scrolled to, so the pointer can’t be put over it.",
                    named(&found)
                ));
            }
            self.outline(&found);
            self.mouse("mouseMoved", &found, "none", 0)?;
            self.yielded(run, "")?;
            let mut notes = vec![covered_words(found.covered.as_deref())];
            notes.extend(self.aftermath(run));
            said(did("Moved the pointer over", Some(&found), &notes))
        })
    }

    fn value_now(&self, target: &Target) -> Option<String> {
        let value = self.agent.ask("valueOf", &[target_json(target)]).ok()?;
        value.as_str().map(str::to_owned)
    }

    fn typing(&self, target: &Target, text: &str, replace: bool, submit: bool) -> Done {
        self.doing(|run| {
            let found = self.finding(target)?;
            if found.disabled {
                return Err(format!(
                    "{} is disabled, so nothing can be typed in it.",
                    named(&found)
                ));
            }
            if !found.editable {
                return Err(format!(
                    "{} isn’t a field to type in. page_click presses buttons and links.",
                    named(&found)
                ));
            }
            self.outline(&found);
            self.done("focus", target)?.ok_or(UNREADABLE)?;
            if replace {
                self.done("selectAll", target)?;
            }
            self.yielded(run, "")?;
            let mut notes = Vec::new();
            if !text.is_empty() {
                let before = self.value_now(target);
                self.insert(text)?;
                self.yielded(run, "some of it was typed")?;
                let after = self.value_now(target);
                // Typing that didn't change the field at all (one that ignores inserted text) is set the way typing sets
                // it, and said. A field that took it its own way (a mask, an editor's formatting) is left as it took it.
                let ignored = before.is_some()
                    && after == before
                    && !(replace && before.as_deref() == Some(text));
                if ignored {
                    let value = self.agent.ask(
                        "fill",
                        &[target_json(target), json!(text), json!(replace)],
                    )?;
                    filled_of(&value)
                        .ok_or(UNREADABLE)?
                        .map_err(|why| why.why)?;
                    notes.push(
                        "The field ignored typing, so its value was set instead.".to_owned(),
                    );
                } else if after.is_some_and(|after| !after.contains(text)) {
                    notes.push("The field changed what was typed as it took it (a mask, or an editor’s own formatting). page_snapshot shows what it holds now.".to_owned());
                }
            } else if replace {
                // Nothing to type over what is selected: it is deleted, as a person would.
                self.strike(run, &chord_of("Backspace", self.agent.mac)?)?;
                self.yielded(run, "the field had been selected")?;
            }
            if submit {
                self.strike(run, &chord_of("Enter", self.agent.mac)?)?;
                self.yielded(run, "the text was typed")?;
            }
            let length = text.chars().count();
            let typed = match (length, replace) {
                (0, true) => "Cleared".to_owned(),
                (0, false) => "Typed nothing".to_owned(),
                (1, _) => "Typed 1 character".to_owned(),
                _ => format!("Typed {length} characters"),
            };
            let entered = if submit { " and pressed Enter" } else { "" };
            let within = if length == 0 && replace { "" } else { " in" };
            notes.extend(self.aftermath(run));
            notes.push(self.log_mark());
            said(did(
                &format!("{typed}{entered}{within}"),
                Some(&found),
                &notes,
            ))
        })
    }

    /// Types into what has the page's focus.
    fn insert(&self, text: &str) -> Result<(), String> {
        #[cfg(feature = "test-hooks")]
        if crate::held::text() {
            return Ok(());
        }
        self.agent
            .cdp("Input.insertText", json!({ "text": text }))
            .map(|_| ())
    }

    fn pressing(&self, key: &str, target: Option<&Target>) -> Done {
        self.doing(|run| {
            let strokes = chord_of(key, self.agent.mac)?;
            let found = target.map(|target| self.finding(target)).transpose()?;
            if let (Some(found), Some(target)) = (&found, target) {
                self.outline(found);
                self.done("focus", target)?;
            }
            self.yielded(run, "")?;
            self.strike(run, &strokes)?;
            self.yielded(run, "the key had been pressed")?;
            let mut notes = self.aftermath(run);
            notes.push(self.log_mark());
            let on = if found.is_some() { " on" } else { "" };
            said(did(&format!("Pressed {key}{on}"), found.as_ref(), &notes))
        })
    }

    fn scrolling(&self, target: Option<&Target>, to: Option<ScrollTo>, by: Option<f64>) -> Done {
        self.doing(|run| {
            if let (Some(target), None, None) = (target, to, by) {
                let found = self.finding(target)?;
                // Looking for it scrolled it into view: where the person used the page meanwhile, the action stops here.
                self.yielded(run, "")?;
                return said(did("Scrolled into view", Some(&found), &[]));
            }
            self.yielded(run, "")?;
            let to = match (to, by) {
                (Some(ScrollTo::Top), _) => Some("top"),
                (Some(ScrollTo::Bottom), _) => Some("bottom"),
                (Some(ScrollTo::Up), _) => Some("up"),
                (Some(ScrollTo::Down), _) | (None, None) => Some("down"),
                (None, Some(_)) => None,
            };
            let scope = target.map_or(Value::Null, target_json);
            let value = self.agent.ask("scroll", &[scope, json!(to), json!(by)])?;
            let scrolled = scrolled_of(&value)
                .ok_or(UNREADABLE)?
                .map_err(|why| why.why)?;
            let layout = self.layout()?.filter(|_| target.is_none());
            let mut told = vec![scrolled_words(&scrolled, layout.as_ref())];
            told.extend(self.aftermath(run));
            said(lines(told))
        })
    }

    fn selecting(&self, target: &Target, values: &[String]) -> Done {
        self.doing(|run| {
            let found = self.finding(target)?;
            if found.disabled {
                return Err(format!(
                    "{} is disabled, so nothing can be chosen in it.",
                    named(&found)
                ));
            }
            self.outline(&found);
            // Choosing changes the page (a select may submit on change): where the person used it meanwhile, it isn't chosen.
            self.yielded(run, "")?;
            let value = self
                .agent
                .ask("select", &[target_json(target), json!(values)])?;
            let chosen = chosen_of(&value)
                .ok_or(UNREADABLE)?
                .map_err(|why| why.why)?;
            let chosen: Vec<String> = chosen.iter().map(|one| format!("“{one}”")).collect();
            said(did(
                &format!("Chose {} in", chosen.join(", ")),
                Some(&found),
                &self.aftermath(run),
            ))
        })
    }

    /// What a wait still lacks, in words; nothing where all it was asked for holds. A look the page didn't answer is neither
    /// there nor gone.
    fn unmet(
        &self,
        text: Option<&str>,
        gone: Option<&str>,
        target: Option<&Target>,
        until: Instant,
    ) -> (Vec<String>, bool) {
        let mut unanswered = false;
        // The time asked for is the time it takes, however long each look at the page takes.
        let agent = self.agent.until(until);
        let mut look = |query: Value| {
            let found = agent.ask("has", &[query]);
            unanswered |= found.is_err();
            found.ok().map(|found| found == Value::Bool(true))
        };
        let mut lacking = Vec::new();
        if let Some(text) = text
            && look(json!({ "text": text })) == Some(false)
        {
            lacking.push(format!("the words “{text}” haven’t shown"));
        }
        if let Some(gone) = gone
            && look(json!({ "text": gone })) == Some(true)
        {
            lacking.push(format!("the words “{gone}” are still there"));
        }
        if let Some(target) = target
            && look(target_json(target)) == Some(false)
        {
            lacking.push(format!("{} isn’t on the page", target_words(Some(target))));
        }
        if unanswered {
            lacking.push(UNANSWERED.to_owned());
        }
        (lacking, unanswered)
    }

    fn waiting(
        &self,
        text: Option<&str>,
        gone: Option<&str>,
        target: Option<&Target>,
        seconds: f64,
    ) -> Done {
        let long = format!("{seconds} second{}", if seconds == 1.0 { "" } else { "s" });
        let within = Duration::from_secs_f64(seconds.max(0.0));
        if text.is_none() && gone.is_none() && target.is_none() {
            std::thread::sleep(within);
            return said(format!("Waited {long}."));
        }
        let until = Instant::now() + within;
        let held = || match self.around.now().dialog {
            _ if self.around.gone() => Err("The page closed while waiting.".to_owned()),
            _ if self.around.gave_up() => Err(GAVE_UP.to_owned()),
            Some(dialog) => Err(dialog_words(&dialog, false)),
            None => Ok(()),
        };
        let (mut lacking, mut unanswered) = self.unmet(text, gone, target, until);
        while !lacking.is_empty() && Instant::now() < until {
            let left = until.saturating_duration_since(Instant::now());
            std::thread::sleep(ms(PACE.poll).min(left));
            held()?;
            // One cut short as the time ends says nothing the look before it didn't.
            let looked = self.unmet(text, gone, target, until);
            if !looked.1 || unanswered {
                (lacking, unanswered) = looked;
            }
        }
        held()?;
        if lacking.is_empty() {
            said("It is there now.")
        } else {
            Err(format!("After {long}, {}.", lacking.join(" and ")))
        }
    }

    fn evaluating(&self, script: &str) -> Done {
        self.doing(|run| {
            // An expression is run as one; anything else as statements that `return` what they give back. Which it is, is
            // found by compiling, never by running.
            let body = script.trim_end_matches(|one: char| one.is_whitespace() || one == ';');
            let probe = format!("(() => {{ void (async () => ({body}\n)); return true }})()");
            let expression = match self.agent.script(&probe, false)? {
                Script::Gave(_) => true,
                Script::Threw(_) => false,
            };
            // Compiling gave the page nothing to do: the person using it meanwhile stops it here.
            self.yielded(run, "")?;
            let code = if expression {
                format!("(async () => ({body}\n))()")
            } else {
                format!("(async () => {{{script}\n}})()")
            };
            let value = match self.agent.script(&code, true)? {
                Script::Gave(value) => value,
                Script::Threw(why) => return Err(format!("The script threw: {why}")),
            };
            let mut told = vec![answer_of(value.as_ref())];
            if !expression && value.is_none() {
                told.push("(A script of statements gives back what it `return`s.)".to_owned());
            }
            told.extend(self.aftermath(run));
            said(lines(told))
        })
    }
}

/// An action's answer, its notes as they came.
fn did(verb: &str, found: Option<&Found>, notes: &[String]) -> String {
    let notes: Vec<&str> = notes.iter().map(String::as_str).collect();
    acted(verb, found, &notes)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// DevTools as a page answers them: the in-page driver's answers by the method asked, the person's presses
    /// counted as the test says.
    struct Page {
        input: RefCell<Vec<f64>>,
        sent: RefCell<Vec<String>>,
        /// The dialog a press opens.
        opens: Option<PageDialog>,
        dialog: RefCell<Option<PageDialog>>,
        yielded: Cell<bool>,
        gave_up: Cell<bool>,
        read: Cell<Option<u64>>,
    }

    fn page(input: &[f64]) -> Page {
        Page {
            input: RefCell::new(input.to_vec()),
            sent: RefCell::default(),
            opens: None,
            dialog: RefCell::default(),
            yielded: Cell::new(false),
            gave_up: Cell::new(false),
            read: Cell::new(None),
        }
    }

    impl Cdp for Page {
        fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, String> {
            if self.dialog.borrow().is_some() {
                return Err(DIALOG_OPEN.into());
            }
            self.sent.borrow_mut().push(method.to_owned());
            if params["type"] == "mousePressed" && self.opens.is_some() {
                *self.dialog.borrow_mut() = self.opens.clone();
                return Err(DIALOG_OPEN.into());
            }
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
                    } else if script.contains(".snapshot(") {
                        json!({ "ok": true, "text": "- button \"Save\" [ref=e1]", "nodes": 1, "truncated": false })
                    } else {
                        Value::Null
                    };
                    json!({ "result": { "type": "object", "value": value } })
                }
                _ => json!({}),
            })
        }
    }

    impl Around for Page {
        fn now(&self) -> Now {
            Now {
                address: "http://localhost:5173/".into(),
                title: "Refunds".into(),
                scale: 1.0,
                dialog: self.dialog.borrow().clone(),
                document: 4,
                ..Now::default()
            }
        }
        fn mark(&self) -> u64 {
            7
        }
        fn trouble(&self, _: u64) -> String {
            String::new()
        }
        fn gave_up(&self) -> bool {
            self.gave_up.get()
        }
        fn yields(&self) {
            self.yielded.set(true);
        }
        fn read(&self, document: Option<u64>) {
            self.read.set(document);
        }
    }

    fn does(page: &Page, call: Value) -> Done {
        let acting = Acting {
            agent: Agent::new(page, "", false),
            around: page,
        };
        acting.run(&crate::bridge::call_of(&call).unwrap())
    }

    fn click() -> Value {
        json!({ "op": "click", "target": { "selector": "#save" }, "button": "left", "double": false })
    }

    #[test]
    fn an_action_the_person_interrupts_stops_there() {
        // The person pressed in the page as the element was found: nothing is pressed, and what waits isn't done.
        let page = page(&[3.0, 4.0]);
        let stopped = does(&page, click()).unwrap_err();
        assert_eq!(stopped, words::yielded(""));
        let sent = page.sent.borrow();
        let presses = sent.iter().filter(|one| *one == "Input.dispatchMouseEvent");
        assert_eq!(presses.count(), 1, "the pointer moved there alone");
        assert!(page.yielded.get());
    }

    #[test]
    fn the_agent_s_own_presses_are_not_taken_for_the_person_s() {
        // Its own press counted once: the page's count goes up by exactly that.
        let done = does(&page(&[3.0, 3.0, 4.0]), click()).unwrap();
        assert!(
            done.text.starts_with("Clicked button “Save”.\n"),
            "{done:?}"
        );
        assert!(done.text.ends_with("\nLog mark: 7."), "{done:?}");
        // And one the person adds after the press stops it, saying the press was made.
        let stopped = does(&page(&[3.0, 3.0, 5.0]), click()).unwrap_err();
        assert_eq!(stopped, words::yielded("the press had been made"));
    }

    #[test]
    fn a_call_the_runtime_gave_up_on_presses_nothing() {
        let page = page(&[3.0]);
        page.gave_up.set(true);
        assert_eq!(does(&page, click()).unwrap_err(), GAVE_UP);
        let sent = page.sent.borrow().clone();
        let presses = sent.iter().filter(|one| *one == "Input.dispatchMouseEvent");
        assert_eq!(presses.count(), 1, "the pointer moved there alone");
        assert!(!page.yielded.get(), "what waits its turn is still done");
        let wait = json!({ "op": "wait", "text": "Saved", "seconds": 1 });
        assert_eq!(does(&page, wait).unwrap_err(), GAVE_UP);
    }

    #[test]
    fn a_dialog_an_action_opens_is_what_the_agent_hears_and_the_page_is_left_to_it() {
        let dialog = PageDialog {
            r#type: words::DialogType::Confirm,
            message: "Remove it?".into(),
            default_prompt: String::new(),
        };
        let mut page = page(&[3.0]);
        page.opens = Some(dialog.clone());
        let done = does(&page, click()).unwrap();
        assert_eq!(done.text, dialog_words(&dialog, true));
    }

    #[test]
    fn a_snapshot_says_where_the_page_is_and_keeps_which_document_its_refs_are_of() {
        let page = page(&[0.0]);
        let read = does(&page, json!({ "op": "snapshot" })).unwrap();
        assert_eq!(
            read.text,
            "Page: http://localhost:5173/ (“Refunds”)\n- button \"Save\" [ref=e1]"
        );
        assert_eq!(page.read.get(), Some(4));
    }
}
