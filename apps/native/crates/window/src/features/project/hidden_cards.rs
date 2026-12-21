//! The projects whose first-connections card was put away, as the window's storage keeps them: a store of its own, apart
//! from the card's view, so what reads or resets it (each test, as it starts) loads none of the view. Storage that can't
//! be read keeps none.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde_json::Value;

use crate::state::Saved;

type Listener = Rc<dyn Fn()>;

const STORED: &str = "althar.firstConnections";

#[derive(Default)]
struct Last {
    raw: Option<String>,
    hidden: Vec<String>,
}

/// The cards put away, as the window last read them, and who listens for a change. The caller owns it, one for the window.
#[derive(Default)]
pub struct HiddenCards {
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: Cell<u64>,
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
        let listeners: Vec<Rc<dyn Fn()>> = self
            .listeners
            .borrow()
            .iter()
            .map(|(_, listener)| Rc::clone(listener))
            .collect();
        for listener in listeners {
            listener();
        }
    }

    /// Hears the cards put away change, until the id given is let go.
    pub fn subscribe_hidden(&self, listener: impl Fn() + 'static) -> u64 {
        self.next.set(self.next.get() + 1);
        self.listeners
            .borrow_mut()
            .push((self.next.get(), Rc::new(listener)));
        self.next.get()
    }

    pub fn unsubscribe_hidden(&self, id: u64) {
        self.listeners.borrow_mut().retain(|(one, _)| *one != id);
    }

    /// Forgets the cards put away, as each test starts.
    pub fn forget_hidden_cards(&self) {
        *self.last.borrow_mut() = Last::default();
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
        let heard = Rc::new(Cell::new(0));
        let count = Rc::clone(&heard);
        let id = cards.subscribe_hidden(move || count.set(count.get() + 1));
        cards.hide_card(&saved, "p1");
        cards.hide_card(&saved, "p2");
        cards.hide_card(&saved, "p1");
        assert_eq!(cards.read_hidden(&saved), vec!["p1", "p2"]);
        assert_eq!(saved.get(STORED).as_deref(), Some(r#"["p1","p2"]"#));
        assert_eq!(heard.get(), 3);
        cards.unsubscribe_hidden(id);
        cards.hide_card(&saved, "p3");
        assert_eq!(heard.get(), 3);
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
        cards.forget_hidden_cards();
        assert_eq!(cards.read_hidden(&saved), vec!["c"]);
    }
}
