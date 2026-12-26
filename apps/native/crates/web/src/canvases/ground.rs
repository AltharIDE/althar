//! A canvas of boards on its ground (ADR-104): Althar's script that lays the boards out, run in a world of the page's
//! own, apart from what the boards run (`apps/desktop/src/overlay/ground.ts`), and what goes between it and the
//! window: how it shows, the comments' pins, a part pointed at, its keys and its downloads. The part of `views.ts` that
//! held Electron's view of one (`ground`, `change`, `pins`, `find`, `clear`, `pictureOf`).
//!
//! Each load of the page starts it afresh, laid out as it was. In Electron the window's comment box couldn't be drawn
//! over the view, so a picture of the canvas stood in for it; here the box is drawn over the page itself, and only the
//! crop of what was pointed at is taken.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine;
use serde_json::{Map, Value, json};

use super::boards::{
    CanvasBoards, GroundChange, GroundDownload, GroundPart, GroundPin, ground_download_of,
};
use super::pan::Hold;
use crate::picked::{BoxRect, CROP_MARGIN, CROP_TALLEST, PageSize, Picked, crop_of, picked_of};
use crate::web::Devtools;

/// The world the ground runs in, neither the page's nor the agents'.
const WORLD: &str = "althar-ground";
/// How wide a crop of a part pointed at goes, at most.
const CROP_WIDEST: f64 = 1_600.0;
/// How long the ground is waited for: longer than it stays quiet with no news (`QUIET_MS`, 20 s).
const QUIET: Duration = Duration::from_secs(30);
/// How long anything else asked of it is.
const ASKED: Duration = Duration::from_secs(10);
/// Between two tries at a page that isn't there to run in yet, or was loaded again.
const AGAIN: Duration = Duration::from_millis(60);

/// A part of a board pointed at, for a comment on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointed {
    /// Its page's and its board's names.
    pub page: String,
    pub board: String,
    pub picked: Picked,
    /// Where it shows in the view, in points.
    pub at: BoxRect,
    /// A picture of it, a PNG, where one could be taken.
    pub crop: Option<Vec<u8>>,
}

/// What the ground says.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// How it shows now (`GroundState`), as the ground has it.
    State(Value),
    /// The boards are drawn: there to be looked at.
    Drawn,
    Pointed(Box<Pointed>),
    /// A comment's pin pressed, by its number.
    Pin(u32),
    /// A key the window acts on: `escape`, `older`, `newer`, or its chip's `open`, `close` and `comment`.
    Key(String),
    /// A board to download, from the button on it.
    Download(GroundDownload),
}

/// What the chip on the ground says beside a conversation: the canvas's title, and whether it takes a comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub title: String,
    pub comment: bool,
}

impl Chip {
    fn said(chip: Option<&Chip>) -> Value {
        chip.map_or(
            Value::Null,
            |chip| json!({ "title": chip.title, "comment": chip.comment }),
        )
    }
}

/// What the ground is started with.
#[derive(Clone)]
pub struct Laid {
    /// `overlay/ground.js`.
    pub script: String,
    pub boards: CanvasBoards,
    /// The language its controls read in.
    pub locale: String,
    pub chip: Option<Chip>,
    /// How it last showed, to start by: its view, page, board and tool; empty where it never did.
    pub wanted: Map<String, Value>,
}

type Ask = Box<dyn FnOnce(&Held) + Send>;

/// The window's hold on a ground: it stops hearing it as the last clone goes.
#[derive(Clone)]
pub struct Ground {
    held: Arc<Held>,
    asks: Sender<Ask>,
    _open: Arc<Open>,
}

struct Open(Arc<Held>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.gone.store(true, Ordering::Relaxed);
    }
}

struct Held {
    cdp: Devtools,
    laid: Laid,
    /// The world the ground runs in on the load that shows, once it started.
    world: Mutex<Option<i64>>,
    /// How the window last had it show, kept to lay the boards out the same after a load.
    wanted: Mutex<Map<String, Value>>,
    pins: Mutex<Vec<GroundPin>>,
    /// The middle button's drags the page hasn't heard yet.
    moves: Mutex<VecDeque<Option<Hold>>>,
    chip: Mutex<Option<Chip>>,
    gone: AtomicBool,
    /// Which load is being heard, counted up as another comes: what an earlier one still says is let go.
    load: AtomicU64,
    /// The document of the load that is heard, as Chromium names it.
    document: Mutex<Option<String>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Held {
    fn evaluate(&self, world: i64, code: &str, within: Duration) -> Result<Value, String> {
        let answer = self.cdp.call(
            "Runtime.evaluate",
            json!({ "expression": code, "contextId": world, "returnByValue": true, "awaitPromise": true }),
            within,
        )?;
        match answer.get("exceptionDetails") {
            Some(thrown) => Err(thrown.to_string()),
            None => Ok(answer["result"]["value"].clone()),
        }
    }

    /// Asks the ground of the load that shows; nothing where it hasn't started.
    fn ask(&self, code: &str) -> Option<Value> {
        let world = (*locked(&self.world))?;
        self.evaluate(world, code, ASKED).ok()
    }

    fn live(&self, load: u64) -> bool {
        !self.gone.load(Ordering::Relaxed) && self.load.load(Ordering::Relaxed) == load
    }

    /// Makes the ground's world in the page as it is loaded now, once it has a body to build in: the world, and the
    /// document it is of.
    fn made(&self) -> Result<(i64, String), String> {
        let tree = self.cdp.call("Page.getFrameTree", json!({}), ASKED)?;
        let world = self.cdp.call(
            "Page.createIsolatedWorld",
            json!({ "frameId": tree["frameTree"]["frame"]["id"], "worldName": WORLD }),
            ASKED,
        )?["executionContextId"]
            .as_i64()
            .ok_or("no world to run in")?;
        let ready = self.evaluate(
            world,
            "location.protocol === 'althar-canvas:' && document.readyState === 'complete'",
            ASKED,
        )?;
        if ready == Value::Bool(true) {
            Ok((
                world,
                tree["frameTree"]["frame"]["loaderId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            ))
        } else {
            Err("still loading".into())
        }
    }

    /// Starts the ground on the page as it is loaded now, and hears it until the page is loaded again or the window
    /// lets go of it.
    fn hear(&self, load: u64, tell: &dyn Fn(News)) -> Result<(), String> {
        let (world, document) = self.made()?;
        if !self.live(load) {
            return Ok(());
        }
        *locked(&self.document) = Some(document);
        let wanted = Value::Object(locked(&self.wanted).clone());
        let started = self.evaluate(
            world,
            &format!(
                // The world has no locale set: it is told which before the script reads a word.
                "globalThis.__altharLocale={};\n{}\n;globalThis.__altharGround.start({}, {wanted})",
                json!(self.laid.locale),
                self.laid.script,
                serde_json::to_string(&self.laid.boards.pages).map_err(|why| why.to_string())?,
            ),
            ASKED,
        )?;
        if !self.live(load) {
            return Ok(());
        }
        *locked(&self.world) = Some(world);
        let pins = locked(&self.pins).clone();
        if !pins.is_empty() {
            self.ask(&pins_call(&pins));
        }
        let chip = locked(&self.chip).clone();
        if chip.is_some() {
            self.ask(&chip_call(chip.as_ref()));
        }
        tell(News::State(started["state"].clone()));
        tell(News::Drawn);
        let mut seq = started["seq"].as_f64().ok_or("the ground didn't start")?;
        while self.live(load) {
            let news = self.evaluate(
                world,
                &format!("globalThis.__altharGround.next({seq})"),
                QUIET,
            )?;
            if !self.live(load) {
                return Ok(());
            }
            seq = news["seq"].as_f64().ok_or("the ground went")?;
            let state = &news["state"];
            {
                let mut wanted = locked(&self.wanted);
                for part in ["view", "page", "board", "tool"] {
                    if let Some(value) = state.get(part) {
                        wanted.insert(part.into(), value.clone());
                    }
                }
            }
            for event in news["events"].as_array().into_iter().flatten() {
                if let Some(said) = self.said(event) {
                    tell(said);
                }
            }
            tell(News::State(state.clone()));
        }
        Ok(())
    }

    /// What the person did on the ground, each part what it should be.
    fn said(&self, event: &Value) -> Option<News> {
        match event["kind"].as_str()? {
            "pointed" => self
                .pointed(event)
                .map(|pointed| News::Pointed(Box::new(pointed))),
            "pin" => Some(News::Pin(u32::try_from(event["n"].as_u64()?).ok()?)),
            "key" => {
                let key = event["key"].as_str()?;
                ["escape", "older", "newer", "open", "close", "comment"]
                    .contains(&key)
                    .then(|| News::Key(key.to_owned()))
            }
            "download" => ground_download_of(event).map(News::Download),
            _ => None,
        }
    }

    /// A part as the ground says it, with a crop of it.
    fn pointed(&self, part: &Value) -> Option<Pointed> {
        let picked = picked_of(&part["picked"])?;
        let side = |name: &str| part["at"][name].as_f64().filter(|side| side.is_finite());
        let at = BoxRect {
            x: side("x")?,
            y: side("y")?,
            width: side("width")?,
            height: side("height")?,
        };
        Some(Pointed {
            page: part["page"].as_str()?.to_owned(),
            board: part["board"].as_str()?.to_owned(),
            crop: self.crop(at),
            picked,
            at,
        })
    }

    /// A picture of a part of the view; one that can't be had leaves the comment without it, never without the comment.
    fn crop(&self, at: BoxRect) -> Option<Vec<u8>> {
        let size = self.ask("[innerWidth, innerHeight]")?;
        let view = PageSize {
            width: size[0].as_f64()?,
            height: size[1].as_f64()?,
        };
        let rounded = BoxRect {
            x: at.x.round(),
            y: at.y.round(),
            width: at.width.round(),
            height: at.height.round(),
        };
        let clip = crop_of(rounded, view, CROP_MARGIN, CROP_TALLEST)?;
        let scale = crop_scale(clip.width);
        let shot = self
            .cdp
            .call(
                "Page.captureScreenshot",
                json!({
                    "format": "png",
                    "clip": { "x": clip.x, "y": clip.y, "width": clip.width, "height": clip.height, "scale": scale },
                }),
                ASKED,
            )
            .ok()?;
        base64::engine::general_purpose::STANDARD
            .decode(shot["data"].as_str()?)
            .ok()
    }
}

/// How much smaller a crop is taken, so it is never wider than it needs to be.
fn crop_scale(width: f64) -> f64 {
    (CROP_WIDEST / width.max(1.0)).min(1.0)
}

/// Hears a load of the page on a thread of its own, once the page is there to run in.
fn hear_load(held: &Arc<Held>, load: u64, tell: &Arc<dyn Fn(News) + Send + Sync>) {
    let (held, tell) = (held.clone(), tell.clone());
    std::thread::spawn(move || {
        while held.live(load) {
            let Err(why) = held.hear(load, &*tell) else {
                return;
            };
            if std::env::var_os("ALTHAR_WEB_DEBUG").is_some() {
                eprintln!("althar-web: the ground: {why}");
            }
            std::thread::sleep(AGAIN);
        }
    });
}

fn pins_call(pins: &[GroundPin]) -> String {
    format!(
        "globalThis.__altharGround.pins({})",
        serde_json::to_string(pins).unwrap_or_else(|_| "[]".into())
    )
}

fn chip_call(chip: Option<&Chip>) -> String {
    format!(
        "globalThis.__altharGround.set({})",
        json!({ "chip": Chip::said(chip) })
    )
}

impl Ground {
    /// Lays the boards out on a page, and says on a thread of its own what comes of it.
    pub fn start(cdp: Devtools, laid: Laid, tell: impl Fn(News) + Send + Sync + 'static) -> Ground {
        let chip = Mutex::new(laid.chip.clone());
        let wanted = Mutex::new(laid.wanted.clone());
        let events = cdp.events();
        let held = Arc::new(Held {
            cdp,
            laid,
            world: Mutex::new(None),
            wanted,
            pins: Mutex::default(),
            moves: Mutex::default(),
            chip,
            gone: AtomicBool::new(false),
            load: AtomicU64::new(0),
            document: Mutex::default(),
        });
        let tell: Arc<dyn Fn(News) + Send + Sync> = Arc::new(tell);
        hear_load(&held, 0, &tell);
        // The page loaded again: its ground starts afresh there. What an earlier load was asked may go unanswered, as
        // Chromium keeps the page it left for a while.
        let loading = held.clone();
        std::thread::spawn(move || {
            let _ = loading.cdp.call("Page.enable", json!({}), ASKED);
            for event in events {
                if loading.gone.load(Ordering::Relaxed) {
                    return;
                }
                let frame = &event["params"]["frame"];
                if event["method"] != "Page.frameNavigated" || frame.get("parentId").is_some() {
                    continue;
                }
                if frame["loaderId"].as_str() == locked(&loading.document).as_deref() {
                    continue;
                }
                let load = loading.load.fetch_add(1, Ordering::Relaxed) + 1;
                *locked(&loading.world) = None;
                hear_load(&loading, load, &tell);
            }
        });
        // What the window asks goes on a thread too, in the order it asked: it never waits on the page.
        let (asks, asked) = mpsc::channel::<Ask>();
        let asking = held.clone();
        std::thread::spawn(move || {
            for ask in asked {
                ask(&asking);
            }
        });
        Ground {
            _open: Arc::new(Open(held.clone())),
            held,
            asks,
        }
    }

    fn asked(&self, ask: impl FnOnce(&Held) + Send + 'static) {
        let _ = self.asks.send(Box::new(ask));
    }

    /// Changes how it shows: its view, page, board, zoom or tool. Kept, but for a step and the zoom, for every load after.
    pub fn change(&self, change: &GroundChange) {
        let Ok(Value::Object(asked)) = serde_json::to_value(change) else {
            return;
        };
        {
            let mut wanted = locked(&self.held.wanted);
            for (part, value) in &asked {
                if part != "step" && part != "zoom" {
                    wanted.insert(part.clone(), value.clone());
                }
            }
        }
        let code = format!("globalThis.__altharGround.set({})", Value::Object(asked));
        self.asked(move |held| {
            held.ask(&code);
        });
    }

    /// The comments' pins, in place of those drawn; kept for every load after.
    pub fn pins(&self, pins: Vec<GroundPin>) {
        {
            let mut kept = locked(&self.held.pins);
            if *kept == pins {
                return;
            }
            kept.clone_from(&pins);
        }
        self.asked(move |held| {
            held.ask(&pins_call(&pins));
        });
    }

    /// What the chip on it says beside a conversation, or none.
    pub fn chip(&self, chip: Option<Chip>) {
        {
            let mut kept = locked(&self.held.chip);
            if *kept == chip {
                return;
            }
            kept.clone_from(&chip);
        }
        self.asked(move |held| {
            held.ask(&chip_call(chip.as_ref()));
        });
    }

    /// Finds a part of a board again and brings it into view; `found` hears it, or nothing where it isn't there.
    pub fn find(&self, part: GroundPart, found: impl FnOnce(Option<Pointed>) + Send + 'static) {
        self.asked(move |held| {
            let at = held
                .ask(&format!(
                    "globalThis.__altharGround.find({}, {}, {})",
                    json!(part.page),
                    json!(part.board),
                    json!(part.selector)
                ))
                .filter(|part| part.is_object());
            found(at.and_then(|part| held.pointed(&part)));
        });
    }

    /// Moves around by how far the middle button has dragged, or none as it is let go.
    pub fn hold(&self, by: Option<Hold>) {
        {
            let mut moves = locked(&self.held.moves);
            // One the page hasn't heard yet is passed over for a newer: each says how far it has gone in all.
            if let (Some(Some(waiting)), Some(by)) = (moves.back_mut(), by) {
                *waiting = by;
                return;
            }
            moves.push_back(by);
        }
        self.asked(|held| {
            let Some(by) = locked(&held.moves).pop_front() else {
                return;
            };
            let by = by.map_or(Value::Null, |by| json!({ "x": by.x, "y": by.y }));
            held.ask(&format!("globalThis.__altharGround.hold({by})"));
        });
    }

    /// Takes away the outline of what was pointed at: its comment is written, or set aside.
    pub fn clear(&self) {
        self.asked(|held| {
            held.ask("globalThis.__altharGround.clear()");
        });
    }

    /// How a board's download went: saved or called off, or why it failed.
    pub fn downloaded(&self, page: i64, board: i64, why: Option<&str>) {
        let code = format!(
            "globalThis.__altharGround.downloaded({}, {})",
            json!({ "page": page, "board": board }),
            json!(why)
        );
        self.asked(move |held| {
            held.ask(&code);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_is_taken_smaller_only_where_it_is_wider_than_it_needs_to_be() {
        assert_eq!(crop_scale(640.0), 1.0);
        assert_eq!(crop_scale(1_600.0), 1.0);
        assert_eq!(crop_scale(3_200.0), 0.5);
    }
}
