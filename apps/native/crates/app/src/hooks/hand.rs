//! The person's hand, one movement at a time, for what `down`, `move`, `up` and `key` don't say:
//!
//! - `hand hold <keystroke>`, `hand let-go <keystroke>`: one key pressed and held, as Space is to move around a canvas of
//!   boards, then let go;
//! - `hand down|move|up <x> <y> [left|middle]`: the pointer, with the button that is down; past the window's edge too, as
//!   the system goes on saying where it is while a button pressed in the window is down.

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AsyncApp, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point, px,
};
use serde_json::{Value, json};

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

fn pointer(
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
