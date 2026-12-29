//! What a `SKILL.md` says about itself, before it is checked.

use althar_kit::js::{trim, trim_end};

use super::yaml::{self, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct Frontmatter {
    /// The YAML block's fields, as JavaScript would go through them.
    pub data: Vec<(String, Value)>,
    pub body: String,
}

impl Frontmatter {
    pub fn get(&self, key: &str) -> Option<&Value> {
        let found = self.data.iter().find(|(name, _)| name == key);
        found.map(|(_, value)| value)
    }

    /// A field that is text.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Value::text)
    }
}

/// The YAML block between the leading `---` lines, and the Markdown after it; none when there is none or it is not a
/// mapping.
pub fn parse_frontmatter(text: &str) -> Option<Frontmatter> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let text = text.replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let opening = trim_end(lines.first()?);
    if trim(opening) != "---" {
        return None;
    }
    // A more deeply indented rule can be part of a multiline YAML value.
    let end = 1 + lines
        .iter()
        .skip(1)
        .position(|line| trim_end(line) == opening)?;
    let Value::Map(data) = yaml::load(&lines.get(1..end)?.join("\n"))? else {
        return None;
    };
    Some(Frontmatter {
        data: std::rc::Rc::unwrap_or_clone(data),
        body: lines.get(end + 1..)?.join("\n"),
    })
}
