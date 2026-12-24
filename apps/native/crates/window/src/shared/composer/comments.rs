//! Comments waiting in a thread's composer (the renderer's `shared/composer/comments.ts`; ADR-100, ADR-104): kept by the
//! thread's draft, numbered by their place, and sent after the person's words, each with what it is on, the page and its
//! size, and its crop. The window keeps their facts with the draft (`althar.drafts.comments:<key>`, as the renderer
//! wrote them) and the crop bytes where [`Crops`] says. Only an explicit send brings any of this to the runtime.
//!
//! Not ported: reading a crop the main process drew from its data address (`cropOf`, `bytesOf`: a PNG decoded on a
//! canvas) is the shell's; [`Comments::save_page_comment`] is given the crop read.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::{Rc, Weak};

use althar_contract::{CanvasAnchor, LineComment, Picture, SentCanvasComment};
use althar_words::words;
use serde_json::{Map, Value, json};

use super::crops::Crops;
use super::drafts::Drafts;
use super::history::{Step, put_back};
use super::picked::{
    Picked, Viewport, element_line, on_line, picked_json, picked_of, selector_line, shown_address,
    size_line, sized,
};
use crate::model::Scope;
use crate::shared::items::images::{ReadImage, SentImage, picture_of, sent_of};
use crate::state::Saved;

/// Comments in one message (the contract's `LINE_COMMENTS.count`).
pub const LINE_COMMENTS_COUNT: usize = 30;

/// Where one thread's comments are kept: this prefix and its draft's key.
pub const PREFIX: &str = "althar.drafts.comments:";

/// A spot on a page beside the conversation, as the person pointed at it.
#[derive(Clone, Debug, PartialEq)]
pub struct PageSpot {
    pub picked: Picked,
    pub address: String,
    pub viewport: Viewport,
}

/// A spot on one of the project's canvases (ADR-104): a version, and where in it: the whole canvas, the words selected,
/// or a part of a board.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasSpot {
    pub canvas_id: String,
    pub name: String,
    pub title: String,
    pub version: f64,
    pub anchor: CanvasAnchor,
    /// A part of a board, as the ground described it: its size, font and colours, for the comment's card.
    pub picked: Option<Picked>,
}

/// A spot on lines of the diff: the comment as the contract has it, with no note (the comment's own is its note).
#[derive(Clone, Debug, PartialEq)]
pub struct DiffSpot {
    pub line: LineComment,
}

/// What the person pointed at when writing a comment.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // a few comments wait in a draft at a time: boxing buys nothing
pub enum CommentOn {
    Page(PageSpot),
    Canvas(CanvasSpot),
    Diff(DiffSpot),
}

/// Where a comment on a canvas points, in a few words: the whole canvas, or the words it is on.
pub fn canvas_place(anchor: &CanvasAnchor) -> String {
    let text = &words().app.conversation.comments;
    match anchor {
        CanvasAnchor::Whole(_) => text.whole_canvas.to_owned(),
        CanvasAnchor::Passage(passage) => format!("“{}”", passage.text),
        CanvasAnchor::Area(_) => text.area.to_owned(),
        CanvasAnchor::Element(element) => match &element.board {
            None => element.label.clone(),
            Some(board) => text.on_board(&element.label, board),
        },
    }
}

/// A comment as it waits in a composer.
#[derive(Clone, Debug, PartialEq)]
pub struct GatheredComment {
    pub id: String,
    pub note: String,
    pub on: CommentOn,
    pub crop: Option<ReadImage>,
    pub crop_id: Option<String>,
    pub crop_lost: bool,
    pub earlier: bool,
}

impl GatheredComment {
    pub fn new(id: &str, note: &str, on: CommentOn) -> GatheredComment {
        GatheredComment {
            id: id.to_owned(),
            note: note.to_owned(),
            on,
            crop: None,
            crop_id: None,
            crop_lost: false,
            earlier: false,
        }
    }

    pub fn with_crop(mut self, crop: ReadImage) -> GatheredComment {
        self.crop = Some(crop);
        self
    }

    pub fn with_crop_id(mut self, id: &str) -> GatheredComment {
        self.crop_id = Some(id.to_owned());
        self
    }

    /// A comment on lines of the diff.
    pub fn is_diff(&self) -> bool {
        matches!(self.on, CommentOn::Diff(_))
    }

    /// As the diff's own comment, with the note it was written with.
    pub fn to_line_comment(&self) -> Option<LineComment> {
        match &self.on {
            CommentOn::Diff(spot) => Some(LineComment {
                note: self.note.clone(),
                ..spot.line.clone()
            }),
            _ => None,
        }
    }

    fn needs_crop(&self) -> Option<&str> {
        match &self.crop_id {
            Some(id) if self.crop.is_none() && !self.crop_lost => Some(id),
            _ => None,
        }
    }
}

/// The comments on canvases among a draft's, as the message sends them for the runtime to keep with it (ADR-104).
pub fn canvas_comments_of(comments: &[GatheredComment]) -> Vec<SentCanvasComment> {
    comments
        .iter()
        .filter_map(|comment| match &comment.on {
            CommentOn::Canvas(spot) if !comment.earlier => Some(SentCanvasComment {
                canvas_id: spot.canvas_id.clone(),
                version: spot.version.into(),
                anchor: spot.anchor.clone(),
                body: comment.note.clone(),
                extra: Default::default(),
            }),
            _ => None,
        })
        .collect()
}

/// The comments on pages among a draft's: what a page draws pins for.
pub fn page_comments_of(comments: &[GatheredComment]) -> Vec<&GatheredComment> {
    comments
        .iter()
        .filter(|comment| matches!(comment.on, CommentOn::Page(_)))
        .collect()
}

/// The diff comments among a draft's, as the contract has them.
pub fn line_comments_of(comments: &[GatheredComment]) -> Vec<LineComment> {
    comments
        .iter()
        .filter_map(GatheredComment::to_line_comment)
        .collect()
}

// --- What is kept ------------------------------------------------------------------------------------------------

fn restore(value: &Value) -> Option<GatheredComment> {
    let value = value.as_object()?;
    let id = value.get("id")?.as_str()?;
    let note = value.get("note")?.as_str()?;
    let on = value.get("on")?.as_object()?;
    let spot = match on.get("kind")?.as_str()? {
        "page" => {
            let picked = picked_of(on.get("picked")?)?;
            let viewport = Viewport::of(on.get("viewport")?.as_str()?)?;
            CommentOn::Page(PageSpot {
                picked,
                address: on.get("address")?.as_str()?.to_owned(),
                viewport,
            })
        }
        "canvas" => {
            let anchor = serde_json::from_value::<CanvasAnchor>(on.get("anchor")?.clone()).ok()?;
            // What the board drew of a part of it, where it said; the comment stands without it.
            CommentOn::Canvas(CanvasSpot {
                canvas_id: on.get("canvasId")?.as_str()?.to_owned(),
                name: on.get("name")?.as_str()?.to_owned(),
                title: on.get("title")?.as_str()?.to_owned(),
                version: on.get("version")?.as_f64()?,
                anchor,
                picked: on.get("picked").and_then(picked_of),
            })
        }
        "diff" => {
            let mut line = on.get("line")?.as_object()?.clone();
            line.insert("note".to_owned(), Value::String(note.to_owned()));
            let decoded = serde_json::from_value::<LineComment>(Value::Object(line)).ok()?;
            CommentOn::Diff(DiffSpot {
                line: LineComment {
                    note: String::new(),
                    ..decoded
                },
            })
        }
        _ => return None,
    };
    Some(GatheredComment {
        id: id.to_owned(),
        note: note.to_owned(),
        on: spot,
        crop: None,
        crop_id: value
            .get("cropId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        crop_lost: value.get("cropLost").and_then(Value::as_bool) == Some(true),
        earlier: value.get("earlier").and_then(Value::as_bool) == Some(true),
    })
}

fn on_json(on: &CommentOn) -> Value {
    match on {
        CommentOn::Page(spot) => json!({
            "kind": "page", "picked": picked_json(&spot.picked), "address": spot.address,
            "viewport": spot.viewport.as_str(),
        }),
        CommentOn::Canvas(spot) => {
            let mut on = json!({
                "kind": "canvas", "canvasId": spot.canvas_id, "name": spot.name, "title": spot.title,
                "version": spot.version, "anchor": serde_json::to_value(&spot.anchor).unwrap_or(Value::Null),
            });
            if let Some(picked) = &spot.picked {
                on["picked"] = picked_json(picked);
            }
            on
        }
        CommentOn::Diff(spot) => {
            let mut line = serde_json::to_value(&spot.line).unwrap_or(Value::Null);
            if let Some(line) = line.as_object_mut() {
                line.remove("note");
            }
            json!({ "kind": "diff", "line": line })
        }
    }
}

fn facts_json(comment: &GatheredComment) -> Value {
    let mut facts = Map::new();
    facts.insert("id".to_owned(), json!(comment.id));
    facts.insert("note".to_owned(), json!(comment.note));
    facts.insert("on".to_owned(), on_json(&comment.on));
    if let Some(id) = &comment.crop_id {
        facts.insert("cropId".to_owned(), json!(id));
    }
    if comment.crop_lost || (comment.crop.is_some() && comment.crop_id.is_none()) {
        facts.insert("cropLost".to_owned(), json!(true));
    }
    if comment.earlier {
        facts.insert("earlier".to_owned(), json!(true));
    }
    Value::Object(facts)
}

struct Thread {
    all: RefCell<Vec<GatheredComment>>,
    shown: RefCell<Vec<GatheredComment>>,
    sending: RefCell<BTreeSet<String>>,
    reading: RefCell<BTreeSet<String>>,
}

type Listener = Rc<dyn Fn()>;
type CropTaken = Box<dyn FnOnce(Option<ReadImage>)>;

struct Inner {
    saved: Saved,
    drafts: Drafts,
    crops: Rc<dyn Crops>,
    scope: Scope,
    threads: RefCell<BTreeMap<String, Rc<Thread>>>,
    listeners: RefCell<BTreeMap<String, Vec<(u64, Listener)>>>,
    next_listener: Cell<u64>,
    /// Of comments taken off while their crop was still read, by the crop: how the step that took one off hears what it
    /// came to, so Undo brings it back with it. Each goes as its crop's reading ends.
    taken_while_read: RefCell<BTreeMap<String, CropTaken>>,
}

/// Every thread's comments the window holds. Clones are the same.
#[derive(Clone)]
pub struct Comments {
    inner: Rc<Inner>,
}

/// A listener on one thread's comments, until it is dropped.
pub struct Hearing {
    inner: Weak<Inner>,
    key: String,
    id: u64,
}

impl Drop for Hearing {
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

/// The comments taken for a message, and how it came to an end.
pub struct Batch {
    pub taken: Vec<GatheredComment>,
    comments: Comments,
    key: String,
    thread: Rc<Thread>,
    ids: BTreeSet<String>,
    finished: Cell<bool>,
}

impl Batch {
    /// The message came to an end: the saved copies go where Althar took it, and come back where it didn't.
    pub fn finish(&self, accepted: bool) {
        let current = self.comments.inner.threads.borrow().get(&self.key).cloned();
        if self.finished.get()
            || self.ids.is_empty()
            || !current.is_some_and(|current| Rc::ptr_eq(&current, &self.thread))
        {
            return;
        }
        self.finished.set(true);
        for id in &self.ids {
            self.thread.sending.borrow_mut().remove(id);
        }
        if accepted {
            for one in &self.taken {
                self.comments.remove_crop(one.crop_id.as_deref());
            }
            let next = self
                .thread
                .all
                .borrow()
                .iter()
                .filter(|one| !self.ids.contains(&one.id))
                .cloned()
                .collect();
            self.comments.change(&self.key, &self.thread, next);
        } else {
            self.comments.publish(&self.key, &self.thread);
        }
    }
}

impl Comments {
    pub fn new(saved: &Saved, drafts: &Drafts, crops: Rc<dyn Crops>, scope: &Scope) -> Comments {
        Comments {
            inner: Rc::new(Inner {
                saved: saved.clone(),
                drafts: drafts.clone(),
                crops,
                scope: scope.clone(),
                threads: RefCell::default(),
                listeners: RefCell::default(),
                next_listener: Cell::new(0),
                taken_while_read: RefCell::default(),
            }),
        }
    }

    fn thread_of(&self, key: &str) -> Rc<Thread> {
        if let Some(known) = self.inner.threads.borrow().get(key) {
            return known.clone();
        }
        let all = self
            .inner
            .saved
            .get_json::<Value>(&format!("{PREFIX}{key}"))
            .and_then(|saved| match saved {
                Value::Array(all) => Some(all.iter().filter_map(restore).collect::<Vec<_>>()),
                _ => None,
            })
            .unwrap_or_default();
        let thread = Rc::new(Thread {
            shown: RefCell::new(all.clone()),
            all: RefCell::new(all),
            sending: RefCell::default(),
            reading: RefCell::default(),
        });
        self.inner
            .threads
            .borrow_mut()
            .insert(key.to_owned(), thread.clone());
        thread
    }

    fn publish(&self, key: &str, thread: &Thread) {
        let shown = if thread.sending.borrow().is_empty() {
            thread.all.borrow().clone()
        } else {
            thread
                .all
                .borrow()
                .iter()
                .filter(|one| !thread.sending.borrow().contains(&one.id))
                .cloned()
                .collect()
        };
        *thread.shown.borrow_mut() = shown;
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

    fn keep(&self, key: &str, thread: &Thread) {
        let name = format!("{PREFIX}{key}");
        let all = thread.all.borrow();
        if all.is_empty() {
            self.inner.saved.remove(&name);
        } else {
            let facts: Vec<Value> = all.iter().map(facts_json).collect();
            self.inner.saved.set_json(&name, &facts);
        }
    }

    fn change(&self, key: &str, thread: &Thread, next: Vec<GatheredComment>) {
        *thread.all.borrow_mut() = next;
        self.keep(key, thread);
        self.publish(key, thread);
    }

    /// Forgets what is held in memory, as on restart: what was saved is read again.
    pub fn restart(&self) {
        self.inner.threads.borrow_mut().clear();
        self.inner.taken_while_read.borrow_mut().clear();
    }

    /// Hears a thread's comments change, until the hearing is dropped.
    pub fn subscribe(&self, key: &str, listener: impl Fn() + 'static) -> Hearing {
        let id = self.inner.next_listener.get() + 1;
        self.inner.next_listener.set(id);
        self.inner
            .listeners
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .push((id, Rc::new(listener)));
        Hearing {
            inner: Rc::downgrade(&self.inner),
            key: key.to_owned(),
            id,
        }
    }

    /// The comments waiting in a draft, in the order they were made.
    pub fn comments_of(&self, key: &str) -> Vec<GatheredComment> {
        self.thread_of(key).shown.borrow().clone()
    }

    pub fn gather(&self, key: &str, comment: GatheredComment) {
        let thread = self.thread_of(key);
        let mut next = thread.all.borrow().clone();
        next.push(comment);
        self.change(key, &thread, next);
    }

    /// Changes a comment's words, and its spot and crop where they were found again.
    pub fn rewrite(
        &self,
        key: &str,
        id: &str,
        note: &str,
        again: Option<(CommentOn, Option<ReadImage>)>,
    ) {
        let thread = self.thread_of(key);
        let next = thread
            .all
            .borrow()
            .iter()
            .map(|one| {
                if one.id != id {
                    return one.clone();
                }
                let mut one = one.clone();
                one.note = note.to_owned();
                if let Some((on, crop)) = &again {
                    one.on = on.clone();
                    one.crop = crop.clone();
                }
                one
            })
            .collect();
        self.change(key, &thread, next);
    }

    pub fn mark_earlier(&self, key: &str, states: &BTreeMap<String, bool>) {
        let thread = self.thread_of(key);
        let mut changed = false;
        let next = thread
            .all
            .borrow()
            .iter()
            .map(|one| match states.get(&one.id) {
                Some(earlier) if *earlier != one.earlier => {
                    changed = true;
                    GatheredComment {
                        earlier: *earlier,
                        ..one.clone()
                    }
                }
                _ => one.clone(),
            })
            .collect();
        if changed {
            self.change(key, &thread, next);
        }
    }

    fn remove_crop(&self, id: Option<&str>) {
        if let Some(id) = id {
            self.inner.scope.detach(self.inner.crops.remove(id));
        }
    }

    /// Drops a comment, its saved crop with it.
    pub fn drop_comment(&self, key: &str, id: &str) {
        let thread = self.thread_of(key);
        let Some(one) = thread
            .shown
            .borrow()
            .iter()
            .find(|one| one.id == id)
            .cloned()
        else {
            return;
        };
        let next = thread
            .all
            .borrow()
            .iter()
            .filter(|comment| comment.id != one.id)
            .cloned()
            .collect();
        self.change(key, &thread, next);
        self.remove_crop(one.crop_id.as_deref());
    }

    /// Takes a comment off its composer, as a step Undo puts back where it was, its crop with it. The step holds it, so it
    /// goes once the history does: as its message is sent, or the step falls past those kept.
    pub fn take_off(&self, key: &str, id: &str) {
        let thread = self.thread_of(key);
        let Some(one) = thread
            .shown
            .borrow()
            .iter()
            .find(|one| one.id == id)
            .cloned()
        else {
            return;
        };
        // Those before it, for it to come back after, whatever else comes and goes meanwhile.
        let before: Vec<String> = {
            let all = thread.all.borrow();
            let at = all
                .iter()
                .position(|comment| comment.id == one.id)
                .unwrap_or(0);
            all[..at].iter().map(|comment| comment.id.clone()).collect()
        };
        let gone = Rc::new(RefCell::new(one.clone()));
        let off: Rc<dyn Fn(GatheredComment)> = {
            let (comments, key, gone) = (self.clone(), key.to_owned(), gone.clone());
            Rc::new(move |comment: GatheredComment| {
                *gone.borrow_mut() = comment.clone();
                if let Some(crop_id) = &comment.crop_id
                    && comments.thread_of(&key).reading.borrow().contains(crop_id)
                {
                    let gone = gone.clone();
                    comments.inner.taken_while_read.borrow_mut().insert(
                        crop_id.clone(),
                        Box::new(move |crop| {
                            let mut one = gone.borrow().clone();
                            one.crop_lost = crop.is_none();
                            one.crop = crop;
                            *gone.borrow_mut() = one;
                        }),
                    );
                }
                comments.drop_comment(&key, &comment.id);
            })
        };
        off(one);
        let undo = {
            let (comments, key, gone) = (self.clone(), key.to_owned(), gone.clone());
            move || {
                let now = comments.thread_of(&key);
                let back = gone.borrow().clone();
                // Back before its crop was read: it is read in place.
                if let Some(crop_id) = &back.crop_id {
                    comments.inner.taken_while_read.borrow_mut().remove(crop_id);
                }
                let next = put_back(&now.all.borrow(), &back, &before, |one| &one.id);
                comments.change(&key, &now, next);
                // Its crop is kept again where it was, so the comment outlives a restart as it did before it went.
                if let (Some(crop), Some(crop_id)) = (&back.crop, &back.crop_id) {
                    let crops = comments.inner.crops.clone();
                    let (crop, crop_id) = (crop.clone(), crop_id.clone());
                    comments.inner.scope.detach(async move {
                        crops.write(&crop_id, &crop).await;
                    });
                }
                true
            }
        };
        let redo = {
            let (comments, key, id) = (self.clone(), key.to_owned(), id.to_owned());
            move || {
                let there = comments
                    .thread_of(&key)
                    .shown
                    .borrow()
                    .iter()
                    .find(|comment| comment.id == id)
                    .cloned();
                match there {
                    None => false,
                    Some(there) => {
                        off(there);
                        true
                    }
                }
            }
        };
        self.inner.drafts.history(key).push(Step {
            undo: Rc::new(undo),
            redo: Rc::new(redo),
        });
    }

    /// The chips go at once. Their saved copies go when the runtime accepts them.
    pub fn take_comments(&self, key: &str, only_diff: bool) -> Batch {
        let thread = self.thread_of(key);
        let mut lines = 0;
        let taken: Vec<GatheredComment> = thread
            .shown
            .borrow()
            .iter()
            .filter(|one| {
                if one.is_diff() {
                    lines += 1;
                    lines <= LINE_COMMENTS_COUNT
                } else {
                    !only_diff
                }
            })
            .cloned()
            .collect();
        let ids: BTreeSet<String> = taken.iter().map(|one| one.id.clone()).collect();
        for id in &ids {
            thread.sending.borrow_mut().insert(id.clone());
        }
        if !ids.is_empty() {
            self.publish(key, &thread);
        }
        Batch {
            taken,
            comments: self.clone(),
            key: key.to_owned(),
            thread,
            ids,
            finished: Cell::new(false),
        }
    }

    /// A queued message taken back for editing puts its diff comments ahead of the ones already waiting: gives how to take
    /// exactly those off again.
    pub fn give_back_lines(&self, key: &str, comments: &[LineComment]) -> Rc<dyn Fn()> {
        let thread = self.thread_of(key);
        let back: Vec<GatheredComment> = comments
            .iter()
            .map(|comment| {
                GatheredComment::new(
                    &format!("comment_{}", althar_client::command_id()),
                    &comment.note,
                    CommentOn::Diff(DiffSpot {
                        line: LineComment {
                            note: String::new(),
                            ..comment.clone()
                        },
                    }),
                )
            })
            .collect();
        let ids: BTreeSet<String> = back.iter().map(|one| one.id.clone()).collect();
        let next = [back, thread.all.borrow().clone()].concat();
        self.change(key, &thread, next);
        let (comments, key) = (self.clone(), key.to_owned());
        Rc::new(move || {
            let thread = comments.thread_of(&key);
            let next = thread
                .all
                .borrow()
                .iter()
                .filter(|one| !ids.contains(&one.id))
                .cloned()
                .collect();
            comments.change(&key, &thread, next);
        })
    }

    /// A crop still loading holds Send just like an image being read.
    pub fn reading_comment_crops(&self, key: &str) -> bool {
        self.comments_of(key)
            .iter()
            .any(|one| one.needs_crop().is_some())
    }

    /// Reads the crops of the comments shown, as the composer shows them (the renderer's effect in `useComments`).
    pub fn load_crops(&self, key: &str) {
        let thread = self.thread_of(key);
        for one in self.comments_of(key) {
            self.load_crop(key, &thread, one, None);
        }
    }

    fn load_crop(
        &self,
        key: &str,
        thread: &Rc<Thread>,
        one: GatheredComment,
        captured: Option<ReadImage>,
    ) {
        let Some(id) = one.needs_crop().map(str::to_owned) else {
            return;
        };
        if thread.reading.borrow().contains(&id) {
            return;
        }
        thread.reading.borrow_mut().insert(id.clone());
        let (comments, thread, key) = (self.clone(), thread.clone(), key.to_owned());
        self.inner.scope.detach(async move {
            let crops = comments.inner.crops.clone();
            let crop = match &captured {
                None => crops.read(&id).await,
                // Named by the comment's place among them.
                Some(captured) => {
                    let all = thread.all.borrow();
                    let at = all.iter().position(|comment| comment.id == one.id);
                    Some(ReadImage {
                        name: format!("comment-{}.png", at.map_or(0, |at| at + 1)),
                        ..captured.clone()
                    })
                }
            };
            // Keep the processed image before showing its thumbnail. A crop the window couldn't save can still go in this
            // launch.
            if captured.is_some()
                && let Some(crop) = &crop
                && thread
                    .all
                    .borrow()
                    .iter()
                    .any(|comment| comment.crop_id.as_deref() == Some(&id))
            {
                crops.write(&id, crop).await;
            }
            thread.reading.borrow_mut().remove(&id);
            // Taken off while it was read: it comes back read, with Undo.
            let taken = comments.inner.taken_while_read.borrow_mut().remove(&id);
            if let Some(taken) = taken {
                taken(crop.clone());
            }
            let current = comments.inner.threads.borrow().get(&key).cloned();
            if !current.is_some_and(|current| Rc::ptr_eq(&current, &thread))
                || !thread
                    .all
                    .borrow()
                    .iter()
                    .any(|comment| comment.crop_id.as_deref() == Some(&id))
            {
                return;
            }
            // Crop availability is checked anew at launch, separately from the saved comment.
            let next: Vec<GatheredComment> = thread
                .all
                .borrow()
                .iter()
                .map(|comment| {
                    if comment.crop_id.as_deref() == Some(&id) {
                        GatheredComment {
                            crop_lost: crop.is_none(),
                            crop: crop.clone(),
                            ..comment.clone()
                        }
                    } else {
                        comment.clone()
                    }
                })
                .collect();
            *thread.all.borrow_mut() = next;
            comments.publish(&key, &thread);
        });
    }

    /// Gathers the note immediately. Its crop (read by the shell from what the main process drew) follows.
    pub fn save_page_comment(
        &self,
        key: &str,
        id: Option<&str>,
        note: &str,
        on: CommentOn,
        captured: Option<ReadImage>,
    ) {
        let thread = self.thread_of(key);
        let before = id.and_then(|id| {
            thread
                .shown
                .borrow()
                .iter()
                .find(|one| one.id == id)
                .cloned()
        });
        if id.is_some() && before.is_none() {
            return;
        }
        if let Some(before) = &before
            && captured.is_none()
        {
            return self.rewrite(key, &before.id, note, None);
        }
        let mut comment = GatheredComment::new(
            &id.map_or_else(
                || format!("comment_{}", althar_client::command_id()),
                str::to_owned,
            ),
            note,
            on,
        );
        if captured.is_some() {
            comment.crop_id = Some(format!("crop_{}", althar_client::command_id()));
        }
        match &before {
            None => self.gather(key, comment.clone()),
            Some(before) => {
                let next = thread
                    .all
                    .borrow()
                    .iter()
                    .map(|one| {
                        if one.id == before.id {
                            comment.clone()
                        } else {
                            one.clone()
                        }
                    })
                    .collect();
                self.change(key, &thread, next);
                self.remove_crop(before.crop_id.as_deref());
            }
        }
        if captured.is_some() {
            self.load_crop(key, &thread, comment, captured);
        }
    }
}

// --- What the composer shows --------------------------------------------------------------------------------------

/// A fact a comment's card lists.
// kit: composer/CommentFact once ported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactKind {
    Plain,
    Code,
    Quote,
    Colour,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommentFact {
    pub label: String,
    pub value: String,
    pub kind: FactKind,
}

/// A comment's crop as its chip draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentCrop {
    pub src: String,
    pub width: f64,
    pub height: f64,
}

/// A comment as its chip and card show it in the composer: its number is its place.
// kit: composer/ComposerComment once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct ComposerComment {
    pub id: String,
    pub n: usize,
    pub note: String,
    pub place: String,
    pub status: Option<String>,
    pub crop: Option<CommentCrop>,
    pub facts: Vec<CommentFact>,
}

fn fact(label: &str, value: &str, kind: FactKind) -> CommentFact {
    CommentFact {
        label: label.to_owned(),
        value: value.to_owned(),
        kind,
    }
}

fn crop_of(comment: &GatheredComment) -> Option<CommentCrop> {
    let crop = comment.crop.as_ref()?;
    Some(CommentCrop {
        src: crop.src.clone(),
        width: crop.width?,
        height: crop.height?,
    })
}

fn page_size(spot: &PageSpot) -> String {
    match spot.viewport.device() {
        None => sized(spot.picked.page.0, spot.picked.page.1),
        Some((width, height)) => sized(width, height),
    }
}

/// A comment as its chip and card show it in the composer: its number is its place.
pub fn composer_comment(comment: &GatheredComment, n: usize) -> ComposerComment {
    let text = &words().app.conversation.comments;
    let status: Vec<&str> = [
        comment.earlier.then_some(text.earlier_version),
        comment.crop_lost.then_some(text.crop_gone),
    ]
    .into_iter()
    .flatten()
    .collect();
    let status = (!status.is_empty()).then(|| status.join(" · "));
    let mut made = ComposerComment {
        id: comment.id.clone(),
        n,
        note: comment.note.clone(),
        place: String::new(),
        status,
        crop: None,
        facts: Vec::new(),
    };
    match &comment.on {
        CommentOn::Diff(spot) => {
            let line = &spot.line;
            let side = if line.side == althar_contract::LineCommentSide::Old {
                "old"
            } else {
                "new"
            };
            let place =
                words()
                    .kit
                    .outputs
                    .line_comments
                    .lines(side, line.start as f64, line.end as f64);
            made.place = format!("{} · {place}", line.path);
            made.facts = vec![
                fact(text.file, &line.path, FactKind::Code),
                fact(text.lines, &place, FactKind::Plain),
            ];
        }
        CommentOn::Canvas(spot) => {
            let version = text.canvas_version(&spot.name, spot.version);
            match &spot.anchor {
                CanvasAnchor::Element(anchor) => {
                    made.crop = crop_of(comment);
                    made.place = match &anchor.board {
                        None => spot.title.clone(),
                        Some(board) => text.on_board(&anchor.label, board),
                    };
                    made.facts.push(fact(text.canvas, &version, FactKind::Code));
                    if let Some(board) = &anchor.board {
                        made.facts.push(fact(
                            text.board,
                            &text.board_of(board, anchor.page.as_deref()),
                            FactKind::Plain,
                        ));
                    }
                    made.facts
                        .push(fact(text.element, &anchor.label, FactKind::Code));
                    if !anchor.text.is_empty() {
                        made.facts
                            .push(fact(text.text, &anchor.text, FactKind::Quote));
                    }
                    if let Some(picked) = &spot.picked {
                        made.facts
                            .push(fact(text.size, &size_line(picked), FactKind::Plain));
                        if !picked.font.is_empty() {
                            made.facts
                                .push(fact(text.font, &picked.font, FactKind::Plain));
                        }
                        if !picked.colour.is_empty() {
                            made.facts
                                .push(fact(text.colour, &picked.colour, FactKind::Colour));
                        }
                        if !picked.background.is_empty() {
                            made.facts.push(fact(
                                text.background,
                                &picked.background,
                                FactKind::Colour,
                            ));
                        }
                    }
                    made.facts
                        .push(fact(text.selector, &anchor.selector, FactKind::Code));
                }
                anchor => {
                    made.place = spot.title.clone();
                    made.facts.push(fact(text.canvas, &version, FactKind::Code));
                    if let CanvasAnchor::Passage(passage) = anchor {
                        made.facts
                            .push(fact(text.passage, &passage.text, FactKind::Quote));
                    }
                }
            }
        }
        CommentOn::Page(spot) => {
            let picked = &spot.picked;
            made.place = picked.label.clone();
            made.crop = crop_of(comment);
            made.facts
                .push(fact(text.element, &picked.label, FactKind::Code));
            if !picked.text.is_empty() {
                made.facts
                    .push(fact(text.text, &picked.text, FactKind::Quote));
            }
            made.facts
                .push(fact(text.size, &size_line(picked), FactKind::Plain));
            made.facts
                .push(fact(text.font, &picked.font, FactKind::Plain));
            made.facts
                .push(fact(text.colour, &picked.colour, FactKind::Colour));
            made.facts
                .push(fact(text.background, &picked.background, FactKind::Colour));
            made.facts.push(fact(
                text.page,
                &text.at(&shown_address(&spot.address), &page_size(spot)),
                FactKind::Plain,
            ));
            made.facts
                .push(fact(text.selector, &picked.selector, FactKind::Code));
        }
    }
    made
}

/// What the agent reads of the comments, after the person's own words: each with what it is on (its element and words,
/// its size, its selector), the page and the size it was at, and which picture is its crop, counted after `before`
/// pictures of the person's own; none where pictures don't go.
pub fn comments_text(comments: &[GatheredComment], before: usize, pictures: bool) -> String {
    let text = &words().app.conversation.comments;
    let mut picture = before;
    let beside: Vec<&GatheredComment> = comments.iter().filter(|one| !one.is_diff()).collect();
    if beside.is_empty() {
        return String::new();
    }
    let each: Vec<String> = beside
        .iter()
        .enumerate()
        .map(|(index, comment)| {
            let note = comment.note.replace('\n', "\n   ");
            match &comment.on {
                CommentOn::Canvas(spot) => {
                    let anchor = &spot.anchor;
                    let mut lines = vec![
                        format!("{}. {note}", index + 1),
                        format!(
                            "   - {}",
                            text.canvas_line(&spot.name, spot.version, &canvas_place(anchor))
                        ),
                    ];
                    // A part of a board: what it is, the selector that finds it, the board it is on and its size, and its
                    // crop.
                    if let CanvasAnchor::Element(anchor) = anchor {
                        let size = spot.picked.as_ref().map(size_line).unwrap_or_default();
                        let on = on_line(&anchor.label, &anchor.text, &size);
                        lines.push(format!("   - {}", on.strip_suffix(", ").unwrap_or(&on)));
                        lines.push(format!("   - {}", selector_line(&anchor.selector)));
                        if let (Some(board), Some(picked)) = (&anchor.board, &spot.picked) {
                            lines.push(format!(
                                "   - {}",
                                text.board_line(
                                    board,
                                    anchor.page.as_deref(),
                                    &sized(picked.page.0, picked.page.1)
                                )
                            ));
                        }
                        if pictures && comment.crop.is_some() {
                            picture += 1;
                            lines.push(format!("   - {}", text.picture_line(picture as f64)));
                        }
                    }
                    lines.join("\n")
                }
                CommentOn::Page(spot) => {
                    let device = match spot.viewport {
                        Viewport::Fit => None,
                        Viewport::Desktop => Some(text.devices.desktop),
                        Viewport::Laptop => Some(text.devices.laptop),
                        Viewport::Tablet => Some(text.devices.tablet),
                        Viewport::Phone => Some(text.devices.phone),
                    };
                    let mut lines = vec![
                        format!("{}. {note}", index + 1),
                        format!("   - {}", element_line(&spot.picked)),
                        format!("   - {}", selector_line(&spot.picked.selector)),
                        format!(
                            "   - {}",
                            text.page_line(&spot.address, &page_size(spot), device)
                        ),
                    ];
                    if pictures && comment.crop.is_some() {
                        picture += 1;
                        lines.push(format!("   - {}", text.picture_line(picture as f64)));
                    }
                    lines.join("\n")
                }
                CommentOn::Diff(_) => String::new(),
            }
        })
        .collect();
    let any_canvas = beside
        .iter()
        .any(|comment| matches!(comment.on, CommentOn::Canvas(_)));
    let heading = if any_canvas {
        text.heading_canvas(beside.len() as f64)
    } else {
        text.heading(beside.len() as f64)
    };
    [vec![heading], each].concat().join("\n\n")
}

/// The person's words, then the comments: what the message says.
pub fn with_comments(
    words: &str,
    comments: &[GatheredComment],
    before: usize,
    pictures: bool,
) -> String {
    if comments.is_empty() {
        return words.to_owned();
    }
    [
        words.trim().to_owned(),
        comments_text(comments, before, pictures),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n")
}

/// The comments' crops, as the message sends them after the person's own pictures, and as its window copy shows them.
pub fn crops_of(
    comments: &[GatheredComment],
    previews: &mut crate::shared::items::images::Previews,
) -> (Vec<SentImage>, Vec<Picture>) {
    let crops: Vec<&ReadImage> = comments
        .iter()
        .filter_map(|comment| comment.crop.as_ref())
        .collect();
    for crop in &crops {
        previews.remember(&crop.digest, &crop.src);
    }
    (
        crops
            .iter()
            .map(|crop| sent_of(Some(&crop.data), &crop.digest, &crop.name))
            .collect(),
        crops.iter().map(|crop| picture_of(crop)).collect(),
    )
}
