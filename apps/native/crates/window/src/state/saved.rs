//! What the window keeps of its own by key, as the renderer kept it in `localStorage` (`althar.tabs`, `althar.drafts`,
//! `althar.lanes`, …): each value the same text under the same key, so what Electron's profile held moves across as it
//! is (`state::electron`), and a module reads its key as the renderer's did. `sessionStorage`'s keys are a `Saved` of
//! their own that is never written to disk ([`Saved::in_memory`]).
//!
//! Reads come from memory; a change is said at once to whoever listens (another window of the app, as the renderer's
//! `storage` event), and written to disk behind it, never on the thread that answers the person.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Where what is kept goes once it changes: given every key and value as they stand. The app's writes the file on a
/// thread of its own; none keeps it only in memory.
pub type Writer = Rc<dyn Fn(&BTreeMap<String, String>)>;

type Listener = Rc<dyn Fn(&str)>;

struct Inner {
    values: RefCell<BTreeMap<String, String>>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: RefCell<u64>,
    writer: Option<Writer>,
    /// What is made once over it, by its type ([`Saved::once`]).
    made: RefCell<BTreeMap<TypeId, Rc<dyn Any>>>,
    /// What each workspace elsewhere's window keeps of its own, by the workspace's identity ([`Saved::of_workspace`]).
    workspaces: RefCell<BTreeMap<String, Saved>>,
}

/// What a workspace elsewhere's keys begin with here: kept in the same file, and never read as this computer's.
fn of_workspace(workspace_id: &str) -> String {
    format!("{workspace_id}/")
}

/// What the window keeps by key. Clones are the same.
#[derive(Clone)]
pub struct Saved {
    inner: Rc<Inner>,
}

impl Saved {
    /// Kept only while the app runs: a test's, or `sessionStorage`'s.
    pub fn in_memory() -> Saved {
        Saved::with(BTreeMap::new(), None)
    }

    /// Kept as `values` hold it to begin with, each change given to `writer`.
    pub fn with(values: BTreeMap<String, String>, writer: Option<Writer>) -> Saved {
        Saved {
            inner: Rc::new(Inner {
                values: RefCell::new(values),
                listeners: RefCell::new(Vec::new()),
                next: RefCell::new(0),
                writer,
                made: RefCell::default(),
                workspaces: RefCell::default(),
            }),
        }
    }

    /// What the window on a workspace elsewhere keeps, apart from this computer's and every other's, as Electron gave
    /// each workspace's window a storage of its own. Asked for again, the same.
    pub fn of_workspace(&self, workspace_id: &str) -> Saved {
        if let Some(known) = self.inner.workspaces.borrow().get(workspace_id) {
            return known.clone();
        }
        let prefix = of_workspace(workspace_id);
        let values = (self.inner.values.borrow().iter())
            .filter_map(|(key, value)| Some((key.strip_prefix(&prefix)?.to_owned(), value.clone())))
            .collect();
        let all = Rc::downgrade(&self.inner);
        let writer: Writer = Rc::new(move |values| {
            let Some(all) = all.upgrade() else { return };
            {
                let mut kept = all.values.borrow_mut();
                kept.retain(|key, _| !key.starts_with(&prefix));
                kept.extend(
                    (values.iter()).map(|(key, value)| (format!("{prefix}{key}"), value.clone())),
                );
            }
            if let Some(writer) = &all.writer {
                writer(&all.values.borrow());
            }
        });
        let saved = Saved::with(values, Some(writer));
        (self.inner.workspaces.borrow_mut()).insert(workspace_id.to_owned(), saved.clone());
        saved
    }

    /// Each workspace elsewhere's kept apart so far.
    pub fn workspaces(&self) -> Vec<Saved> {
        self.inner.workspaces.borrow().values().cloned().collect()
    }

    /// The one `T` over what is kept here, `make` making it the first time it is asked for: the renderer's
    /// module-level state, the same for every screen, kept as long as the app is.
    pub fn once<T: Clone + 'static>(&self, make: impl FnOnce() -> T) -> T {
        let of = TypeId::of::<T>();
        let known = self.inner.made.borrow().get(&of).cloned();
        if let Some(known) = known.and_then(|known| known.downcast_ref::<T>().cloned()) {
            return known;
        }
        let made = make();
        self.inner
            .made
            .borrow_mut()
            .insert(of, Rc::new(made.clone()));
        made
    }

    /// The text kept under `key` (`getItem`).
    pub fn get(&self, key: &str) -> Option<String> {
        self.inner.values.borrow().get(key).cloned()
    }

    /// What is kept under `key`, read as JSON; none where nothing is, or it doesn't read (as the renderer's readers
    /// fall back on what they start with).
    pub fn get_json<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let text = self.get(key)?;
        serde_json::from_str(&text).ok()
    }

    /// Keeps `value` under `key` (`setItem`): said to whoever listens, and written behind.
    pub fn set(&self, key: &str, value: impl Into<String>) {
        let value = value.into();
        let changed = self
            .inner
            .values
            .borrow_mut()
            .insert(key.to_owned(), value.clone())
            .as_ref()
            != Some(&value);
        if changed {
            self.changed(key);
        }
    }

    /// Keeps `value` under `key` as JSON.
    pub fn set_json<T: Serialize + ?Sized>(&self, key: &str, value: &T) {
        if let Ok(text) = serde_json::to_string(value) {
            self.set(key, text);
        }
    }

    /// Forgets what is kept under `key` (`removeItem`).
    pub fn remove(&self, key: &str) {
        let removed = self.inner.values.borrow_mut().remove(key).is_some();
        if removed {
            self.changed(key);
        }
    }

    /// Every key kept, in order.
    pub fn keys(&self) -> Vec<String> {
        self.inner.values.borrow().keys().cloned().collect()
    }

    /// Every key kept that begins with `prefix` (`althar.drafts.comments:`).
    pub fn keys_from(&self, prefix: &str) -> Vec<String> {
        self.inner
            .values
            .borrow()
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect()
    }

    /// Everything kept, as it stands.
    pub fn all(&self) -> BTreeMap<String, String> {
        self.inner.values.borrow().clone()
    }

    /// Hears each key that changes, after it changed, until the id given is let go.
    pub fn listen(&self, listener: impl Fn(&str) + 'static) -> u64 {
        let mut next = self.inner.next.borrow_mut();
        *next += 1;
        self.inner
            .listeners
            .borrow_mut()
            .push((*next, Rc::new(listener)));
        *next
    }

    pub fn unlisten(&self, id: u64) {
        self.inner
            .listeners
            .borrow_mut()
            .retain(|(one, _)| *one != id);
    }

    fn changed(&self, key: &str) {
        if let Some(writer) = &self.inner.writer {
            writer(&self.inner.values.borrow());
        }
        let listeners: Vec<Listener> = self
            .inner
            .listeners
            .borrow()
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn keeps_a_workspace_elsewheres_apart_and_with_the_rest() {
        let written: Rc<RefCell<BTreeMap<String, String>>> = Rc::default();
        let writes = written.clone();
        let saved = Saved::with(
            BTreeMap::from([("home_1/althar.tabs".to_owned(), "theirs".to_owned())]),
            Some(Rc::new(move |values| *writes.borrow_mut() = values.clone())),
        );
        saved.set("althar.tabs", "ours");
        let away = saved.of_workspace("home_1");
        assert_eq!(away.get("althar.tabs").as_deref(), Some("theirs"));
        away.set("althar.lanes", "wide");
        away.remove("althar.tabs");
        assert_eq!(saved.get("althar.tabs").as_deref(), Some("ours"));
        assert_eq!(saved.get("althar.lanes"), None);
        assert_eq!(saved.of_workspace("home_2").keys(), Vec::<String>::new());
        // The same one each time it is asked for, and in the one file.
        assert_eq!(
            saved.of_workspace("home_1").get("althar.lanes").as_deref(),
            Some("wide")
        );
        assert_eq!(
            written.borrow().clone(),
            BTreeMap::from([
                ("althar.tabs".to_owned(), "ours".to_owned()),
                ("home_1/althar.lanes".to_owned(), "wide".to_owned()),
            ])
        );
    }

    #[test]
    fn keeps_text_by_key_and_says_what_changed() {
        let saved = Saved::in_memory();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hearing = heard.clone();
        saved.listen(move |key| hearing.borrow_mut().push(key.to_owned()));
        saved.set_json("althar.lanes", &["settled"]);
        saved.set("althar.lanes", r#"["settled"]"#);
        assert_eq!(
            saved.get_json::<Vec<String>>("althar.lanes"),
            Some(vec!["settled".into()])
        );
        saved.set("althar.drafts.comments:t1", "[]");
        assert_eq!(
            saved.keys_from("althar.drafts.comments:"),
            ["althar.drafts.comments:t1"]
        );
        saved.remove("althar.lanes");
        saved.remove("althar.lanes");
        assert_eq!(saved.get("althar.lanes"), None);
        assert_eq!(
            *heard.borrow(),
            ["althar.lanes", "althar.drafts.comments:t1", "althar.lanes"],
            "the same value again changes nothing"
        );
    }

    #[test]
    fn gives_each_change_to_its_writer() {
        let writes = Rc::new(Cell::new(0));
        let counting = writes.clone();
        let saved = Saved::with(
            BTreeMap::new(),
            Some(Rc::new(move |_| counting.set(counting.get() + 1))),
        );
        saved.set("althar.tabs", "[]");
        saved.set("althar.tabs", "[]");
        assert_eq!(writes.get(), 1);
        assert_eq!(saved.get_json::<serde_json::Value>("nothing"), None);
    }
}
