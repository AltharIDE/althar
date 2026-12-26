//! user-event's keys as a play writes them (`{Enter}`, `{Shift>}`…`{/Shift}`, `[KeyA]`, `{{` for a brace), read
//! as keys a person presses: each `{Key}` pressed and let go, `{Key>}` held until `{/Key}` (or the play's end),
//! `{Key>3}` pressed three times and held, `{Key>3/}` pressed three times and let go, and any other character typed.

use anyhow::{Result, bail};

/// One thing done on the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A key pressed and let go, by GPUI's name (`enter`, `up`, `a`).
    Press(String),
    /// A key held down, or let go.
    Down(String),
    Up(String),
    /// A character typed.
    Char(char),
}

/// The modifier a key is, by GPUI's name: `shift`, `control`, `alt`, `platform`.
pub fn modifier(key: &str) -> Option<&'static str> {
    Some(match key {
        "shift" => "shift",
        "control" => "control",
        "alt" => "alt",
        "platform" => "platform",
        _ => return None,
    })
}

/// A key's name as GPUI's keystrokes name it, from the DOM's (`ArrowDown`, `Enter`, `a`) or a code (`KeyA`).
pub fn named(key: &str) -> Result<String> {
    let name = match key {
        "Enter" | "NumpadEnter" => "enter",
        "Escape" | "Esc" => "escape",
        "Tab" => "tab",
        "Backspace" => "backspace",
        "Delete" => "delete",
        "ArrowUp" => "up",
        "ArrowDown" => "down",
        "ArrowLeft" => "left",
        "ArrowRight" => "right",
        "Home" => "home",
        "End" => "end",
        "PageUp" => "pageup",
        "PageDown" => "pagedown",
        "Insert" => "insert",
        " " | "Space" => "space",
        "Shift" | "ShiftLeft" | "ShiftRight" => "shift",
        "Control" | "ControlLeft" | "ControlRight" => "control",
        "Alt" | "AltLeft" | "AltRight" => "alt",
        "Meta" | "MetaLeft" | "MetaRight" | "OS" => "platform",
        _ => {
            if let Some(letter) = key.strip_prefix("Key").filter(|rest| rest.len() == 1) {
                return Ok(letter.to_lowercase());
            }
            if let Some(digit) = key.strip_prefix("Digit").filter(|rest| rest.len() == 1) {
                return Ok(digit.to_owned());
            }
            if let Some(number) = key.strip_prefix('F')
                && number
                    .parse::<u8>()
                    .is_ok_and(|number| (1..=24).contains(&number))
            {
                return Ok(key.to_lowercase());
            }
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(one), None) => return Ok(one.to_lowercase().collect()),
                _ => bail!("a key GPUI has no name for: {key}"),
            }
        }
    };
    Ok(name.to_owned())
}

/// Reads keys as user-event does.
pub fn parse(text: &str) -> Result<Vec<Key>> {
    let mut keys = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((at, char)) = chars.next() {
        let close = match char {
            '{' => '}',
            '[' => ']',
            _ => {
                keys.push(match char {
                    // A line break typed is Enter, as user-event types it.
                    '\n' => Key::Press("enter".into()),
                    char => Key::Char(char),
                });
                continue;
            }
        };
        if chars.peek().is_some_and(|(_, next)| *next == char) {
            chars.next();
            keys.push(Key::Char(char));
            continue;
        }
        let Some(end) = text[at + 1..].find(close).map(|end| at + 1 + end) else {
            bail!("keys with an open {char}: {text}");
        };
        let said = &text[at + 1..end];
        while chars.peek().is_some_and(|(next, _)| *next <= end) {
            chars.next();
        }
        if let Some(released) = said.strip_prefix('/') {
            keys.push(Key::Up(named(released)?));
            continue;
        }
        match said.split_once('>') {
            Some((key, rest)) => {
                let key = named(key)?;
                let (times, release) = match rest.strip_suffix('/') {
                    Some(times) => (times, true),
                    None => (rest, false),
                };
                let times = match times {
                    "" => 1,
                    times => times.parse::<usize>()?,
                };
                for _ in 0..times {
                    keys.push(Key::Down(key.clone()));
                }
                if release {
                    keys.push(Key::Up(key));
                }
            }
            None => keys.push(Key::Press(named(said)?)),
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::{Key, parse};

    #[test]
    fn reads_user_event_keys() {
        assert_eq!(
            parse("ab{Enter}").unwrap(),
            [Key::Char('a'), Key::Char('b'), Key::Press("enter".into())]
        );
        assert_eq!(
            parse("{Shift>}{Tab}{/Shift}").unwrap(),
            [
                Key::Down("shift".into()),
                Key::Press("tab".into()),
                Key::Up("shift".into())
            ]
        );
        assert_eq!(
            parse("{{x[[").unwrap(),
            [Key::Char('{'), Key::Char('x'), Key::Char('[')]
        );
        assert_eq!(
            parse("{ArrowDown>2/}[KeyA] ").unwrap(),
            [
                Key::Down("down".into()),
                Key::Down("down".into()),
                Key::Up("down".into()),
                Key::Press("a".into()),
                Key::Char(' ')
            ]
        );
        assert!(parse("{Enter").is_err());
    }
}
