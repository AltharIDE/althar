//! What a spec reads of what the window draws over time, and what it sets about it for that: the frames drawn, what
//! animates in a box or in the conversation, where the conversation's blocks stand each frame, the words painted on any
//! frame, the last picture put on the Dock, the window's clock, a finished card grown, and a panic.
//!
//! What animates is read off the window's own pixels, taken about thirty times a second: a change on its own is what
//! ticks (a clock's second), and two within [`BURST`] in one place is something moving, whatever moves it (an element's
//! animation, a loop the scene runs alone, a colour fading): what moves changes where it was as well as where it is, and
//! two clocks that tick a moment apart are each in a place of their own.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use althar_kit::observe;
use gpui_kit::test::{ElementSnapshot, TestQueryExt};
use gpui_kit::{AnyWindowHandle, AsyncApp, Window};
use image::RgbaImage;
use serde_json::{Value, json};

/// Changes of one place closer than this are one movement, not two things that each changed once.
const BURST: Duration = Duration::from_millis(200);
/// How often the window's pixels are taken.
const EVERY: Duration = Duration::from_millis(30);

/// A box of the window's pixels: left, top, right, bottom.
type Area = [u32; 4];

/// The box of the pixels that differ between two pictures within `area`, leaving `but` out; none where they are alike.
fn differ(before: &RgbaImage, after: &RgbaImage, area: Area, but: Option<Area>) -> Option<Area> {
    if before.dimensions() != after.dimensions() {
        return Some(area);
    }
    let (width, height) = after.dimensions();
    let mut found: Option<Area> = None;
    for y in area[1]..area[3].min(height) {
        for x in area[0]..area[2].min(width) {
            let left_out = but.is_some_and(|b| x >= b[0] && x < b[2] && y >= b[1] && y < b[3]);
            if !left_out && before.get_pixel(x, y) != after.get_pixel(x, y) {
                let held = found.get_or_insert([x, y, x + 1, y + 1]);
                *held = [
                    held[0].min(x),
                    held[1].min(y),
                    held[2].max(x + 1),
                    held[3].max(y + 1),
                ];
            }
        }
    }
    found
}

/// Whether two boxes share a pixel, or stand against each other.
fn meet(one: Area, other: Area) -> bool {
    one[0] <= other[2] && other[0] <= one[2] && one[1] <= other[3] && other[1] <= one[3]
}

/// The pictures taken of a window, and the movements seen in them.
#[derive(Default)]
struct Watched {
    last: Option<RgbaImage>,
    /// What changed within the last [`BURST`].
    changed: Vec<(Instant, Area)>,
    /// Whether the movement under way has been said.
    said: bool,
    captures: u32,
    changes: u32,
    animations: Vec<String>,
}

impl Watched {
    fn took(&mut self, picture: RgbaImage, at: Instant, area: Area, but: Option<Area>) {
        self.captures += 1;
        if let Some(last) = &self.last
            && let Some(found) = differ(last, &picture, area, but)
        {
            self.changes += 1;
            (self.changed).retain(|(before, _)| at.duration_since(*before) < BURST);
            match self.changed.iter().rfind(|(_, was)| meet(*was, found)) {
                Some((before, was)) => {
                    if !self.said {
                        let area = |[left, top, right, bottom]: Area| {
                            format!("x {left}..{right}, y {top}..{bottom}")
                        };
                        self.animations.push(format!(
                            "pixels kept changing in {}, {} ms after {}",
                            area(found),
                            at.duration_since(*before).as_millis(),
                            area(*was)
                        ));
                        self.said = true;
                    }
                }
                None => self.said = false,
            }
            self.changed.push((at, found));
        }
        self.last = Some(picture);
    }
}

/// The window's parts as last drawn.
fn parts(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<(Vec<ElementSnapshot>, f32), String> {
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            (window.elements(), window.scale_factor())
        })
    })
    .map_err(|_| "the window has closed".to_owned())
}

fn area_of(part: &ElementSnapshot, scale: f32) -> Area {
    let bounds = part.bounds();
    let at = |value: gpui_kit::Pixels| (f32::from(value) * scale).max(0.) as u32;
    [
        at(bounds.origin.x),
        at(bounds.origin.y),
        at(bounds.origin.x + bounds.size.width),
        at(bounds.origin.y + bounds.size.height),
    ]
}

fn labelled<'a>(
    parts: &'a [ElementSnapshot],
    role: &str,
    label: &str,
) -> Option<&'a ElementSnapshot> {
    parts.iter().find(|part| {
        part.visible()
            && part.role().is_some_and(|one| super::role_name(one) == role)
            && part.label().is_some_and(|said| *said == *label)
    })
}

/// The conversation on show: its part, and the box of its pixels, down to the composer floating over its foot.
fn conversation(parts: &[ElementSnapshot], scale: f32) -> Option<(&ElementSnapshot, Area)> {
    let region = labelled(parts, "region", "Conversation")?;
    let mut area = area_of(region, scale);
    let composer = parts
        .iter()
        .filter(|part| {
            part.visible()
                && part
                    .role()
                    .is_some_and(|role| super::role_name(role).ends_with("textinput"))
        })
        .map(|part| area_of(part, scale)[1])
        .max();
    if let Some(top) = composer
        && top > area[1]
    {
        area[3] = area[3].min(top.saturating_sub(24));
    }
    Some((region, area))
}

/// `moving <x> <y> <width> <height> <ms>`: whether anything keeps changing in that box of the window over `ms`.
pub async fn moving(
    window: AnyWindowHandle,
    asked: &[&str],
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let [x, y, width, height, ms] = asked else {
        return Err("moving takes a box and a time".into());
    };
    let number = |text: &&str| text.parse::<f32>().map_err(|why| why.to_string());
    let (x, y, width, height) = (number(x)?, number(y)?, number(width)?, number(height)?);
    let ms = ms.parse::<u64>().map_err(|why| why.to_string())?;
    let scale = parts(window, cx)?.1;
    let at = |value: f32| (value * scale).max(0.) as u32;
    let area = [at(x), at(y), at(x + width), at(y + height)];
    let mut watched = Watched::default();
    let by = Instant::now() + Duration::from_millis(ms);
    // A slow computer takes fewer, and is given as long again for as many as tell what moves.
    let enough = (ms / 150 + 1) as u32;
    let latest = by + Duration::from_millis(ms);
    while Instant::now() < by || (watched.captures < enough && Instant::now() < latest) {
        let picture = crate::picture::on_screen(window, cx)
            .await
            .ok_or("the window's pixels can't be read")?;
        watched.took(picture, Instant::now(), area, None);
        cx.background_executor().timer(EVERY).await;
    }
    Ok(json!({
        "captures": watched.captures,
        "changes": watched.changes,
        "animations": watched.animations,
    }))
}

/// What has been heard of the conversation since `listen`.
#[derive(Default)]
struct Heard {
    pixels: Watched,
    moves: Vec<String>,
    frames: u32,
    blocks: usize,
    failed: Option<String>,
}

thread_local! {
    static LISTENING: RefCell<Option<Rc<RefCell<Heard>>>> = const { RefCell::new(None) };
}

fn current(heard: &Rc<RefCell<Heard>>) -> bool {
    LISTENING.with(|one| (one.borrow().as_ref()).is_some_and(|one| Rc::ptr_eq(one, heard)))
}

/// Whether one part is inside the other, or is it.
fn holds(one: &ElementSnapshot, other: &ElementSnapshot) -> bool {
    other.path().starts_with(one.path()) || one.path().starts_with(other.path())
}

/// The conversation's blocks in view: each part of it that is in no other part of it, but `changing`'s.
fn blocks(parts: &[ElementSnapshot], scale: f32, changing: &str) -> Vec<(String, String, f32)> {
    let Some((region, area)) = conversation(parts, scale) else {
        return Vec::new();
    };
    let card = labelled(parts, "article", changing);
    let within: Vec<&ElementSnapshot> = parts
        .iter()
        .filter(|part| {
            part.path().len() > region.path().len() && part.path().starts_with(region.path())
        })
        .collect();
    within
        .iter()
        .filter(|part| {
            let [_, top, _, bottom] = area_of(part, scale);
            part.visible()
                && bottom > top
                && bottom > area[1]
                && top < area[3]
                && card.is_none_or(|card| !holds(part, card))
                && !within.iter().any(|other| {
                    other.path().len() < part.path().len() && part.path().starts_with(other.path())
                })
        })
        .map(|part| {
            let key = part
                .path()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            let name = format!(
                "{} “{}”",
                part.role().map(super::role_name).unwrap_or_default(),
                part.label().map(ToString::to_string).unwrap_or_default()
            );
            (key.join("/"), name, f32::from(part.bounds().origin.y))
        })
        .collect()
}

/// Reads where each block stands as each frame starts, until another listening or none.
fn follow(
    heard: Rc<RefCell<Heard>>,
    changing: String,
    was: Vec<(String, String, f32)>,
    window: &mut Window,
) {
    observe::on_endless_frame(window, move |window, _| {
        if !current(&heard) {
            return;
        }
        let now = blocks(&window.elements(), window.scale_factor(), &changing);
        {
            let mut heard = heard.borrow_mut();
            heard.frames += 1;
            heard.blocks = heard.blocks.max(now.len());
            for (key, name, top) in &now {
                if let Some((_, _, before)) = was.iter().find(|one| one.0 == *key)
                    && (top - before).abs() >= 0.5
                {
                    heard.moves.push(format!("{name} {before} → {top}"));
                }
            }
        }
        follow(heard, changing, now, window);
    });
}

/// `listen <card>`: from now on hears what animates in the conversation and which of its blocks move, leaving out the
/// card of that name, which changes for real.
pub fn listen(
    window: AnyWindowHandle,
    changing: String,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let heard: Rc<RefCell<Heard>> = Rc::default();
    let (parts, scale) = parts(window, cx)?;
    if conversation(&parts, scale).is_none() {
        return Err("no conversation on show".into());
    }
    LISTENING.with(|one| *one.borrow_mut() = Some(heard.clone()));
    let (followed, card) = (heard.clone(), changing.clone());
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            follow(followed, card, Vec::new(), window)
        })
    })
    .map_err(|_| "the window has closed".to_owned())?;
    cx.spawn(async move |cx: &mut AsyncApp| {
        while current(&heard) {
            let picture = crate::picture::on_screen(window, cx).await;
            let drawn = self::parts(window, cx);
            let (Some(picture), Ok((parts, scale))) = (picture, drawn) else {
                heard.borrow_mut().failed = Some("the window's pixels can't be read".into());
                return;
            };
            if let Some((_, area)) = conversation(&parts, scale) {
                let card = labelled(&parts, "article", &changing).map(|card| area_of(card, scale));
                (heard.borrow_mut().pixels).took(picture, Instant::now(), area, card);
            }
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
    Ok(json!({}))
}

/// `heard`: what was heard since `listen`, which ends.
pub fn heard() -> Result<Value, String> {
    let heard = LISTENING
        .with(|one| one.borrow_mut().take())
        .ok_or("nothing is listened to")?;
    let heard = heard.borrow();
    if let Some(why) = &heard.failed {
        return Err(why.clone());
    }
    Ok(json!({
        "animations": heard.pixels.animations,
        "moves": heard.moves,
        "captures": heard.pixels.captures,
        "frames": heard.frames,
        "blocks": heard.blocks,
    }))
}

/// Whether the painted words are being watched, and each line that held the word since.
static WORDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static WATCHING_WORDS: AtomicBool = AtomicBool::new(false);

fn words(word: String, window: &mut Window) {
    window.keep_painted_text(true);
    observe::on_endless_frame(window, move |window, _| {
        if !WATCHING_WORDS.load(Ordering::SeqCst) {
            window.keep_painted_text(false);
            return;
        }
        let lines = observe::painted_text(window);
        if let Ok(mut seen) = WORDS.lock() {
            for line in &lines {
                if line.opacity > 0. && line.text.contains(&word) {
                    seen.push(line.text.to_string());
                    althar_window::shared::items::model::trial_says("PAINTED".into());
                }
            }
        }
        words(word, window);
    });
}

/// `words watch <word>`: from now on keeps each line painted on any frame that holds the word.
pub fn watch_words(
    window: AnyWindowHandle,
    word: String,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    if let Ok(mut seen) = WORDS.lock() {
        seen.clear();
    }
    if let Ok(mut all) = althar_window::shared::items::model::TRIAL.lock() {
        all.clear();
    }
    let already = WATCHING_WORDS.swap(true, Ordering::SeqCst);
    if !already {
        cx.update(|cx| window.update(cx, |_, window, _| words(word, window)))
            .map_err(|_| "the window has closed".to_owned())?;
    }
    Ok(json!({}))
}

/// `words seen`: those lines.
pub fn words_seen() -> Value {
    let mut seen = WORDS.lock().map(|seen| seen.clone()).unwrap_or_default();
    if let Ok(all) = althar_window::shared::items::model::TRIAL.lock() {
        let first = all.first().map(|one| one.0);
        if !seen.is_empty() {
            seen.extend(all.iter().map(|(at, words)| format!("{} ms {words}", first.map_or(0, |first| at.duration_since(first).as_millis()))));
        }
    }
    json!({ "seen": seen })
}

/// The picture last put on the Dock, as given to it.
static DOCK: Mutex<Option<&'static [u8]>> = Mutex::new(None);

/// Keeps what the app put on the Dock.
#[cfg(target_os = "macos")]
pub fn put_on_dock(picture: &'static [u8]) {
    if let Ok(mut held) = DOCK.lock() {
        *held = Some(picture);
    }
}

/// `dock`: its bytes, none where nothing was put there.
pub fn dock() -> Value {
    json!({ "picture": DOCK.lock().ok().and_then(|held| held.map(<[u8]>::to_vec)) })
}

/// Fixes the window's clock where `ALTHAR_WINDOW_CLOCK` says, in ms since 1970: what it reads of the time, from its
/// first screen. The app's own clock is the system's still.
pub fn fix_clock() {
    let asked = std::env::var("ALTHAR_WINDOW_CLOCK").ok();
    let at = asked
        .and_then(|ms| ms.parse::<i64>().ok())
        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok());
    if let Some(at) = at {
        althar_kit::clock::fix(at, jiff::tz::TimeZone::system());
    }
}

/// `panic <message>`: a panic nothing catches, on a thread of its own, as a bug in the app would be one.
pub fn panic(message: String) -> Value {
    let _ = std::thread::Builder::new()
        .name("althar-driver-panic".into())
        .spawn(move || panic!("{message}"));
    json!({})
}

/// `fault`: the app reads what isn't there, as a fault in it does, which no handler brings it back from.
pub fn fault() -> ! {
    let nowhere = std::hint::black_box(std::ptr::without_provenance::<u8>(8));
    // SAFETY: none: it faults, which is what is asked for.
    unsafe { nowhere.read_volatile() };
    std::process::abort()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use image::{Rgba, RgbaImage};

    use super::{Watched, differ};

    fn drawn(at: u32) -> RgbaImage {
        let mut picture = RgbaImage::new(8, 8);
        picture.put_pixel(at, 2, Rgba([255, 0, 0, 255]));
        picture
    }

    #[test]
    fn finds_what_differs_within_a_box_but_what_is_left_out() {
        let area = [0, 0, 8, 8];
        assert_eq!(differ(&drawn(1), &drawn(1), area, None), None);
        assert_eq!(differ(&drawn(1), &drawn(3), area, None), Some([1, 2, 4, 3]));
        assert_eq!(
            differ(&drawn(1), &drawn(3), [2, 0, 8, 8], None),
            Some([3, 2, 4, 3])
        );
        assert_eq!(differ(&drawn(1), &drawn(3), area, Some([0, 0, 8, 4])), None);
    }

    #[test]
    fn a_change_on_its_own_is_no_animation_and_changes_one_after_another_are_one() {
        let (mut watched, start) = (Watched::default(), Instant::now());
        let took = |watched: &mut Watched, x: u32, ms: u64| {
            watched.took(
                drawn(x),
                start + Duration::from_millis(ms),
                [0, 0, 8, 8],
                None,
            );
        };
        // A clock's second, twice over.
        took(&mut watched, 0, 0);
        took(&mut watched, 1, 30);
        took(&mut watched, 2, 1030);
        assert!(watched.animations.is_empty());
        took(&mut watched, 3, 1060);
        took(&mut watched, 4, 1090);
        assert_eq!(watched.animations.len(), 1);
        assert_eq!(watched.changes, 4);
    }

    #[test]
    fn two_clocks_a_moment_apart_are_no_animation_and_what_moves_beside_one_is() {
        let start = Instant::now();
        let heard = |lit: &[&[u32]]| {
            let mut watched = Watched::default();
            for (at, lit) in (0..).zip(lit) {
                let mut picture = RgbaImage::new(8, 8);
                for x in *lit {
                    picture.put_pixel(*x, 2, Rgba([255, 0, 0, 255]));
                }
                let at = start + Duration::from_millis(at * 90);
                watched.took(picture, at, [0, 0, 8, 8], None);
            }
            watched.animations.len()
        };
        assert_eq!(heard(&[&[], &[0], &[0, 6]]), 0);
        // One blinks, and a clock ticks between.
        assert_eq!(heard(&[&[], &[0], &[0, 6], &[6]]), 1);
    }
}
