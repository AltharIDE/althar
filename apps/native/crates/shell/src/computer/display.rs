//! What a task may never do with the whole display: press Althar's own controls, or the system's, which stay the
//! person's (`main/computer/display.ts`).

use super::calls::{Call, Pixel, Place};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rectangle {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The size of the display's latest screenshot, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub width: f64,
    pub height: f64,
}

/// Where the person's own windows are, and the display they are on.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub display: Rectangle,
    /// Althar's own windows, where they show.
    pub ours: Vec<Rectangle>,
    /// One of them has the keys.
    pub in_front: bool,
    /// The bar across the top of the display, where the system has one, in the display's points.
    pub menu_bar: Option<Rectangle>,
}

const MODIFIERS: [&str; 5] = ["cmd", "shift", "option", "ctrl", "fn"];

fn plainly(key: &str) -> &str {
    match key {
        "command" | "meta" | "super" => "cmd",
        "control" => "ctrl",
        "alt" | "opt" => "option",
        "enter" => "return",
        "esc" => "escape",
        "del" | "backspace" => "delete",
        "spacebar" => "space",
        other => other,
    }
}

/// Keys as a lead gives them (`["cmd","space"]`, `["cmd+space"]`, `["Return"]`): the modifiers held, and the one pressed.
pub fn key_chord(keys: &[String]) -> Option<(Vec<String>, String)> {
    let all: Vec<String> = keys
        .iter()
        .flat_map(|key| key.split('+'))
        .filter(|key| !key.is_empty())
        .map(|key| plainly(&key.to_lowercase()).to_owned())
        .collect();
    let mut held: Vec<String> = Vec::new();
    let mut pressed = Vec::new();
    for key in all {
        if !MODIFIERS.contains(&key.as_str()) {
            pressed.push(key);
        } else if !held.contains(&key) {
            held.push(key);
        }
    }
    match <[String; 1]>::try_from(pressed) {
        Ok([key]) => Some((held, key)),
        Err(_) => None,
    }
}

/// Chords the system takes whichever app is in front, so they never reach Althar's window: Spotlight and the switcher.
const SYSTEM_CHORDS: [&str; 3] = ["cmd+space", "cmd+tab", "cmd+shift+tab"];

/// What keeps an input to the whole display off Althar's own windows and the menu bar, said so a task can do it another
/// way. A point goes anywhere but there; keys and typing go to the app in front, so they wait while Althar is, but for
/// the system's own chords.
pub fn input_problem(call: &Call, frame: Option<Frame>, layout: &Layout) -> Option<String> {
    if layout.in_front && matches!(call, Call::Key { .. } | Call::Type { .. }) {
        let chord = match call {
            Call::Key { keys, .. } => key_chord(keys),
            _ => None,
        };
        let system = chord.is_some_and(|(mut held, key)| {
            held.sort();
            held.push(key);
            SYSTEM_CHORDS.contains(&held.join("+").as_str())
        });
        if !system {
            return Some("Althar’s window is in front, so keys and typing to \"desktop\" would reach it. Bring the app forward first: click it in the Dock, or open it with Spotlight (key [\"cmd\",\"space\"]); or send the keys to the app’s window with foreground: true.".into());
        }
    }
    let point = |place: &Place| match place {
        Place::Point(at) => Some(*at),
        Place::Element(_) => None,
    };
    let (from, to): (Option<Pixel>, Option<Pixel>) = match call {
        Call::Key { .. } => return None,
        Call::Click { at, .. } => (point(at), None),
        Call::Type { at, .. } => (at.as_ref().and_then(point), None),
        Call::Scroll { at, .. } => (Some(*at), None),
        Call::Drag { from, to, .. } => (Some(*from), Some(*to)),
        _ => (None, None),
    };
    let Some(frame) = frame.filter(|frame| frame.width > 0.0 && frame.height > 0.0) else {
        return Some(
            "Observe \"desktop\" first: input to the display is placed on its latest screenshot."
                .into(),
        );
    };
    let from = from?;
    let display = layout.display;
    let on = |at: Pixel| {
        (
            display.x + f64::from(at.x) * display.width / frame.width,
            display.y + f64::from(at.y) * display.height / frame.height,
        )
    };
    let first = on(from);
    let last = to.map_or(first, on);
    let over = |one: &Rectangle| {
        first.0.min(last.0) < one.x + one.width
            && first.0.max(last.0) >= one.x
            && first.1.min(last.1) < one.y + one.height
            && first.1.max(last.1) >= one.y
    };
    if layout
        .menu_bar
        .as_ref()
        .is_some_and(|bar| bar.height > 0.0 && over(bar))
    {
        return Some("That point is on the menu bar, which stays the person’s: Althar’s menu and the system’s are there. Use the app’s window as target, or its keyboard shortcuts.".into());
    }
    layout.ours.iter().any(over).then(|| "That point is on Althar’s own window, which stays the person’s. Pick a point outside it, or use the app’s window as target.".into())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ID: &str = "12345678-1234-1234-1234-123456789abc";
    const FRAME: Option<Frame> = Some(Frame {
        width: 600.0,
        height: 400.0,
    });

    const fn at(x: f64, y: f64, width: f64, height: f64) -> Rectangle {
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    fn call(mut said: Value) -> Call {
        said["target"] = json!("desktop");
        said["observation"] = json!(ID);
        Call::of(&said).unwrap()
    }
    fn click(x: u16, y: u16) -> Call {
        call(json!({ "op": "click", "at": { "x": x, "y": y } }))
    }
    fn key(keys: &[&str]) -> Call {
        call(json!({ "op": "key", "keys": keys }))
    }
    fn layout(in_front: bool, bar: bool) -> Layout {
        Layout {
            display: at(-1200.0, 50.0, 1200.0, 800.0),
            ours: vec![at(-1000.0, 100.0, 250.0, 200.0)],
            in_front,
            menu_bar: bar.then(|| at(-1200.0, 50.0, 1200.0, 24.0)),
        }
    }
    fn says(call: &Call, frame: Option<Frame>, layout: &Layout, part: Option<&str>) {
        let problem = input_problem(call, frame, layout);
        match part {
            None => assert_eq!(problem, None, "{call:?}"),
            Some(part) => assert!(
                problem.as_deref().is_some_and(|said| said.contains(part)),
                "{call:?}: {problem:?}"
            ),
        }
    }

    #[test]
    fn a_pixel_of_the_screenshot_is_a_point_of_the_display_and_none_is_althars() {
        let behind = layout(false, false);
        says(
            &click(125, 80),
            FRAME,
            &behind,
            Some("on Althar’s own window"),
        );
        says(&click(465, 180), FRAME, &behind, None);
        says(
            &click(465, 180),
            None,
            &behind,
            Some("Observe \"desktop\" first"),
        );
        let drag =
            json!({ "op": "drag", "from": { "x": 30, "y": 70 }, "to": { "x": 450, "y": 70 } });
        says(&call(drag), FRAME, &behind, Some("on Althar’s own window"));
    }

    #[test]
    fn keys_wait_while_althar_is_in_front_but_for_the_systems_own() {
        let front = layout(true, false);
        says(&click(300, 395), FRAME, &front, None);
        for chord in [&["cmd", "space"][..], &["Command+Space"], &["cmd", "tab"]] {
            says(&key(chord), FRAME, &front, None);
        }
        let typed = call(json!({ "op": "type", "text": "Akiflow" }));
        for held in [&key(&["return"]), &key(&["cmd", "w"]), &typed] {
            says(held, FRAME, &front, Some("Bring the app forward first"));
        }
        let behind = layout(false, false);
        says(&key(&["return"]), FRAME, &behind, None);
        says(&typed, FRAME, &behind, None);
    }

    #[test]
    fn the_menu_bar_is_the_persons() {
        let bar = layout(false, true);
        says(&click(20, 5), FRAME, &bar, Some("on the menu bar"));
        says(&click(580, 5), FRAME, &bar, Some("on the menu bar"));
        says(&click(580, 20), FRAME, &bar, None);
        let drag =
            json!({ "op": "drag", "from": { "x": 500, "y": 200 }, "to": { "x": 500, "y": 2 } });
        says(&call(drag), FRAME, &bar, Some("on the menu bar"));
    }

    #[test]
    fn keys_are_read_as_a_lead_gives_them() {
        let chord = |keys: &[&str]| {
            key_chord(&keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>())
                .map(|(held, key)| format!("{}|{key}", held.join("+")))
        };
        assert_eq!(chord(&["Enter"]).as_deref(), Some("|return"));
        assert_eq!(chord(&["Command+Space"]).as_deref(), Some("cmd|space"));
        assert_eq!(
            chord(&["cmd", "shift", "Tab"]).as_deref(),
            Some("cmd+shift|tab")
        );
        assert_eq!(chord(&["alt", "esc"]).as_deref(), Some("option|escape"));
        assert_eq!(chord(&["a", "b"]), None);
        assert_eq!(chord(&["cmd"]), None);
    }
}
