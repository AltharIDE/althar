//! `felt <what>`: a hand's movement made in the window, and when each frame after it was handed to the system
//! (conformance/budget/inside.ts), where no program may look at the display or press on it, as on a Mac's runner. Its
//! movements reach the window as the system's own events do, at the pace asked whatever the window has drawn, and nothing
//! draws but the window's own frames:
//!
//! - `felt keys ["cmd-k", …]`: keys, one straight after another, or `felt send …`, left to do what they do; `felt type <every> <letters>`: a letter each so many ms;
//! - `felt click <x> <y>`, `felt wheel <times> <every> <x> <y> <px>`, `felt drag <x> <y> <to x> <to y> <ms>`, whose Escape
//!   puts back what it moved, `felt pinch <times> <every> <x> <y> <share>`, `felt size <w> <h> <to w> <to h> <ms>`;
//! - `felt flick <x> <y> [across] [wandering] [[felt, heard, by], …]`: a trackpad's wheel events (conformance/budget/judder.ts):
//!   when the pad felt each and when it is heard, in ms, and how far it goes, in px, the pointer moving some px round there
//!   meanwhile where it is `wandering`;
//! - `felt wait <ms>`: until nothing is drawn, from then; `felt watch <ms>`: that long.
//!
//! The others answer once no frame came for a while after the last of it. Frames are in ms from when it began, the pointer
//! already there and what it hovers drawn, and each letter from its key to its frame; `cpu` is how long the window's own
//! thread worked meanwhile, in ms. `showed` is what each frame was of, by the window's own word of it (`Window::on_shown`):
//! when it was begun, handed over and seen, how often the display shows one, the time its motion was drawn at, and how far
//! what was scrolled had gone; `seen_by` is who says when each was
//! seen: the `display`, that it was; the graphics `card`, that it was done with it; or the `window`, that it handed it over.
//!
//! `felt longest <ms>` has each answer by then though frames go on coming, as with agents at work.
//!
//! `felt before on|off` has all that follows drawn as it was before what moves was drawn for when it is seen, and a trackpad's
//! scroll with the frame: for the two to be held side by side in one program.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use althar_window::model::landed;
use gpui_kit::{
    AnyWindowHandle, AsyncApp, BackgroundExecutor, Keystroke, PinchEvent, PlatformInput,
    ScrollDelta, ScrollEvent, Showed, Window, point, px, size,
};
use serde_json::{Value, json};

use super::hand::pointer;
use super::key::Pressed;

/// Nothing drawn for this long is rest.
const QUIET: Duration = Duration::from_millis(350);
/// What a movement changes may take this long to begin to show.
const FIRST: Duration = Duration::from_millis(1500);
/// It is never waited for longer than this.
const LONGEST: u64 = 15_000;

/// The same where what goes on by itself never rests, in ms (`felt longest`).
static LONGEST_NOW: AtomicU64 = AtomicU64::new(LONGEST);
/// Between two places of a pointer that is dragged, and two sizes of a window.
const MOVES: Duration = Duration::from_millis(8);
const SIZES: Duration = Duration::from_millis(16);

/// When each frame was handed to the system since a movement began; none is kept while nothing asks.
static FRAMES: Mutex<Option<Vec<Instant>>> = Mutex::new(None);

/// What each frame since a movement began was of, and which the first is of all its window handed over.
static SHOWED: Mutex<Vec<Showed>> = Mutex::new(Vec::new());

/// How far what was scrolled had gone in the last frame handed over, and in the last before a movement began.
static SCROLLED: Mutex<(f64, f64)> = Mutex::new((0., 0.));

fn gone(frame: &Showed) -> f64 {
    -f64::from((frame.scrolled.x + frame.scrolled.y).as_f32())
}

/// Whether what is done is shown as it was before a frame's time was the display's and a trackpad's scroll the frame's.
static BEFORE: AtomicBool = AtomicBool::new(false);

/// How long the window's thread had worked as a movement began.
static WORKED: Mutex<Duration> = Mutex::new(Duration::ZERO);

/// How long this thread has worked, which is the window's; `None` where the system doesn't say.
fn worked() -> Option<Duration> {
    #[cfg(unix)]
    {
        let mut spent = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: it writes the time it is asked for where it is told to, and nothing else.
        let said = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut spent) };
        (said == 0).then(|| Duration::new(spent.tv_sec as u64, spent.tv_nsec as u32))
    }
    #[cfg(not(unix))]
    None
}

/// A frame was handed to the system.
pub fn drawn() {
    if let Ok(mut frames) = FRAMES.lock()
        && let Some(frames) = frames.as_mut()
    {
        frames.push(Instant::now());
    }
}

/// What a frame handed to the system was of.
pub fn showed(frame: Showed) {
    if let Ok(mut scrolled) = SCROLLED.lock() {
        scrolled.0 = gone(&frame);
    }
    if FRAMES.lock().is_ok_and(|frames| frames.is_some())
        && let Ok(mut showed) = SHOWED.lock()
    {
        showed.push(frame);
    }
}

fn begin() -> Instant {
    landed::say("felt begins");
    if let Ok(mut showed) = SHOWED.lock() {
        showed.clear();
    }
    if let Ok(mut scrolled) = SCROLLED.lock() {
        scrolled.1 = scrolled.0;
    }
    if let Ok(mut frames) = FRAMES.lock() {
        *frames = Some(Vec::new());
    }
    if let (Ok(mut since), Some(now)) = (WORKED.lock(), worked()) {
        *since = now;
    }
    Instant::now()
}

fn last() -> Option<Instant> {
    (FRAMES.lock().ok()).and_then(|frames| frames.as_ref().and_then(|all| all.last().copied()))
}

/// The window, and what is done in it.
struct Hand<'a> {
    window: AnyWindowHandle,
    cx: &'a mut AsyncApp,
}

impl Hand<'_> {
    fn does(&mut self, act: impl FnOnce(&mut Window, &mut gpui_kit::App)) -> Result<(), String> {
        (self.cx)
            .update(|cx| self.window.update(cx, |_, window, cx| act(window, cx)))
            .map_err(|_| "the window has closed".to_owned())
    }

    fn sends(&mut self, event: PlatformInput) -> Result<(), String> {
        self.does(|window, cx| {
            window.dispatch_event(event, cx);
        })
    }

    fn points(&mut self, does: &str, (x, y): (f32, f32), held: bool) -> Result<(), String> {
        let button = held.then_some("left");
        self.sends(pointer(does, point(px(x), px(y)), button)?)
    }

    fn presses(&mut self, key: &str) -> Result<(), String> {
        let mut chars = key.chars();
        let keystroke = match (chars.next(), chars.next()) {
            (Some(letter), None) => Keystroke {
                key: letter.to_string(),
                key_char: Some(letter.to_string()),
                ..Keystroke::default()
            },
            _ if key == "space" => Keystroke {
                key: key.to_owned(),
                key_char: Some(" ".to_owned()),
                ..Keystroke::default()
            },
            _ => {
                let os = self.cx.update(|cx| cx.platform_info().os);
                Keystroke::parse_with_os(key, os).map_err(|why| why.to_string())?
            }
        };
        let mut pressed = None;
        self.does(|window, cx| {
            pressed = Pressed::of(&keystroke, window);
            if pressed.is_none() {
                window.dispatch_keystroke(keystroke, cx);
            }
        })?;
        if let Some(pressed) = pressed {
            pressed.sent();
        }
        Ok(())
    }

    async fn waits(&self, lasts: Duration) {
        super::timely::wait(lasts, self.cx).await;
    }

    /// Until `at`, or not at all where that has gone.
    async fn until(&self, at: Instant) {
        self.waits(at.saturating_duration_since(Instant::now()))
            .await;
    }

    /// Until nothing has been drawn for a while, after what ended at `ended`.
    async fn rests(&self, began: Instant, ended: Instant) {
        loop {
            let now = Instant::now();
            let over = match last() {
                Some(frame) => now >= frame.max(ended) + QUIET,
                None => now >= ended + FIRST,
            };
            let longest = Duration::from_millis(LONGEST_NOW.load(Ordering::Relaxed));
            if over || now >= began + longest {
                return;
            }
            self.waits(Duration::from_millis(10)).await;
        }
    }
}

/// How far `at` is through what lasts `ms` from `began`, from nothing to one.
fn through(began: Instant, ms: f32) -> f32 {
    (began.elapsed().as_secs_f32() * 1000. / ms).min(1.)
}

/// How long each letter took to its frame, the first handed to the system after its key was sent, in ms. A press's own time
/// isn't it: a Mac types a letter once its key's event is over, which itself changed nothing.
fn shown(sent: &[Instant], frames: &[Instant]) -> Vec<f64> {
    (sent.iter())
        .filter_map(|key| {
            let frame = frames.iter().find(|frame| *frame >= key)?;
            Some(frame.duration_since(*key).as_secs_f64() * 1000.)
        })
        .collect()
}

pub(super) async fn answer(
    asked: &str,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let (does, rest) = asked.split_once(' ').ok_or("felt what")?;
    if does == "before" {
        BEFORE.store(rest == "on", Ordering::Relaxed);
        cx.update(|_| BackgroundExecutor::draw_by_the_clock(rest == "on"));
        return Ok(json!({ "before": rest == "on" }));
    }
    if does == "longest" {
        let ms = rest.parse().map_err(|_| "how long, in ms")?;
        LONGEST_NOW.store(ms, Ordering::Relaxed);
        return Ok(json!({ "longest": ms }));
    }
    let numbers: Vec<f32> = rest
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    let mut hand = Hand { window, cx };
    let mut first = 0;
    hand.does(|window, _| {
        window.watch_shown(true);
        first = window.frames_presented() + 1;
    })?;
    let mut began = begin();
    let mut sent = Vec::new();
    // How late each notch of the wheel left, in ms: by what held the window's thread.
    let mut late = Vec::new();
    match (does, numbers.as_slice()) {
        ("keys" | "send", _) => {
            let keys: Vec<String> =
                serde_json::from_str(rest).map_err(|_| "which keys, as a JSON list")?;
            for key in keys {
                hand.presses(&key)?;
            }
        }
        ("type", [every, ..]) => {
            let typed = rest.split_whitespace().nth(1).ok_or("which letters")?;
            let every = Duration::from_secs_f32(every / 1000.);
            for (n, letter) in (0u32..).zip(typed.chars()) {
                hand.until(began + every * n).await;
                sent.push(Instant::now());
                hand.presses(&letter.to_string())?;
            }
        }
        ("click", &[x, y]) => {
            hand.points("move", (x, y), false)?;
            hand.waits(Duration::from_millis(400)).await;
            began = begin();
            hand.points("down", (x, y), true)?;
            hand.points("up", (x, y), true)?;
        }
        ("wheel", &[times, every, x, y, by]) => {
            hand.points("move", (x, y), false)?;
            hand.waits(Duration::from_millis(300)).await;
            began = begin();
            for n in 0..times as u32 {
                let due = began + Duration::from_secs_f32(every / 1000.) * n;
                hand.until(due).await;
                late.push(due.elapsed().as_secs_f64() * 1000.);
                hand.sends(PlatformInput::Scroll(ScrollEvent {
                    position: point(px(x), px(y)),
                    delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
                    ..ScrollEvent::default()
                }))?;
            }
        }
        ("flick", &[x, y, ..]) => {
            let (way, deltas) = rest.split_once('[').ok_or("which deltas")?;
            let (across, wanders) = (way.contains("across"), way.contains("wandering"));
            let deltas: Vec<[f64; 3]> =
                serde_json::from_str(&format!("[{deltas}")).map_err(|why| why.to_string())?;
            hand.points("move", (x, y), false)?;
            hand.waits(Duration::from_millis(300)).await;
            began = begin();
            for [felt, heard, by] in deltas {
                let due = began + Duration::from_secs_f64(heard / 1000.);
                hand.until(due).await;
                late.push(due.elapsed().as_secs_f64() * 1000.);
                let (x, y) = match wanders {
                    true => {
                        let turned = (heard / 90.) as f32;
                        let to = (x + 12. * turned.sin(), y + 12. * (turned.cos() - 1.));
                        hand.points("move", to, false)?;
                        to
                    }
                    false => (x, y),
                };
                let event = PlatformInput::Scroll(ScrollEvent {
                    position: point(px(x), px(y)),
                    delta: ScrollDelta::Pixels(match across {
                        true => point(px(-by as f32), px(0.)),
                        false => point(px(0.), px(-by as f32)),
                    }),
                    felt: Some(began + Duration::from_secs_f64(felt / 1000.)),
                    ..ScrollEvent::default()
                });
                // As the system's come, which are held for the frame.
                hand.does(|window, cx| match BEFORE.load(Ordering::Relaxed) {
                    true => _ = window.dispatch_event(event, cx),
                    false => _ = window.hear_input(event, cx),
                })?;
            }
        }
        ("pinch", &[times, every, x, y, by]) => {
            hand.points("move", (x, y), false)?;
            hand.waits(Duration::from_millis(300)).await;
            began = begin();
            for n in 0..times as u32 {
                hand.until(began + Duration::from_secs_f32(every / 1000.) * n)
                    .await;
                hand.sends(PlatformInput::Pinch(PinchEvent {
                    position: point(px(x), px(y)),
                    delta: by,
                    ..PinchEvent::default()
                }))?;
            }
        }
        ("drag", &[x, y, to_x, to_y, ms]) => {
            hand.points("move", (x, y), false)?;
            hand.points("down", (x, y), true)?;
            hand.waits(Duration::from_millis(300)).await;
            began = begin();
            loop {
                let along = through(began, ms);
                let at = (x + (to_x - x) * along, y + (to_y - y) * along);
                hand.points("move", at, true)?;
                if along >= 1. {
                    break;
                }
                hand.waits(MOVES).await;
            }
        }
        ("size", &[w, h, to_w, to_h, ms]) => loop {
            let along = through(began, ms);
            let asked = size(px(w + (to_w - w) * along), px(h + (to_h - h) * along));
            hand.does(|window, _| window.resize(asked))?;
            if along >= 1. {
                break;
            }
            hand.waits(SIZES).await;
        },
        ("wait" | "watch", &[ms]) => {
            hand.waits(Duration::from_secs_f32(ms / 1000.)).await;
        }
        _ => return Err(format!("no movement in {asked}")),
    }
    if !matches!(does, "watch" | "send") {
        hand.rests(began, Instant::now()).await;
    }
    landed::say("felt ends");
    let frames = FRAMES.lock().ok().and_then(|mut frames| frames.take());
    let since = WORKED.lock().map_or(Duration::ZERO, |since| *since);
    let cpu = worked().map(|now| now.saturating_sub(since).as_secs_f64() * 1000.);
    let letters = shown(&sent, frames.as_deref().unwrap_or_default());
    // Put back, so nothing comes of the drag.
    if let ("drag", &[.., x, y, _]) = (does, numbers.as_slice()) {
        hand.presses("escape")?;
        hand.points("up", (x, y), true)?;
    }
    let ms = |at: Instant| at.saturating_duration_since(began).as_secs_f64() * 1000.;
    // The last of them are seen after they were handed over.
    hand.waits(Duration::from_millis(60)).await;
    let mut seen = Vec::new();
    hand.does(|window, _| {
        seen = window.take_shown();
        window.watch_shown(false);
    })?;
    let showed = SHOWED
        .lock()
        .map_or_else(|_| Vec::new(), |mut all| std::mem::take(&mut *all));
    // The least that is known of all of them says when each was seen.
    let of = |one: &Showed| seen.get(one.frame.checked_sub(first)?).copied();
    let known = |what: fn(gpui_kit::Shown) -> bool| {
        !showed.is_empty()
            && showed
                .iter()
                .filter_map(of)
                .filter(|one| what(*one))
                .count()
                * 2
                > showed.len()
    };
    let seen_by = match (
        known(|one| one.shown.is_some()),
        known(|one| one.done.is_some()),
    ) {
        (true, _) => "display",
        (_, true) => "card",
        _ => "window",
    };
    let from = SCROLLED.lock().map_or(0., |scrolled| scrolled.1);
    let showed: Vec<Value> = (showed.iter())
        .filter_map(|one| {
            let came = of(one).unwrap_or_default();
            // Before it began, for what was drawn just then.
            let ms = |at: Instant| match at.checked_duration_since(began) {
                Some(after) => after.as_secs_f64() * 1000.,
                None => -began.duration_since(at).as_secs_f64() * 1000.,
            };
            Some(json!({
                "began": ms(one.began),
                "handed": ms(one.handed),
                "waited": one.waited.as_secs_f64() * 1000.,
                "planned": one.display.map(|display| ms(display.at)),
                "done": came.done.map(ms),
                "seen": came.shown.map(ms),
                "every": one.display.map(|display| display.every.as_secs_f64() * 1000.),
                "timed": ms(one.timed),
                "drawn": one.drawn,
                "scrolled": gone(one) - from,
            }))
        })
        .collect();
    let frames: Vec<f64> = frames.unwrap_or_default().into_iter().map(ms).collect();
    Ok(json!({
        "frames": frames,
        "letters": letters,
        "late": late,
        "cpu": cpu,
        "showed": showed,
        "clock": landed::now() - began.elapsed().as_secs_f64() * 1000.,
        "seen_by": seen_by,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_is_shown_by_the_first_frame_after_its_key() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let frames = [at(3), at(12), at(20), at(130)];
        assert_eq!(shown(&[at(5), at(125)], &frames), [7., 5.]);
        assert_eq!(shown(&[at(131)], &frames), [0.; 0], "none came");
    }
}
