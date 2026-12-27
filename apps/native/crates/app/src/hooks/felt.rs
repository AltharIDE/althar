//! `felt <what>`: a hand's movement made in the window, and when each frame after it was handed to the system
//! (conformance/budget/inside.ts), where no program may look at the display or press on it, as on a Mac's runner. Its
//! movements reach the window as the system's own events do, at the pace asked whatever the window has drawn, and nothing
//! draws but the window's own frames:
//!
//! - `felt keys ["cmd-k", …]`: keys, one straight after another, or `felt send …`, left to do what they do; `felt type <every> <letters>`: a letter each so many ms;
//! - `felt click <x> <y>`, `felt wheel <times> <every> <x> <y> <px>`, `felt drag <x> <y> <to x> <to y> <ms>`, whose Escape
//!   puts back what it moved, `felt pinch <times> <every> <x> <y> <share>`, `felt size <w> <h> <to w> <to h> <ms>`;
//! - `felt wait <ms>`: until nothing is drawn, from then; `felt watch <ms>`: that long.
//!
//! The others answer once no frame came for a while after the last of it. Frames are in ms from when it began, the pointer
//! already there and what it hovers drawn, and each letter from its key to its frame; `cpu` is how long the window's own
//! thread worked meanwhile, in ms.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui_kit::profiler::{self, FrameEvent, FrameTimingCollector, journal};
use gpui_kit::{
    AnyWindowHandle, AsyncApp, Keystroke, PinchEvent, PlatformInput, ScrollDelta, ScrollEvent,
    Window, point, px, size,
};
use serde_json::{Value, json};

use super::hand::pointer;
use super::key::Pressed;

/// Nothing drawn for this long is rest.
const QUIET: Duration = Duration::from_millis(350);
/// What a movement changes may take this long to begin to show.
const FIRST: Duration = Duration::from_millis(1500);
/// It is never waited for longer than this.
const LONGEST: Duration = Duration::from_secs(15);
/// Between two places of a pointer that is dragged, and two sizes of a window.
const MOVES: Duration = Duration::from_millis(8);
const SIZES: Duration = Duration::from_millis(16);

/// When each frame was handed to the system since a movement began; none is kept while nothing asks.
static TRIED: Mutex<Option<FrameTimingCollector>> = Mutex::new(None);
static VIEWS: Mutex<Option<journal::ForegroundJournalCollector>> = Mutex::new(None);

fn spread(mut all: Vec<f64>) -> Value {
    all.sort_by(f64::total_cmp);
    let at = |share: f64| {
        all.get(((all.len() as f64 - 1.) * share) as usize)
            .copied()
            .unwrap_or(0.)
    };
    let round = |n: f64| (n * 100.).round() / 100.;
    json!({ "n": all.len(), "median": round(at(0.5)), "p95": round(at(0.95)), "most": round(at(1.)), "sum": round(all.iter().sum()) })
}

/// What each part of the frames since took, by name.
fn tried() -> Value {
    let mut by: std::collections::BTreeMap<String, Vec<f64>> = Default::default();
    let ms = |lasted: Duration| lasted.as_secs_f64() * 1000.;
    let events = (TRIED.lock().ok())
        .and_then(|mut all| all.as_mut().map(FrameTimingCollector::collect_unseen));
    for event in events.unwrap_or_default() {
        match event {
            FrameEvent::Draw(frame) => {
                let mut says =
                    |name: &str, value: f64| by.entry(name.into()).or_default().push(value);
                says("draw ms", ms(frame.draw_duration()));
                says(
                    "draw: render and ask for layout ms",
                    ms(frame.phases.request_layout),
                );
                says("draw: layout and prepaint ms", ms(frame.phases.prepaint));
                says("draw: paint ms", ms(frame.phases.paint));
                says(
                    "draw: outside its phases ms",
                    ms(frame.draw_duration())
                        - ms(frame.phases.request_layout)
                        - ms(frame.phases.prepaint)
                        - ms(frame.phases.paint),
                );
                says("asked for, times a frame", frame.invalidations as f64);
                says(
                    "display's refresh ms",
                    frame.refresh_interval.map_or(0., ms),
                );
                if let (Some(work), Some(missed)) = (
                    frame.work(frame.draw_end),
                    frame.missed_refreshes(frame.draw_end),
                ) {
                    says("signal to drawn ms", ms(work));
                    says("refreshes missed before it is handed over", missed as f64);
                }
            }
            FrameEvent::Present(frame) => by
                .entry("present ms".into())
                .or_default()
                .push(ms(frame.present_duration())),
        }
    }
    let entries = (VIEWS.lock().ok())
        .and_then(|mut all| all.as_mut().map(|all| all.collect_unseen().entries));
    for entry in entries.unwrap_or_default() {
        let journal::ForegroundJournalEntry::Event(event) = entry else {
            continue;
        };
        let (name, lasted) = match event {
            journal::ForegroundEvent::View(view) => (
                format!("view {} {}", view.name, view.phase.as_str()),
                view.self_duration,
            ),
            journal::ForegroundEvent::Input(_) => ("input event ms".to_owned(), event.duration()),
            journal::ForegroundEvent::TaskPoll(_) => (
                "a task on the window's thread ms".to_owned(),
                event.duration(),
            ),
            _ => continue,
        };
        by.entry(name).or_default().push(ms(lasted));
    }
    if let Ok(mut all) = profiler::TRIAL.lock() {
        for (name, value) in all.drain(..) {
            by.entry(name.to_owned()).or_default().push(value);
        }
    }
    by.into_iter()
        .map(|(name, all)| (name, spread(all)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

static FRAMES: Mutex<Option<Vec<Instant>>> = Mutex::new(None);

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

/// Asks the window's thread for a word each 20 ms from a thread of its own, and where none comes for 300 ms has the system
/// say what every thread of the app does: temporary.
fn watched(cx: &mut AsyncApp) {
    static WATCHING: std::sync::Once = std::sync::Once::new();
    WATCHING.call_once(|| {
        let (asks, asked) = async_channel::unbounded::<Instant>();
        static ANSWERED: Mutex<Option<Instant>> = Mutex::new(None);
        cx.spawn(async move |_| {
            while let Ok(at) = asked.recv().await {
                if at.elapsed().as_millis() > 200 {
                    eprintln!("STALL the window's thread answered after {:?}", at.elapsed());
                }
                if let Ok(mut answered) = ANSWERED.lock() {
                    *answered = Some(Instant::now());
                }
            }
        })
        .detach();
        let _ = std::thread::Builder::new().name("watcher".into()).spawn(move || {
            let (mut said, mut samples) = (false, 0);
            loop {
                let slept = Instant::now();
                std::thread::sleep(Duration::from_millis(20));
                if slept.elapsed().as_millis() > 200 {
                    eprintln!("STALL the watcher itself slept {:?} for 20 ms", slept.elapsed());
                }
                let _ = asks.try_send(Instant::now());
                let quiet = ANSWERED.lock().ok().and_then(|at| *at).map_or(Duration::ZERO, |at| at.elapsed());
                if quiet.as_millis() < 300 {
                    said = false;
                } else if !said && samples < 8 {
                    said = true;
                    samples += 1;
                    eprintln!("STALL the window's thread has been quiet for {quiet:?}: sample {samples}");
                    let _ = std::process::Command::new("sample")
                        .args([std::process::id().to_string(), "1".into(), "1".into(), "-file".into(), format!("/tmp/feel-stall-{samples}.txt")])
                        .stdout(std::process::Stdio::null())
                        .spawn();
                }
            }
        });
    });
}

fn begin() -> Instant {
    profiler::set_trace_enabled(true);
    if let Ok(mut all) = TRIED.lock() {
        *all = Some(FrameTimingCollector::new());
    }
    if let Ok(mut all) = VIEWS.lock()
        && let Some(all) = all.as_mut()
    {
        all.collect_unseen();
    }
    if let Ok(mut all) = profiler::TRIAL.lock() {
        all.clear();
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
            if over || now >= began + LONGEST {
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
    let numbers: Vec<f32> = rest
        .split_whitespace()
        .filter_map(|word| word.parse().ok())
        .collect();
    if let Ok(mut all) = VIEWS.lock()
        && all.is_none()
    {
        *all = Some(cx.update(|cx| cx.foreground_journal().collector()));
    }
    watched(cx);
    let mut hand = Hand { window, cx };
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
        ("pan" | "zoom", &[times, every, x, y, dx, dy]) => {
            hand.points("move", (x, y), false)?;
            hand.waits(Duration::from_millis(300)).await;
            began = begin();
            for n in 0..times as u32 {
                let due = began + Duration::from_secs_f32(every / 1000.) * n;
                hand.until(due).await;
                late.push(due.elapsed().as_secs_f64() * 1000.);
                // There and back.
                let way = if n * 2 < times as u32 { 1. } else { -1. };
                hand.sends(PlatformInput::Scroll(ScrollEvent {
                    position: point(px(x), px(y)),
                    delta: ScrollDelta::Pixels(point(px(-dx * way), px(-dy * way))),
                    modifiers: gpui_kit::Modifiers {
                        control: does == "zoom",
                        ..Default::default()
                    },
                    ..ScrollEvent::default()
                }))?;
            }
        }
        ("hover", &[x, y, to_x, to_y, ms]) => {
            hand.points("move", (x, y), false)?;
            hand.waits(Duration::from_millis(300)).await;
            began = begin();
            loop {
                // There and back, twice.
                let along = through(began, ms);
                let way = 1. - ((along * 4.) % 2. - 1.).abs();
                hand.points("move", (x + (to_x - x) * way, y + (to_y - y) * way), false)?;
                if along >= 1. {
                    break;
                }
                hand.waits(MOVES).await;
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
    let frames = FRAMES.lock().ok().and_then(|mut frames| frames.take());
    let since = WORKED.lock().map_or(Duration::ZERO, |since| *since);
    let cpu = worked().map(|now| now.saturating_sub(since).as_secs_f64() * 1000.);
    let tried = tried();
    let letters = shown(&sent, frames.as_deref().unwrap_or_default());
    // Put back, so nothing comes of the drag.
    if let ("drag", &[.., x, y, _]) = (does, numbers.as_slice()) {
        hand.presses("escape")?;
        hand.points("up", (x, y), true)?;
    }
    let ms = |at: Instant| at.saturating_duration_since(began).as_secs_f64() * 1000.;
    let frames: Vec<f64> = frames.unwrap_or_default().into_iter().map(ms).collect();
    Ok(json!({ "frames": frames, "letters": letters, "late": late, "cpu": cpu, "tried": tried }))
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
