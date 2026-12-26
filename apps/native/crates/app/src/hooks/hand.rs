//! The person's hand, one movement at a time, for what `down`, `move`, `up` and `key` don't say:
//!
//! - `hand hold <keystroke>`, `hand let-go <keystroke>`: one key pressed and held, as Space is to move around a canvas of
//!   boards, then let go;
//! - `hand down|move|up <x> <y> [left|middle]`: the pointer, with the button that is down; past the window's edge too, as
//!   the system goes on saying where it is while a button pressed in the window is down;
//! - `click <x> <y>`: the pointer there, pressed and let go, each as the system sends it: what it moves is heard before the
//!   next, and a frame is drawn of what changed. `timed` counts from the button let go, which is what acts, as Electron's
//!   does (timed.rs);
//! - `click <x> <y> on <x> <y> <width> <height>`: the same, on the part drawn in that box, looked for once the pointer is
//!   there and before it is pressed, as Playwright does: where it is there no longer, nothing is pressed and `moved` says so.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, AsyncApp, Bounds, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Window, point, px,
};
use serde_json::{Value, json};

use super::timed;

pub(super) fn answer(
    line: &str,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let words: Vec<&str> = line.split_whitespace().skip(1).collect();
    let event = match words.as_slice() {
        [does @ ("hold" | "let-go"), key] => {
            let os = cx.update(|cx| cx.platform_info().os);
            let keystroke = Keystroke::parse_with_os(key, os).map_err(|why| why.to_string())?;
            if *does == "hold" {
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held: false,
                    prefer_character_input: false,
                })
            } else {
                PlatformInput::KeyUp(KeyUpEvent { keystroke })
            }
        }
        [does, x, y, button @ ..] => {
            let at = |word: &str| word.parse::<f32>().map(px).map_err(|why| why.to_string());
            pointer(does, point(at(x)?, at(y)?), button.first().copied())?
        }
        _ => return Err(format!("no movement in {line}")),
    };
    cx.update(|cx| {
        window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.dispatch_event(event, cx);
        })
    })
    .map(|()| json!({}))
    .map_err(|_| "the window has closed".to_owned())
}

/// Presses again within this, this near, are one more of the same press, as the driver of the kit counts them.
const AGAIN: Duration = Duration::from_millis(500);
const NEAR: f32 = 4.;

struct Press {
    at: Instant,
    x: f32,
    y: f32,
    count: usize,
}

static LAST: Mutex<Option<Press>> = Mutex::new(None);

/// How many presses there one now makes in a row.
fn presses(x: f32, y: f32) -> usize {
    let Ok(mut last) = LAST.lock() else { return 1 };
    let count = match &*last {
        Some(was) if was.at.elapsed() <= AGAIN && (was.x - x).hypot(was.y - y) <= NEAR => {
            was.count + 1
        }
        _ => 1,
    };
    let at = Instant::now();
    *last = Some(Press { at, x, y, count });
    count
}

/// Where a `click` is, and the box of the part it is on where it says one.
pub(super) struct Click {
    at: (f32, f32),
    on: Option<[f32; 4]>,
}

/// What a `click` that says where it is by numbers asks.
pub(super) fn clicks_at(line: &str) -> Option<Click> {
    let words: Vec<&str> = line.strip_prefix("click ")?.split_whitespace().collect();
    let numbers = |words: &[&str]| -> Option<Vec<f32>> {
        words.iter().map(|word| word.parse().ok()).collect()
    };
    let (at, on) = match words.as_slice() {
        [x, y] => ([x, y], None),
        [x, y, "on", part @ ..] => ([x, y], Some(numbers(part)?.try_into().ok()?)),
        _ => return None,
    };
    Some(Click {
        at: (at[0].parse().ok()?, at[1].parse().ok()?),
        on,
    })
}

/// Whether a part is drawn in that box, to the pixel.
fn stands(on: [f32; 4], window: &Window) -> bool {
    window.elements().iter().any(|part| {
        let Bounds { origin, size } = part.bounds();
        [origin.x, origin.y, size.width, size.height]
            .iter()
            .zip(on)
            .all(|(is, was)| (f32::from(*is) - was).abs() < 1.)
    })
}

/// The pointer moved there, pressed and let go.
pub(super) fn click(
    Click { at: (x, y), on }: Click,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let position = point(px(x), px(y));
    let (button, click_count) = (MouseButton::Left, presses(x, y));
    let modifiers = cx
        .update(|cx| window.update(cx, |_, window, _| window.modifiers()))
        .map_err(|_| "the window has closed".to_owned())?;
    let does = [
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }),
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        }),
    ];
    for event in does {
        if matches!(event, PlatformInput::MouseUp(_)) {
            timed::pressed();
        }
        // Drawn as it is now first: what came in since the last frame moves the part in the next, between the press and its
        // release, and neither would be on it.
        if let (PlatformInput::MouseDown(_), Some(on)) = (&event, on)
            && let Ok(false) = cx.update(|cx| {
                window.update(cx, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    stands(on, window)
                })
            })
        {
            return Ok(json!({ "moved": true }));
        }
        // Apart, so what the event moved is heard before the frame.
        let sent = cx.update(|cx| {
            window.update(cx, |_, window, cx| {
                window.dispatch_event(event, cx);
            })
        });
        // What it pressed may have closed it.
        if sent.is_err() {
            break;
        }
        let _ = cx.update(|cx| window.update(cx, |_, window, cx| window.draw(cx).clear(cx)));
    }
    Ok(json!({}))
}

pub(super) fn pointer(
    does: &str,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    button: Option<&str>,
) -> Result<PlatformInput, String> {
    let button = match button {
        None => None,
        Some("left") => Some(MouseButton::Left),
        Some("middle") => Some(MouseButton::Middle),
        Some(other) => return Err(format!("no button is {other}")),
    };
    let modifiers = Modifiers::default();
    match (does, button) {
        ("move", pressed_button) => Ok(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers,
        })),
        ("down", Some(button)) => Ok(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        })),
        ("up", Some(button)) => Ok(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        })),
        _ => Err(format!("the hand can't {does}")),
    }
}
