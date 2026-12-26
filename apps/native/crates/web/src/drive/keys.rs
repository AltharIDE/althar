//! Keys as the page's input pipeline takes them: a key or a chord (`Enter`, `Shift+Tab`, `ControlOrMeta+K`,
//! `Control++`) as the strokes pressed in order, and the DevTools Protocol's key events for them. Ports the "Keys"
//! part of `apps/desktop/src/main/browser/drive.ts`.

use serde_json::{Map, Value, json};

use crate::picked::{cut, units};

/// Chrome DevTools Protocol's modifier bits.
pub mod modifier {
    pub const ALT: u32 = 1;
    pub const CONTROL: u32 = 2;
    pub const META: u32 = 4;
    pub const SHIFT: u32 = 8;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyStroke {
    pub key: String,
    pub code: String,
    pub key_code: u32,
    /// The character it types, or `""` for a key that types none.
    pub text: String,
    /// The modifier bit it is, or 0.
    pub modifier: u32,
    /// 1 for a left-hand modifier.
    pub location: u32,
}

fn named(key: &str, code: &str, key_code: u32, text: &str) -> KeyStroke {
    KeyStroke {
        key: key.into(),
        code: code.into(),
        key_code,
        text: text.into(),
        modifier: 0,
        location: 0,
    }
}

fn named_key(lower: &str) -> Option<KeyStroke> {
    let (key, code, key_code, text) = match lower {
        "enter" | "return" => ("Enter", "Enter", 13, "\r"),
        "tab" => ("Tab", "Tab", 9, ""),
        "escape" | "esc" => ("Escape", "Escape", 27, ""),
        "backspace" => ("Backspace", "Backspace", 8, ""),
        "delete" | "del" => ("Delete", "Delete", 46, ""),
        "insert" => ("Insert", "Insert", 45, ""),
        "space" | "spacebar" => (" ", "Space", 32, " "),
        "arrowleft" | "left" => ("ArrowLeft", "ArrowLeft", 37, ""),
        "arrowup" | "up" => ("ArrowUp", "ArrowUp", 38, ""),
        "arrowright" | "right" => ("ArrowRight", "ArrowRight", 39, ""),
        "arrowdown" | "down" => ("ArrowDown", "ArrowDown", 40, ""),
        "home" => ("Home", "Home", 36, ""),
        "end" => ("End", "End", 35, ""),
        "pageup" => ("PageUp", "PageUp", 33, ""),
        "pagedown" => ("PageDown", "PageDown", 34, ""),
        _ => {
            let n: u32 = lower.strip_prefix('f')?.parse().ok()?;
            if !(1..=12).contains(&n) || lower.len() != 1 + n.to_string().len() {
                return None;
            }
            let name = format!("F{n}");
            return Some(named(&name, &name, 111 + n, ""));
        }
    };
    Some(named(key, code, key_code, text))
}

fn modifier_key(key: &str, code: &str, key_code: u32, modifier: u32) -> KeyStroke {
    KeyStroke {
        key: key.into(),
        code: code.into(),
        key_code,
        text: String::new(),
        modifier,
        location: 1,
    }
}

/// What a modifier's name stands for: a key, or the system's own shortcut key.
enum Modifier {
    Stroke(KeyStroke),
    ControlOrMeta,
}

fn modifier_of(lower: &str) -> Option<Modifier> {
    Some(Modifier::Stroke(match lower {
        "control" | "ctrl" => modifier_key("Control", "ControlLeft", 17, modifier::CONTROL),
        "shift" => modifier_key("Shift", "ShiftLeft", 16, modifier::SHIFT),
        "alt" | "option" => modifier_key("Alt", "AltLeft", 18, modifier::ALT),
        "meta" | "cmd" | "command" | "super" => {
            modifier_key("Meta", "MetaLeft", 91, modifier::META)
        }
        "controlormeta" | "commandorcontrol" | "cmdorctrl" => return Some(Modifier::ControlOrMeta),
        _ => return None,
    }))
}

fn stroke_of(modifier: Modifier, mac: bool) -> KeyStroke {
    match modifier {
        Modifier::Stroke(stroke) => stroke,
        Modifier::ControlOrMeta => match modifier_of(if mac { "meta" } else { "control" }) {
            Some(Modifier::Stroke(stroke)) => stroke,
            _ => unreachable!("control and meta are keys"),
        },
    }
}

/// US layout's punctuation: the code and the key code the page reads.
fn punctuation(char: char) -> Option<(&'static str, u32)> {
    Some(match char {
        '-' => ("Minus", 189),
        '=' => ("Equal", 187),
        '[' => ("BracketLeft", 219),
        ']' => ("BracketRight", 221),
        '\\' => ("Backslash", 220),
        ';' => ("Semicolon", 186),
        '\'' => ("Quote", 222),
        ',' => ("Comma", 188),
        '.' => ("Period", 190),
        '/' => ("Slash", 191),
        '`' => ("Backquote", 192),
        _ => return None,
    })
}

/// A character's key: shifted when Shift is in the chord, as written when it stands alone, lower case in a shortcut
/// (`Control+A` presses `a`).
fn character_stroke(char: char, shift: bool, chorded: bool) -> KeyStroke {
    let letter = char.is_ascii_alphabetic();
    let key = if letter && shift {
        char.to_ascii_uppercase().to_string()
    } else if letter && chorded {
        char.to_ascii_lowercase().to_string()
    } else {
        char.to_string()
    };
    let stroke = |code: String, key_code: u32| KeyStroke {
        key: key.clone(),
        code,
        key_code,
        text: key.clone(),
        modifier: 0,
        location: 0,
    };
    if letter {
        return stroke(
            format!("Key{}", char.to_ascii_uppercase()),
            char.to_ascii_uppercase() as u32,
        );
    }
    if char.is_ascii_digit() {
        return stroke(format!("Digit{char}"), char as u32);
    }
    if let Some((code, key_code)) = punctuation(char) {
        return stroke(code.to_string(), key_code);
    }
    stroke(String::new(), 0)
}

/// A key or a chord as the keys pressed in order, or why it isn't one.
pub type Chord = Result<Vec<KeyStroke>, String>;

fn unknown_key(key: &str) -> Chord {
    Err(format!(
        "“{}” isn’t a key I know. Use a name such as Enter, Tab, Escape, ArrowDown, PageDown or F5, a single character, or a chord such as Control+A (ControlOrMeta for the system’s own shortcut key).",
        cut(key, 40)
    ))
}

/// A key or a chord (`Enter`, `Shift+Tab`, `ControlOrMeta+K`, `Control++`) as the keys pressed in order, modifiers first.
pub fn chord_of(key: &str, mac: bool) -> Chord {
    let text = key.trim();
    if text.is_empty() || units(text) > 64 {
        return unknown_key(key);
    }
    let mut head = "";
    let mut main = text;
    if text.ends_with('+') && text.len() > 1 {
        main = "+";
        head = &text[..text.len() - 1];
        if head.ends_with('+') {
            head = &head[..head.len() - 1];
        }
    } else if text.contains('+') && text != "+" {
        let at = text.rfind('+').unwrap_or(0);
        head = &text[..at];
        main = &text[at + 1..];
    }
    let mut strokes: Vec<KeyStroke> = Vec::new();
    let mut shift = false;
    if !head.is_empty() {
        for part in head.split('+') {
            let Some(modifier) = modifier_of(&part.trim().to_lowercase()) else {
                return unknown_key(key);
            };
            let stroke = stroke_of(modifier, mac);
            if stroke.modifier == modifier::SHIFT {
                shift = true;
            }
            if strokes.iter().any(|one| one.modifier == stroke.modifier) {
                return unknown_key(key);
            }
            strokes.push(stroke);
        }
    }
    let lower = main.to_lowercase();
    if let Some(modifier) = modifier_of(&lower) {
        let stroke = stroke_of(modifier, mac);
        if strokes.iter().any(|one| one.modifier == stroke.modifier) {
            return unknown_key(key);
        }
        strokes.push(stroke);
        return Ok(strokes);
    }
    let stroke = match named_key(&lower) {
        Some(stroke) => stroke,
        None => {
            let mut chars = main.chars();
            match (chars.next(), chars.next()) {
                (Some(char), None) => character_stroke(char, shift, !head.is_empty()),
                _ => return unknown_key(key),
            }
        }
    };
    strokes.push(stroke);
    Ok(strokes)
}

/// What a Mac does for an editing shortcut, which its keyboard layer says to the page and a synthesized key doesn't.
fn mac_command(key: &str) -> Option<&'static str> {
    Some(match key {
        "a" => "selectAll",
        "c" => "copy",
        "v" => "paste",
        "x" => "cut",
        "z" => "undo",
        "y" => "redo",
        _ => return None,
    })
}

/// The DevTools Protocol's key events for a chord: each key down in order, then each up in reverse.
pub fn key_events(strokes: &[KeyStroke], mac: bool) -> Vec<Value> {
    let mut events = Vec::new();
    let mut held = 0u32;
    for stroke in strokes {
        held |= stroke.modifier;
        let types = stroke.modifier == 0
            && held & (modifier::ALT | modifier::CONTROL | modifier::META) == 0
            && !stroke.text.is_empty();
        let command = if mac
            && stroke.modifier == 0
            && held & modifier::META != 0
            && held & modifier::CONTROL == 0
        {
            mac_command(&stroke.key.to_lowercase())
        } else {
            None
        };
        let mut event = Map::new();
        event.insert(
            "type".into(),
            json!(if types { "keyDown" } else { "rawKeyDown" }),
        );
        event.insert("modifiers".into(), json!(held));
        event.insert("key".into(), json!(stroke.key));
        event.insert("code".into(), json!(stroke.code));
        event.insert("windowsVirtualKeyCode".into(), json!(stroke.key_code));
        event.insert("nativeVirtualKeyCode".into(), json!(stroke.key_code));
        if types {
            event.insert("text".into(), json!(stroke.text));
            event.insert("unmodifiedText".into(), json!(stroke.text));
        }
        if stroke.location != 0 {
            event.insert("location".into(), json!(stroke.location));
        }
        if let Some(command) = command {
            event.insert("commands".into(), json!([command]));
        }
        events.push(Value::Object(event));
    }
    for stroke in strokes.iter().rev() {
        let mut event = Map::new();
        event.insert("type".into(), json!("keyUp"));
        event.insert("modifiers".into(), json!(held));
        event.insert("key".into(), json!(stroke.key));
        event.insert("code".into(), json!(stroke.code));
        event.insert("windowsVirtualKeyCode".into(), json!(stroke.key_code));
        event.insert("nativeVirtualKeyCode".into(), json!(stroke.key_code));
        if stroke.location != 0 {
            event.insert("location".into(), json!(stroke.location));
        }
        events.push(Value::Object(event));
        held &= !stroke.modifier;
    }
    events
}

/// How many `keydown` events the page sees from a chord: one for each key in it.
pub fn keydowns(strokes: &[KeyStroke]) -> usize {
    strokes.len()
}
