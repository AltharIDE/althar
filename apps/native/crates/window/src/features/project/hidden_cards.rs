//! The projects whose first-connections card was put away, as the window's storage keeps them. Storage that can't be read
//! keeps none.

use std::cell::RefCell;

use serde_json::Value;

use crate::state::Saved;

const STORED: &str = "althar.firstConnections";

#[derive(Default)]
struct Last {
    raw: Option<String>,
    hidden: Vec<String>,
}

/// The cards put away, as the window last read them. The caller owns it, one for the window.
#[derive(Default)]
pub struct HiddenCards {
    last: RefCell<Last>,
}

impl HiddenCards {
    pub fn new() -> HiddenCards {
        HiddenCards::default()
    }

    /// The projects whose card is put away.
    pub fn read_hidden(&self, saved: &Saved) -> Vec<String> {
        let raw = saved.get(STORED);
        {
            let last = self.last.borrow();
            if raw == last.raw {
                return last.hidden.clone();
            }
        }
        let hidden = match raw
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        {
            Some(Value::Array(parsed)) => parsed
                .into_iter()
                .filter_map(|id| match id {
                    Value::String(id) => Some(id),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        *self.last.borrow_mut() = Last {
            raw,
            hidden: hidden.clone(),
        };
        hidden
    }

    /// Puts a project's card away.
    pub fn hide_card(&self, saved: &Saved, project_id: &str) {
        let mut hidden = self.read_hidden(saved);
        if !hidden.iter().any(|id| id == project_id) {
            hidden.push(project_id.to_owned());
        }
        let raw = serde_json::to_string(&hidden).ok();
        if let Some(raw) = &raw {
            saved.set(STORED, raw.clone());
        }
        *self.last.borrow_mut() = Last { raw, hidden };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_cards_put_away_once_each_as_the_window_stores_them() {
        let saved = Saved::in_memory();
        let cards = HiddenCards::new();
        assert!(cards.read_hidden(&saved).is_empty());
        cards.hide_card(&saved, "p1");
        cards.hide_card(&saved, "p2");
        cards.hide_card(&saved, "p1");
        assert_eq!(cards.read_hidden(&saved), vec!["p1", "p2"]);
        assert_eq!(saved.get(STORED).as_deref(), Some(r#"["p1","p2"]"#));
    }

    #[test]
    fn reads_what_the_renderer_kept_and_none_of_what_isnt_a_list_of_text() {
        let saved = Saved::in_memory();
        let cards = HiddenCards::new();
        saved.set(STORED, r#"["a", 3, "b"]"#);
        assert_eq!(cards.read_hidden(&saved), vec!["a", "b"]);
        saved.set(STORED, "{not json");
        assert!(cards.read_hidden(&saved).is_empty());
        saved.set(STORED, r#"["c"]"#);
        assert_eq!(cards.read_hidden(&saved), vec!["c"]);
    }
}
