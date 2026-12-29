//! Frontmatter, as Claude Code reads it.

use althar_kit::js::{self, patterns};
use althar_skills::skill::{Frontmatter, parse_frontmatter};
use serde_json::Value;

/// A file's frontmatter: none, one that can't be read, or what it says.
#[derive(Clone, Debug)]
pub enum Front {
    None,
    Unreadable,
    Read(Option<Frontmatter>),
}

patterns! {
    PAIR = new(r"^([A-Za-z0-9_-]+):[ \t]+(\S.*)$");
    OPENS = new(r"^\uFEFF?---[ \t]*\r?\n");
}

impl Front {
    /// What it says under a key, where that is text; empty where it says nothing.
    pub fn said(&self, key: &str) -> &str {
        match self {
            Self::Read(Some(front)) => js::trim(front.text(key).unwrap_or_default()),
            _ => "",
        }
    }
}

/// A file's frontmatter, read as Claude Code 2.1.326 reads it: as YAML, and where that fails, again with each top-level
/// value taken as it is written (`description: [x` is the words `[x`). What still can't be read is unreadable; a file that
/// doesn't open with `---`, or never closes it, has none.
pub fn front_of(text: &str) -> Front {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let text = text.replace("\r\n", "\n");
    let mut lines = text.split('\n');
    if lines.next().map(js::trim) != Some("---") {
        return Front::None;
    }
    let lines: Vec<&str> = lines.collect();
    let Some(end) = lines.iter().position(|line| js::trim(line) == "---") else {
        return Front::None;
    };
    let inside = lines.get(..end).unwrap_or_default();
    if inside.iter().all(|line| {
        let line = js::trim(line);
        line.is_empty() || line.starts_with('#')
    }) {
        return Front::Read(None);
    }
    if let Some(strict) = parse_frontmatter(&text) {
        return Front::Read(Some(strict));
    }
    let quoted = inside.iter().map(|line| {
        let Some([_, Some(key), Some(value)]) = PAIR.exec::<3>(line) else {
            return (*line).to_owned();
        };
        let value = js::trim(value);
        if value.starts_with(['"', '\'']) {
            return (*line).to_owned();
        }
        let value = althar_agents::json::stringify(&Value::from(value));
        format!("{key}: {value}")
    });
    let quoted: Vec<String> = quoted.collect();
    match parse_frontmatter(&format!("---\n{}\n---", quoted.join("\n"))) {
        Some(lenient) => Front::Read(Some(lenient)),
        None => Front::Unreadable,
    }
}

/// The frontmatter of a file read only as far as its head: nothing where the head opens it but doesn't close it, as a file
/// longer than that may, so nothing is said of it.
pub(super) fn head_front(text: &str, cut: bool) -> Option<Front> {
    let front = front_of(text);
    let unclosed = cut && matches!(front, Front::None) && OPENS.test(text);
    (!unclosed).then_some(front)
}

/// Why an agent or a skill file wouldn't load where its agent wants a name and a description: none where it would.
pub(super) fn definition_problem(front: &Front, agent: &str) -> Option<String> {
    let why = match front {
        Front::None => "It has no frontmatter",
        Front::Unreadable => "Its frontmatter can’t be read",
        Front::Read(_) if front.said("name").is_empty() => "Its frontmatter gives no name",
        Front::Read(_) if front.said("description").is_empty() => {
            "Its frontmatter gives no description"
        }
        Front::Read(_) => return None,
    };
    Some(format!("{why}, so {agent} leaves it out."))
}
