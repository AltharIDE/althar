//! What the person has written in a composer and not sent yet (the renderer's `shared/composer/drafts.ts`), kept by the
//! thread it is for (the coordinator's, or a task's) rather than by the screen, so it is there again when they come back
//! to it: from the home, from another tab, or after their words were written down while they were away. The words are
//! kept in the window's storage too, so they outlive a restart (`althar.drafts`, one JSON object by key, and
//! `althar.drafts.dictated`, a list: both as the renderer wrote them, so drafts moved from Electron read back); the
//! images and files only as long as the window, since an image's bytes can be megabytes and a file's grant lasts the
//! launch. Sending clears it; a message Althar didn't take comes back to it.
//!
//! Beside it, what was taken off its composer (an image, a file, a comment), for Undo to put back where it was
//! ([`Drafts::history`]), and whether any of its words were dictated, even if the person edited them after.
//!
//! The window holds the words; storage is written behind them, not on each key: a moment after the person stops typing
//! ([`WRITE_AFTER`]), or a little later while they go on ([`WRITE_WITHIN`]), and at once as the window goes
//! ([`Drafts::write`]). Only the threads whose words changed are written, over what another window kept for the rest.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

use serde_json::{Map, Value};

use super::attachments::{Waiting, WaitingFile};
use super::history::History;
use crate::model::{Scope, Task};
use crate::state::Saved;

/// Where the words are kept across launches, by thread.
pub const STORED: &str = "althar.drafts";
/// Where the threads whose draft holds dictated words are kept, as a list.
pub const STORED_DICTATED: &str = "althar.drafts.dictated";

/// How long after the last change storage is written, in ms.
pub const WRITE_AFTER: u64 = 300;
/// How long the person typing on puts it off at most, in ms.
pub const WRITE_WITHIN: u64 = 2000;

/// A thread's draft.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub text: String,
    pub images: Vec<Waiting>,
    /// Files and folders added, after the images.
    pub files: Vec<WaitingFile>,
    /// Some of the words were dictated.
    pub dictated: bool,
}

/// The key of the coordinator's draft in a project, and of a task's, and the rest.
pub mod draft_key {
    pub fn coordinator(project_id: &str) -> String {
        format!("coordinator:{project_id}")
    }
    pub fn task(thread_id: &str) -> String {
        format!("thread:{thread_id}")
    }
    /// An artifact's own chat's, by the artifact (or, while it draws its first version, its chat's task): kept from
    /// before it starts.
    pub fn artifact(id: &str) -> String {
        format!("artifact:{id}")
    }
    /// What was dictated with no composer to say it to, until it is placed.
    pub const LOOSE: &str = "dictation:loose";
    /// What the person asks on the home, before it goes to a project's coordinator or starts a chat.
    pub const HOME: &str = "home:ask";
    /// A chat started from the home, by its task, while its thread is made.
    pub fn chat(task_id: &str) -> String {
        format!("chat:{task_id}")
    }
}

type Listener = Rc<dyn Fn()>;

struct Inner {
    saved: Saved,
    scope: Scope,
    drafts: RefCell<BTreeMap<String, Draft>>,
    /// The words kept in storage, read once.
    stored: RefCell<Option<BTreeMap<String, String>>>,
    /// Threads whose words changed since storage was last written, with their words now.
    unwritten: RefCell<BTreeMap<String, String>>,
    /// When the oldest of what isn't written yet changed.
    since: Cell<Option<u64>>,
    writing: RefCell<Option<Task>>,
    listeners: RefCell<BTreeMap<String, Vec<(u64, Listener)>>>,
    next_listener: Cell<u64>,
    histories: RefCell<BTreeMap<String, History>>,
    focusing: RefCell<BTreeMap<String, Option<usize>>>,
    images: Cell<u64>,
}

/// Every thread's draft the window holds. Clones are the same.
#[derive(Clone)]
pub struct Drafts {
    inner: Rc<Inner>,
}

/// A listener on one draft, until it is dropped.
pub struct Listening {
    inner: Weak<Inner>,
    key: String,
    id: u64,
}

impl Drop for Listening {
    fn drop(&mut self) {
        let Some(inner) = self.inner.upgrade() else {
            return;
        };
        let mut listeners = inner.listeners.borrow_mut();
        if let Some(set) = listeners.get_mut(&self.key) {
            set.retain(|(id, _)| *id != self.id);
            if set.is_empty() {
                listeners.remove(&self.key);
            }
        }
    }
}

impl Drafts {
    /// The window's drafts, over what it keeps: one for every screen, link and finder, so words put in a draft show in the
    /// composer already open on it. On a scope of its own, as no one screen's.
    pub fn of(saved: &Saved, scope: &Scope) -> Drafts {
        let scope = Scope::new(scope.runtime().clone(), || {});
        saved.once(|| Drafts::new(saved, &scope))
    }

    /// Drafts of their own over `saved`: another window's, for a test.
    pub fn new(saved: &Saved, scope: &Scope) -> Drafts {
        Drafts {
            inner: Rc::new(Inner {
                saved: saved.clone(),
                scope: scope.clone(),
                drafts: RefCell::default(),
                stored: RefCell::new(None),
                unwritten: RefCell::default(),
                since: Cell::new(None),
                writing: RefCell::new(None),
                listeners: RefCell::default(),
                next_listener: Cell::new(0),
                histories: RefCell::default(),
                focusing: RefCell::default(),
                images: Cell::new(0),
            }),
        }
    }

    fn read_stored(&self) -> BTreeMap<String, String> {
        if let Some(stored) = self.inner.stored.borrow().as_ref() {
            return stored.clone();
        }
        let kept = self
            .inner
            .saved
            .get_json::<Map<String, Value>>(STORED)
            .map(|all| {
                all.into_iter()
                    .filter_map(|(key, value)| match value {
                        Value::String(text) if !text.is_empty() => Some((key, text)),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        *self.inner.stored.borrow_mut() = Some(kept);
        self.read_stored()
    }

    /// Writes the threads whose words changed, over what another window kept for other threads (also as the window goes).
    pub fn write(&self) {
        self.inner.writing.borrow_mut().take();
        self.inner.since.set(None);
        let changed = std::mem::take(&mut *self.inner.unwritten.borrow_mut());
        if changed.is_empty() {
            return;
        }
        let mut all = self
            .inner
            .saved
            .get_json::<Map<String, Value>>(STORED)
            .unwrap_or_default();
        for (key, text) in changed {
            if text.is_empty() {
                all.remove(&key);
            } else {
                all.insert(key, Value::String(text));
            }
        }
        if all.is_empty() {
            self.inner.saved.remove(STORED);
        } else {
            self.inner.saved.set_json(STORED, &all);
        }
    }

    /// Keeps a thread's words: in the window at once, and in storage behind them.
    fn keep(&self, key: &str, text: &str) {
        let mut kept = self.read_stored();
        if text.is_empty() {
            kept.remove(key);
        } else {
            kept.insert(key.to_owned(), text.to_owned());
        }
        *self.inner.stored.borrow_mut() = Some(kept);
        self.inner
            .unwritten
            .borrow_mut()
            .insert(key.to_owned(), text.to_owned());
        let at = self.inner.scope.now();
        let since = self.inner.since.get().unwrap_or(at);
        self.inner.since.set(Some(since));
        let delay = (since + WRITE_WITHIN).saturating_sub(at).min(WRITE_AFTER);
        let weak = Rc::downgrade(&self.inner);
        let scope = self.inner.scope.clone();
        let task = self.inner.scope.spawn(async move {
            scope.sleep(delay).await;
            if let Some(inner) = weak.upgrade() {
                Drafts { inner }.write();
            }
        });
        // The task now waiting replaces the one before.
        *self.inner.writing.borrow_mut() = Some(task);
    }

    fn read_dictated(&self) -> Vec<String> {
        self.inner
            .saved
            .get_json::<Vec<Value>>(STORED_DICTATED)
            .map(|all| {
                all.into_iter()
                    .filter_map(|value| value.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Keeps whether a thread's words hold dictated ones, over what another window kept for other threads.
    fn keep_dictated(&self, key: &str, dictated: bool) {
        let mut all: Vec<String> = self
            .read_dictated()
            .into_iter()
            .filter(|one| one != key)
            .collect();
        if dictated {
            all.push(key.to_owned());
        }
        if all.is_empty() {
            self.inner.saved.remove(STORED_DICTATED);
        } else {
            self.inner.saved.set_json(STORED_DICTATED, &all);
        }
    }

    /// A thread's draft as it stands.
    pub fn draft_of(&self, key: &str) -> Draft {
        if let Some(draft) = self.inner.drafts.borrow().get(key) {
            return draft.clone();
        }
        let text = self.read_stored().get(key).cloned().unwrap_or_default();
        if text.is_empty() {
            return Draft::default();
        }
        let read = Draft {
            text,
            dictated: self.read_dictated().iter().any(|one| one == key),
            ..Draft::default()
        };
        self.inner
            .drafts
            .borrow_mut()
            .insert(key.to_owned(), read.clone());
        read
    }

    fn put(&self, key: &str, next: Draft) {
        let was = self.draft_of(key);
        // No words, nothing dictated.
        let now = if next.text.is_empty() && next.dictated {
            Draft {
                dictated: false,
                ..next
            }
        } else {
            next
        };
        if now == was {
            return;
        }
        if now.text.is_empty() && now.images.is_empty() && now.files.is_empty() {
            self.inner.drafts.borrow_mut().remove(key);
        } else {
            self.inner
                .drafts
                .borrow_mut()
                .insert(key.to_owned(), now.clone());
        }
        if now.text != was.text {
            self.keep(key, &now.text);
        }
        if now.dictated != was.dictated {
            self.keep_dictated(key, now.dictated);
        }
        self.changed(key);
    }

    fn changed(&self, key: &str) {
        let listeners: Vec<Listener> = self
            .inner
            .listeners
            .borrow()
            .get(key)
            .map(|set| set.iter().map(|(_, listener)| listener.clone()).collect())
            .unwrap_or_default();
        for listener in listeners {
            listener();
        }
    }

    /// A thread's words, on screen or not.
    pub fn text(&self, key: &str) -> String {
        self.draft_of(key).text
    }

    /// Changes a thread's words, on screen or not.
    pub fn set_text(&self, key: &str, change: impl FnOnce(&str) -> String) {
        let was = self.draft_of(key);
        let text = change(&was.text);
        self.put(key, Draft { text, ..was });
    }

    /// Puts words under what a thread's draft holds, a blank line between: what the person wrote stays, and they see
    /// both.
    pub fn add_to_draft(&self, key: &str, text: &str) {
        self.set_text(key, |now| {
            if now.trim().is_empty() {
                text.to_owned()
            } else {
                format!("{}\n\n{text}", now.trim_end())
            }
        });
    }

    /// Notes that some of a thread's words were dictated (or, with false, that none are).
    pub fn set_dictated(&self, key: &str, dictated: bool) {
        let was = self.draft_of(key);
        self.put(key, Draft { dictated, ..was });
    }

    /// Changes a thread's images, on screen or not.
    pub fn set_images(&self, key: &str, change: impl FnOnce(&[Waiting]) -> Vec<Waiting>) {
        let was = self.draft_of(key);
        let images = change(&was.images);
        self.put(key, Draft { images, ..was });
    }

    /// Changes a thread's files and folders, on screen or not.
    pub fn set_files(&self, key: &str, change: impl FnOnce(&[WaitingFile]) -> Vec<WaitingFile>) {
        let was = self.draft_of(key);
        let files = change(&was.files);
        self.put(key, Draft { files, ..was });
    }

    /// Hears a thread's draft change, until the listening is dropped.
    pub fn subscribe(&self, key: &str, listener: impl Fn() + 'static) -> Listening {
        let id = self.inner.next_listener.get() + 1;
        self.inner.next_listener.set(id);
        self.inner
            .listeners
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .push((id, Rc::new(listener)));
        Listening {
            inner: Rc::downgrade(&self.inner),
            key: key.to_owned(),
            id,
        }
    }

    /// What Undo puts back in a thread's composer: the attachments taken off it, each a step beside its words' own;
    /// forgotten as they are sent.
    pub fn history(&self, key: &str) -> History {
        self.inner
            .histories
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone()
    }

    /// Empties a thread's words as they go other than in a message its composer sends: a command done, an aside's first
    /// words, or dictation sent from its pill. What Undo would put back goes with them, so they don't come back to go
    /// twice.
    pub fn sent(&self, key: &str) {
        if let Some(history) = self.inner.histories.borrow().get(key) {
            history.clear();
        }
        self.set_text(key, |_| String::new());
    }

    /// Each image's id, unique in the window, so ones kept in a draft from before never share one with ones added since.
    pub fn next_image_id(&self) -> String {
        let next = self.inner.images.get() + 1;
        self.inner.images.set(next);
        format!("image-{next}")
    }

    /// Asks a thread's composer to take the focus as it next shows, its caret at `at` in its words, or after them.
    pub fn focus_draft(&self, key: &str, at: Option<usize>) {
        self.inner.focusing.borrow_mut().insert(key.to_owned(), at);
        self.changed(key);
    }

    /// Whether a thread's composer is asked to take the focus, not yet taken.
    pub fn wants_focus(&self, key: &str) -> bool {
        self.inner.focusing.borrow().contains_key(key)
    }

    /// A thread's composer's ask to take the focus, taken: asked once, taken once. None where none was asked; else where
    /// its caret goes, none for after the words.
    pub fn take_focus(&self, key: &str) -> Option<Option<usize>> {
        self.inner.focusing.borrow_mut().remove(key)
    }
}
