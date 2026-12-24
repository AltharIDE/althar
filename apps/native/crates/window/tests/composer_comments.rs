//! The renderer's `tests/renderer/shared/composer/comments.test.ts` (and the diff's lines of `lineComments.test.tsx`):
//! comments gathered for a conversation's agent (ADR-100): kept by the thread's draft, numbered by their place, and sent
//! after the person's words, each with what it is on, the page and its size, and its crop.
//!
//! Not ported: `a crop the main process drew` (its two cases): reading a PNG's data address on a canvas is the shell's.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use althar_contract::{CanvasAnchor, LineComment};
use althar_store::testing::TestRuntime;
use althar_window::model::Scope;
use althar_window::shared::composer::attachments::{Attachments, Receiver};
use althar_window::shared::composer::comments::{
    CanvasSpot, CommentOn, Comments, DiffSpot, GatheredComment, LINE_COMMENTS_COUNT, PageSpot,
    canvas_comments_of, canvas_place, comments_text, composer_comment, crops_of, page_comments_of,
    with_comments,
};
use althar_window::shared::composer::crops::Crops;
use althar_window::shared::composer::drafts::Drafts;
use althar_window::shared::composer::picked::{Picked, Rect, Viewport};
use althar_window::shared::conversation::composer::take_message;
use althar_window::shared::items::images::{PictureType, Previews, ReadImage};
use althar_window::state::Saved;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::json;

// --- What the tests stand on ---------------------------------------------------------------------------------------

/// A value given when the test says.
struct Gate<T> {
    state: Rc<RefCell<(Option<T>, Option<Waker>)>>,
}

impl<T> Clone for Gate<T> {
    fn clone(&self) -> Self {
        Gate {
            state: self.state.clone(),
        }
    }
}

impl<T: 'static> Gate<T> {
    fn new() -> Gate<T> {
        Gate {
            state: Rc::new(RefCell::new((None, None))),
        }
    }

    fn give(&self, value: T) {
        let waker = {
            let mut state = self.state.borrow_mut();
            state.0 = Some(value);
            state.1.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn wait(&self) -> BoxedLocal<T> {
        struct Waiting<T>(Rc<RefCell<(Option<T>, Option<Waker>)>>);
        impl<T> Future for Waiting<T> {
            type Output = T;
            fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
                let mut state = self.0.borrow_mut();
                match state.0.take() {
                    Some(value) => Poll::Ready(value),
                    None => {
                        state.1 = Some(cx.waker().clone());
                        Poll::Pending
                    }
                }
            }
        }
        Waiting(self.state.clone()).boxed_local()
    }
}

/// Crops kept in memory, noting what was asked of them, with a read or a write that waits when the test says.
#[derive(Default)]
struct Scripted {
    kept: RefCell<BTreeMap<String, ReadImage>>,
    log: RefCell<Vec<String>>,
    hold_read: RefCell<Option<Gate<Option<ReadImage>>>>,
    hold_write: RefCell<Option<Gate<()>>>,
}

impl Crops for Scripted {
    fn read(&self, id: &str) -> BoxedLocal<Option<ReadImage>> {
        self.log.borrow_mut().push(format!("read {id}"));
        if let Some(gate) = self.hold_read.borrow().clone() {
            return gate.wait();
        }
        let found = self.kept.borrow().get(id).cloned();
        async move { found }.boxed_local()
    }

    fn write(&self, id: &str, crop: &ReadImage) -> BoxedLocal<bool> {
        self.log.borrow_mut().push(format!("write {id}"));
        self.kept.borrow_mut().insert(id.to_owned(), crop.clone());
        match self.hold_write.borrow_mut().take() {
            Some(gate) => async move {
                gate.wait().await;
                true
            }
            .boxed_local(),
            None => async { true }.boxed_local(),
        }
    }

    fn remove(&self, id: &str) -> BoxedLocal<()> {
        self.log.borrow_mut().push(format!("remove {id}"));
        self.kept.borrow_mut().remove(id);
        async {}.boxed_local()
    }
}

struct Stand {
    runtime: TestRuntime,
    scope: Scope,
    saved: Saved,
    drafts: Drafts,
    crops: Rc<Scripted>,
    comments: Comments,
}

fn stand() -> Stand {
    let runtime = TestRuntime::new();
    let (scope, _) = Scope::counted(runtime.runtime());
    let saved = Saved::in_memory();
    let drafts = Drafts::new(&saved, &scope);
    let crops = Rc::new(Scripted::default());
    let comments = Comments::new(&saved, &drafts, crops.clone(), &scope);
    Stand {
        runtime,
        scope,
        saved,
        drafts,
        crops,
        comments,
    }
}

fn picked() -> Picked {
    Picked {
        selector: "main > div.banner".into(),
        label: "div.banner".into(),
        text: "Something went wrong. Try again.".into(),
        rect: Rect {
            x: 24.0,
            y: 124.0,
            width: 592.0,
            height: 56.0,
        },
        font: "15px · 400 · Inter Variable".into(),
        colour: "#26262b".into(),
        background: "#f6e3e1".into(),
        page: (639.0, 702.0),
    }
}

fn crop() -> ReadImage {
    ReadImage {
        name: "comment-1.png".into(),
        media_type: PictureType::Png,
        data: "AAAA".into(),
        digest: "a".repeat(64),
        bytes: 3,
        width: Some(616.0),
        height: Some(80.0),
        src: "data:image/png;base64,AAAA".into(),
    }
}

fn page_spot(address: &str, viewport: Viewport) -> PageSpot {
    PageSpot {
        picked: picked(),
        address: address.into(),
        viewport,
    }
}

fn comment(id: &str, note: &str) -> GatheredComment {
    GatheredComment::new(
        id,
        note,
        CommentOn::Page(page_spot("http://localhost:5173/refunds", Viewport::Fit)),
    )
    .with_crop(crop())
}

fn without_crop(mut one: GatheredComment) -> GatheredComment {
    one.crop = None;
    one
}

fn notes(comments: &[GatheredComment]) -> Vec<String> {
    comments.iter().map(|one| one.note.clone()).collect()
}

fn ids(comments: &[GatheredComment]) -> Vec<String> {
    comments.iter().map(|one| one.id.clone()).collect()
}

// --- comments waiting in a draft -----------------------------------------------------------------------------------

#[test]
fn comments_waiting_in_a_draft_gather_in_order_numbered_by_their_place_and_move_up_a_number_when_one_before_goes()
 {
    let s = stand();
    s.comments.gather("task:t", comment("a", "First"));
    s.comments.gather("task:t", comment("b", "Second"));
    s.comments.gather("task:other", comment("c", "Elsewhere"));
    assert_eq!(
        notes(&s.comments.comments_of("task:t")),
        ["First", "Second"]
    );
    s.comments.drop_comment("task:t", "a");
    let numbers: Vec<usize> = s
        .comments
        .comments_of("task:t")
        .iter()
        .enumerate()
        .map(|(index, one)| composer_comment(one, index + 1).n)
        .collect();
    assert_eq!(numbers, [1]);
    assert_eq!(s.comments.comments_of("task:other").len(), 1);
}

#[test]
fn comments_waiting_in_a_draft_come_back_where_they_were_crop_and_all_with_undo_after_one_is_taken_off_its_composer()
 {
    let s = stand();
    s.comments
        .gather("task:undo", comment("a", "First").with_crop_id("crop-a"));
    s.comments.gather("task:undo", comment("b", "Second"));
    s.comments.take_off("task:undo", "a");
    s.runtime.run();
    assert_eq!(notes(&s.comments.comments_of("task:undo")), ["Second"]);
    assert!(s.crops.log.borrow().contains(&"remove crop-a".to_owned()));
    s.crops.log.borrow_mut().clear();
    assert!(s.drafts.history("task:undo").undo());
    s.runtime.run();
    assert_eq!(
        notes(&s.comments.comments_of("task:undo")),
        ["First", "Second"]
    );
    assert_eq!(s.comments.comments_of("task:undo")[0].crop, Some(crop()));
    // Its crop is kept again, so it lasts as long as it would have.
    assert_eq!(*s.crops.log.borrow(), ["write crop-a"]);
    assert!(s.drafts.history("task:undo").redo());
    assert_eq!(notes(&s.comments.comments_of("task:undo")), ["Second"]);
}

#[test]
fn comments_waiting_in_a_draft_change_their_words_and_their_spot_where_it_was_found_again() {
    let s = stand();
    s.comments.gather("task:t", comment("a", "First"));
    s.comments.rewrite("task:t", "a", "First, again", None);
    assert_eq!(s.comments.comments_of("task:t")[0].note, "First, again");
    s.comments.rewrite(
        "task:t",
        "a",
        "Moved",
        Some((
            CommentOn::Page(page_spot("http://localhost:5173/refunds", Viewport::Phone)),
            None,
        )),
    );
    let moved = &s.comments.comments_of("task:t")[0];
    assert_eq!(moved.note, "Moved");
    assert_eq!(moved.crop, None);
    assert!(matches!(&moved.on, CommentOn::Page(spot) if spot.viewport == Viewport::Phone));
}

#[test]
fn comments_waiting_in_a_draft_are_taken_as_their_message_goes_and_come_back_first_where_althar_didnt_take_it()
 {
    let s = stand();
    s.comments.gather("task:t", comment("a", "First"));
    let batch = s.comments.take_comments("task:t", false);
    assert!(s.comments.comments_of("task:t").is_empty());
    s.comments.gather("task:t", comment("b", "Made since"));
    batch.finish(false);
    assert_eq!(ids(&s.comments.comments_of("task:t")), ["a", "b"]);
}

#[allow(clippy::too_many_arguments)] // each of a line comment's facts, as the TS test's helper takes them
fn diff_line(
    id: &str,
    note: &str,
    path: &str,
    side: &str,
    start: i64,
    end: i64,
    under: i64,
    code: serde_json::Value,
) -> GatheredComment {
    let line: LineComment = serde_json::from_value(json!({
        "path": path, "side": side, "start": start, "end": end, "under": under, "code": code, "note": "",
    }))
    .unwrap_or_else(|failed| panic!("a line: {failed}"));
    GatheredComment::new(id, note, CommentOn::Diff(DiffSpot { line }))
}

#[test]
fn comments_waiting_in_a_draft_restore_comment_only_drafts_synchronously_keeping_their_order_and_original_anchors()
 {
    let s = stand();
    let key = "thread:restart";
    let page = GatheredComment::new(
        "page",
        "Check the banner",
        CommentOn::Page(page_spot("https://example.com/", Viewport::Phone)),
    );
    let page = page.with_crop_id("crop_1");
    let line = diff_line(
        "diff",
        "Check the new call",
        "src/pay.ts",
        "old",
        2,
        2,
        1,
        json!([{ "kind": "removed", "text": "charge()" }]),
    );
    let anchor: CanvasAnchor = serde_json::from_value(
        json!({ "kind": "passage", "text": "Continue", "heading": "Sign in" }),
    )
    .unwrap_or_else(|failed| panic!("an anchor: {failed}"));
    let canvas = GatheredComment::new(
        "canvas",
        "Check this title",
        CommentOn::Canvas(CanvasSpot {
            canvas_id: "cnv_1".into(),
            name: "sign-in".into(),
            title: "Sign-in flow".into(),
            version: 2.0,
            anchor,
            picked: None,
        }),
    );
    // A page comment with a crop that was only held in memory is saved as one whose crop is gone.
    let held_page = comment("held", "In memory");
    for one in [page.clone(), line.clone(), canvas.clone(), held_page] {
        s.comments.gather(key, one);
    }
    s.comments
        .gather("thread:other", comment("other", "Stays with its thread"));
    s.comments.mark_earlier(
        key,
        &BTreeMap::from([("diff".to_owned(), true), ("canvas".to_owned(), true)]),
    );
    let text = s
        .saved
        .get(&format!("althar.drafts.comments:{key}"))
        .unwrap_or_default();
    assert!(!text.contains(&crop().src));

    s.comments.restart();
    let restored = s.comments.comments_of(key);
    let shape = |one: &GatheredComment| (one.id.clone(), one.note.clone(), one.on.clone());
    assert_eq!(
        restored.iter().take(3).map(shape).collect::<Vec<_>>(),
        [page, line, canvas].iter().map(shape).collect::<Vec<_>>()
    );
    assert_eq!(s.drafts.text(key), "");
    // The crop kept by id may still be read; one with none was lost with the window.
    assert_eq!(
        composer_comment(&restored[1], 2).status.as_deref(),
        Some("On an earlier version")
    );
    assert_eq!(
        composer_comment(&restored[2], 3).status.as_deref(),
        Some("On an earlier version")
    );
    assert_eq!(
        composer_comment(&restored[3], 4).status.as_deref(),
        Some("Crop is gone")
    );
    assert!(canvas_comments_of(&restored).is_empty());
    assert!(comments_text(&restored, 0, false).contains("Check this title"));
    assert_eq!(ids(&s.comments.comments_of("thread:other")), ["other"]);
}

#[test]
fn comments_waiting_in_a_draft_keep_comments_through_an_interrupted_send_and_clear_accepted_or_removed_comments_on_restart()
 {
    let s = stand();
    let key = "thread:interrupted";
    s.drafts.set_text(key, |_| "Draft words".into());
    s.comments.gather(key, comment("a", "Send me"));
    s.comments.gather(key, comment("b", "Remove me"));
    assert_eq!(s.comments.take_comments(key, false).taken.len(), 2);
    assert!(s.comments.comments_of(key).is_empty());
    s.comments.restart();
    assert_eq!(s.drafts.text(key), "Draft words");
    assert_eq!(ids(&s.comments.comments_of(key)), ["a", "b"]);

    s.comments.drop_comment(key, "b");
    s.comments.take_comments(key, false).finish(true);
    s.comments.restart();
    assert!(s.comments.comments_of(key).is_empty());
}

/// A page comment whose crop was kept by id, read back as the test says.
fn kept_page(s: &Stand, key: &str, id: &str, crop_id: &str) {
    let mut one = without_crop(comment(id, "Later"));
    one.crop_id = Some(crop_id.to_owned());
    s.comments.gather(key, one);
    s.comments.restart();
}

#[test]
fn comments_waiting_in_a_draft_come_back_with_their_crop_when_taken_off_while_it_was_read_whether_undo_comes_before_the_crop_is_read_or_after()
 {
    let s = stand();
    let on = CommentOn::Page(page_spot("https://example.com/", Viewport::Fit));
    let gate: Gate<Option<ReadImage>> = Gate::new();
    // Back at once, while its crop is still read: the crop lands on it, and is kept.
    let mut small = crop();
    small.width = Some(616.0);
    s.comments
        .save_page_comment("thread:soon", None, "Soon", on, Some(small));
    let soon = s.comments.comments_of("thread:soon")[0].id.clone();
    s.comments.take_off("thread:soon", &soon);
    assert!(s.drafts.history("thread:soon").undo());
    s.runtime.run();
    let back = &s.comments.comments_of("thread:soon")[0];
    assert_eq!(back.crop.as_ref().and_then(|crop| crop.width), Some(616.0));
    assert!(
        s.crops
            .log
            .borrow()
            .iter()
            .any(|line| line.starts_with("write"))
    );

    // Back once its crop was read meanwhile: it comes back with it, kept again.
    s.crops.log.borrow_mut().clear();
    *s.crops.hold_read.borrow_mut() = Some(gate.clone());
    kept_page(&s, "thread:later", "later", "crop-later");
    s.comments.load_crops("thread:later");
    s.runtime.run();
    assert_eq!(*s.crops.log.borrow(), ["read crop-later"]);
    s.comments.take_off("thread:later", "later");
    gate.give(Some(crop()));
    s.runtime.run();
    assert!(
        !s.crops
            .log
            .borrow()
            .iter()
            .any(|line| line.starts_with("write"))
    );
    assert!(s.drafts.history("thread:later").undo());
    s.runtime.run();
    let later = &s.comments.comments_of("thread:later")[0];
    assert_eq!(later.note, "Later");
    assert_eq!(later.crop.as_ref().and_then(|crop| crop.width), Some(616.0));
    assert!(
        s.crops
            .log
            .borrow()
            .contains(&"write crop-later".to_owned())
    );
}

#[test]
fn comments_waiting_in_a_draft_are_forgotten_as_their_message_is_sent_undo_brings_back_none_nor_one_whose_crop_was_read_after()
 {
    let s = stand();
    let key = "thread:sent";
    let gate: Gate<Option<ReadImage>> = Gate::new();
    *s.crops.hold_read.borrow_mut() = Some(gate.clone());
    let mut reading = without_crop(comment("reading", "Still read"));
    reading.crop_id = Some("crop-sent".to_owned());
    s.comments.gather(key, reading);
    s.comments.gather(key, comment("read", "Read"));
    s.comments.restart();
    s.comments.load_crops(key);
    s.runtime.run();
    assert!(s.crops.log.borrow().contains(&"read crop-sent".to_owned()));
    s.comments.take_off(key, "reading");
    s.comments.take_off(key, "read");
    s.drafts.set_text(key, |_| "Look at these".into());
    let previews = Rc::new(RefCell::new(Previews::default()));
    let images = Attachments::new(key, &s.drafts, previews.clone(), &s.scope);
    let receiver = Receiver {
        name: "Claude".into(),
        takes: Some(true),
    };
    let message = take_message(
        key,
        &images,
        &s.comments,
        &previews,
        &receiver,
        "Look at these",
    );
    assert!(message.is_some());
    gate.give(Some(crop()));
    s.runtime.run();
    assert!(!s.drafts.history(key).undo());
    assert!(s.comments.comments_of(key).is_empty());
}

#[test]
fn comments_waiting_in_a_draft_keep_the_chip_visible_while_its_crop_is_being_saved() {
    let s = stand();
    let key = "thread:keeping-crop";
    let saving: Gate<()> = Gate::new();
    *s.crops.hold_write.borrow_mut() = Some(saving.clone());
    s.comments.save_page_comment(
        key,
        None,
        "Check the banner",
        CommentOn::Page(page_spot("https://example.com/", Viewport::Fit)),
        Some(crop()),
    );
    s.runtime.run();
    assert!(
        s.crops
            .log
            .borrow()
            .iter()
            .any(|line| line.starts_with("write"))
    );
    let shown = s.comments.comments_of(key);
    assert_eq!(
        (shown[0].note.as_str(), shown[0].crop.is_none()),
        ("Check the banner", true)
    );
    assert!(s.comments.reading_comment_crops(key));
    saving.give(());
    s.runtime.run();
    assert!(!s.comments.reading_comment_crops(key));
    assert_eq!(
        s.comments.comments_of(key)[0]
            .crop
            .as_ref()
            .and_then(|crop| crop.height),
        Some(80.0)
    );
    // Its picture is named by its place among the comments.
    let crop_name = |at: usize| {
        let crop = s.comments.comments_of(key)[at].crop.clone();
        crop.map(|crop| crop.name)
    };
    assert_eq!(crop_name(0).as_deref(), Some("comment-1.png"));
    let on = CommentOn::Page(page_spot("https://example.com/", Viewport::Fit));
    (s.comments).save_page_comment(key, None, "And the foot", on, Some(crop()));
    s.runtime.run();
    assert_eq!(crop_name(1).as_deref(), Some("comment-2.png"));
}

#[test]
fn comments_waiting_in_a_draft_mark_a_crop_as_gone_when_its_bytes_could_not_be_restored_and_still_send_the_note()
 {
    let s = stand();
    let mut one = without_crop(comment("a", "The note survives"));
    one.crop_id = Some("missing".to_owned());
    s.comments.gather("thread:crop", one);
    s.comments.restart();
    s.comments.load_crops("thread:crop");
    s.runtime.run();
    let read = &s.comments.comments_of("thread:crop")[0];
    assert_eq!(
        (read.crop.is_none(), read.crop_lost, read.note.as_str()),
        (true, true, "The note survives")
    );
    let batch = s.comments.take_comments("thread:crop", false);
    assert!(batch.taken[0].crop_lost);
    assert!(comments_text(&batch.taken, 0, true).contains("The note survives"));
}

// --- a draft kept from before ---------------------------------------------------------------------------------------

#[test]
fn a_draft_kept_from_before_keeps_what_it_can_still_read_of_what_was_saved_and_leaves_the_rest() {
    let s = stand();
    let on = json!({ "kind": "page", "picked": picked_json(), "address": "https://example.com/", "viewport": "fit" });
    let saved = json!([
        { "id": "page", "note": "Keep me", "on": on, "cropId": "crop_1" },
        "not a comment",
        { "id": 1, "note": "No id", "on": on },
        { "id": "no-spot", "note": "Nothing it is on" },
        { "id": "bad-page", "note": "A device no window has", "on": { "kind": "page", "picked": picked_json(), "address": "x", "viewport": "watch" } },
        { "id": "bad-version", "note": "x", "on": { "kind": "canvas", "canvasId": "cnv_1", "name": "n", "title": "t", "version": "2", "anchor": { "kind": "whole" } } },
        { "id": "bad-anchor", "note": "x", "on": { "kind": "canvas", "canvasId": "cnv_1", "name": "n", "title": "t", "version": 2, "anchor": { "kind": "corner" } } },
        { "id": "no-line", "note": "x", "on": { "kind": "diff", "line": "src/pay.ts:2" } },
        { "id": "bad-line", "note": "x", "on": { "kind": "diff", "line": { "path": "src/pay.ts" } } },
        { "id": "elsewhere", "note": "On something this window doesn’t know", "on": { "kind": "terminal" } },
    ]);
    s.saved
        .set("althar.drafts.comments:thread:kept", saved.to_string());
    s.saved.set(
        "althar.drafts.comments:thread:object",
        json!({ "id": "page" }).to_string(),
    );
    s.saved
        .set("althar.drafts.comments:thread:torn", r#"[{"id":"#);
    let kept = s.comments.comments_of("thread:kept");
    assert_eq!(kept.len(), 1);
    let expected = GatheredComment::new(
        "page",
        "Keep me",
        CommentOn::Page(page_spot("https://example.com/", Viewport::Fit)),
    )
    .with_crop_id("crop_1");
    assert_eq!(kept, [expected]);
    assert!(s.comments.comments_of("thread:object").is_empty());
    assert!(s.comments.comments_of("thread:torn").is_empty());
}

fn picked_json() -> serde_json::Value {
    json!({
        "selector": "main > div.banner", "label": "div.banner", "text": "Something went wrong. Try again.",
        "rect": { "x": 24, "y": 124, "width": 592, "height": 56 },
        "font": "15px · 400 · Inter Variable", "colour": "#26262b", "background": "#f6e3e1",
        "page": { "width": 639, "height": 702 },
    })
}

// --- comments on the lines of a change ------------------------------------------------------------------------------

fn line(n: i64) -> GatheredComment {
    diff_line(
        &format!("line-{n}"),
        &format!("Line {n}"),
        "src/pay.ts",
        "new",
        n,
        n,
        0,
        json!([{ "kind": "added", "text": "charge()" }]),
    )
}

#[test]
fn comments_on_the_lines_of_a_change_go_with_a_message_as_many_as_one_takes_those_over_it_and_those_on_pages_waiting_for_the_next()
 {
    let s = stand();
    let key = "thread:lines";
    s.comments.gather(key, comment("page", "On the page"));
    for n in 1..=(LINE_COMMENTS_COUNT as i64 + 2) {
        s.comments.gather(key, line(n));
    }
    let batch = s.comments.take_comments(key, true);
    assert_eq!(batch.taken.len(), LINE_COMMENTS_COUNT);
    assert!(batch.taken.iter().all(GatheredComment::is_diff));
    assert_eq!(
        ids(&s.comments.comments_of(key)),
        [
            "page".to_owned(),
            format!("line-{}", LINE_COMMENTS_COUNT + 1),
            format!("line-{}", LINE_COMMENTS_COUNT + 2)
        ]
    );
    batch.finish(true);
    // Finished once: a second answer changes nothing.
    batch.finish(false);
    assert_eq!(s.comments.comments_of(key).len(), 3);
    // Nothing to take, nothing to finish.
    s.comments.restart();
    s.saved.remove(&format!("althar.drafts.comments:{key}"));
    let none = s.comments.take_comments(key, true);
    assert!(none.taken.is_empty());
    none.finish(false);
    assert!(s.comments.comments_of(key).is_empty());
}

#[test]
fn comments_on_the_lines_of_a_change_come_back_ahead_of_those_waiting_as_their_message_is_taken_back_to_edit_and_go_again_as_it_is_sent()
 {
    let s = stand();
    let key = "thread:lines";
    s.comments.gather(key, line(9));
    let back = s.comments.give_back_lines(
        key,
        &[
            line(1)
                .to_line_comment()
                .unwrap_or_else(|| panic!("a line")),
            line(2)
                .to_line_comment()
                .unwrap_or_else(|| panic!("a line")),
        ],
    );
    let waiting = s.comments.comments_of(key);
    assert_eq!(notes(&waiting), ["Line 1", "Line 2", "Line 9"]);
    assert_eq!(waiting[0].to_line_comment(), line(1).to_line_comment());
    back();
    assert_eq!(notes(&s.comments.comments_of(key)), ["Line 9"]);
}

// --- a comment on a page written again -------------------------------------------------------------------------------

#[test]
fn a_comment_on_a_page_written_again_changes_its_words_alone_where_no_new_picture_was_taken_and_is_nothing_where_it_has_gone()
 {
    let s = stand();
    let key = "thread:again";
    let spot = || CommentOn::Page(page_spot("https://example.com/", Viewport::Fit));
    s.comments
        .save_page_comment(key, None, "First", spot(), None);
    let id = s.comments.comments_of(key)[0].id.clone();
    s.comments
        .save_page_comment(key, Some(&id), "First, again", spot(), None);
    let now = s.comments.comments_of(key);
    assert_eq!(
        (now.len(), now[0].id.as_str(), now[0].note.as_str()),
        (1, id.as_str(), "First, again")
    );
    s.comments
        .save_page_comment(key, Some("gone"), "Lost", spot(), None);
    s.comments.drop_comment(key, "gone");
    assert_eq!(notes(&s.comments.comments_of(key)), ["First, again"]);
}

#[test]
fn a_comment_on_a_page_written_again_takes_its_new_picture_in_place_of_the_old_one_whose_saved_copy_goes()
 {
    let s = stand();
    let key = "thread:again";
    let mut old = without_crop(comment("a", "Old"));
    old.crop_id = Some("crop_old".to_owned());
    old.crop_lost = true;
    s.comments.gather(key, old);
    let mut small = crop();
    (small.width, small.height) = (Some(10.0), Some(10.0));
    s.comments.save_page_comment(
        key,
        Some("a"),
        "New",
        CommentOn::Page(page_spot("https://example.com/", Viewport::Fit)),
        Some(small),
    );
    let first = s.comments.comments_of(key);
    assert_eq!(
        (
            first[0].id.as_str(),
            first[0].note.as_str(),
            first[0].crop.is_none()
        ),
        ("a", "New", true)
    );
    assert_ne!(first[0].crop_id.as_deref(), Some("crop_old"));
    s.runtime.run();
    assert!(s.crops.log.borrow().contains(&"remove crop_old".to_owned()));
    assert_eq!(
        s.comments.comments_of(key)[0]
            .crop
            .as_ref()
            .and_then(|crop| crop.width),
        Some(10.0)
    );
    assert_eq!(
        s.crops
            .log
            .borrow()
            .iter()
            .filter(|line| line.starts_with("write"))
            .count(),
        1
    );
}

// --- a comment's chip and card -----------------------------------------------------------------------------------------

#[test]
fn a_comments_chip_and_card_show_its_crop_small_its_number_and_words_and_every_fact_of_the_element_as_the_lead_gets_it()
 {
    let made = composer_comment(&comment("a", "Say what happened"), 2);
    assert_eq!(
        (
            made.id.as_str(),
            made.n,
            made.note.as_str(),
            made.place.as_str()
        ),
        ("a", 2, "Say what happened", "div.banner")
    );
    assert_eq!(made.status, None);
    assert_eq!(
        made.crop
            .as_ref()
            .map(|crop| (crop.src.as_str(), crop.width, crop.height)),
        Some((crop().src.as_str(), 616.0, 80.0))
    );
    let facts: Vec<(String, String)> = made
        .facts
        .iter()
        .map(|fact| (fact.label.clone(), fact.value.clone()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Element", "div.banner"),
            ("Text", "Something went wrong. Try again."),
            ("Size", "592 × 56"),
            ("Font", "15px · 400 · Inter Variable"),
            ("Colour", "#26262b"),
            ("Background", "#f6e3e1"),
            ("Page", "localhost:5173/refunds at 639 × 702"),
            ("Selector", "main > div.banner"),
        ]
        .map(|(label, value)| (label.to_owned(), value.to_owned()))
    );
}

#[test]
fn a_comments_chip_and_card_say_the_devices_size_a_comment_was_made_at_and_leave_out_words_an_element_hasnt()
 {
    let mut spot = page_spot("https://althar.ai/", Viewport::Phone);
    spot.picked.text = String::new();
    let made = composer_comment(
        &without_crop(GatheredComment::new("a", "Too wide", CommentOn::Page(spot))),
        1,
    );
    assert!(made.crop.is_none());
    assert!(!made.facts.iter().any(|fact| fact.label == "Text"));
    let page = made.facts.iter().find(|fact| fact.label == "Page");
    assert_eq!(
        page.map(|fact| fact.value.as_str()),
        Some("althar.ai at 390 × 844")
    );
}

// --- what the agent reads --------------------------------------------------------------------------------------------------

#[test]
fn what_the_agent_reads_is_the_persons_words_first_then_each_comment_with_what_it_is_on_its_page_and_size_and_which_picture_is_its_crop()
 {
    let mut spot = page_spot("http://localhost:5173/refunds", Viewport::Phone);
    spot.picked.label = "li.refund".into();
    spot.picked.selector = "ul > li.refund".into();
    spot.picked.text = String::new();
    let phone = GatheredComment::new(
        "b",
        "Line the amount up\nwith the header’s.",
        CommentOn::Page(spot),
    )
    .with_crop(crop());
    let said = with_comments(
        "Two things on the refunds page.",
        &[comment("a", "Say what happened."), phone],
        1,
        true,
    );
    assert_eq!(
        said,
        [
            "Two things on the refunds page.",
            "2 comments on pages:",
            &[
                "1. Say what happened.",
                "   - On `div.banner` (“Something went wrong. Try again.”), 592 × 56",
                "   - Selector: `main > div.banner`",
                "   - Page: http://localhost:5173/refunds at 639 × 702",
                "   - Picture 2 of those attached.",
            ]
            .join("\n"),
            &[
                "2. Line the amount up",
                "   with the header’s.",
                "   - On `li.refund`, 592 × 56",
                "   - Selector: `ul > li.refund`",
                "   - Page: http://localhost:5173/refunds at 390 × 844 (phone)",
                "   - Picture 3 of those attached.",
            ]
            .join("\n"),
        ]
        .join("\n\n")
    );
}

#[test]
fn what_the_agent_reads_says_no_picture_where_pictures_dont_go_or_a_comment_has_no_crop_and_is_the_comments_alone_with_no_words()
 {
    let said = with_comments(
        "  ",
        &[
            without_crop(comment("a", "Say what happened.")),
            comment("b", "And this."),
        ],
        0,
        false,
    );
    assert!(said.starts_with("2 comments on pages:"));
    assert!(!said.contains("Picture"));
    assert!(
        comments_text(
            &[without_crop(comment("a", "One.")), comment("b", "Two.")],
            0,
            true
        )
        .contains("Picture 1 of those attached.")
    );
    assert_eq!(with_comments("Just words", &[], 0, true), "Just words");
}

#[test]
fn what_the_agent_reads_gets_the_crops_after_the_persons_own_pictures_by_their_bytes() {
    let mut previews = Previews::default();
    let (sent, pictures) = crops_of(
        &[comment("a", "One."), without_crop(comment("b", "Two."))],
        &mut previews,
    );
    assert_eq!(sent.len(), 1);
    assert!(
        matches!(&sent[0], althar_window::shared::items::images::SentImage::Data { data, name } if data == "AAAA" && name == "comment-1.png")
    );
    assert_eq!(pictures.len(), 1);
    let picture = &pictures[0];
    assert_eq!(picture.digest.as_deref(), Some("a".repeat(64).as_str()));
    assert_eq!(
        (
            picture.media_type.as_str(),
            f64::from(picture.bytes),
            picture.name.as_deref()
        ),
        ("image/png", 3.0, Some("comment-1.png"))
    );
    assert_eq!(
        (picture.width.map(f64::from), picture.height.map(f64::from)),
        (Some(616.0), Some(80.0))
    );
}

// --- a comment on a canvas ----------------------------------------------------------------------------------------------------

fn anchor(value: serde_json::Value) -> CanvasAnchor {
    serde_json::from_value(value).unwrap_or_else(|failed| panic!("an anchor: {failed}"))
}

fn on_canvas(id: &str, note: &str, anchor: CanvasAnchor) -> GatheredComment {
    GatheredComment::new(
        id,
        note,
        CommentOn::Canvas(CanvasSpot {
            canvas_id: "cnv_1".into(),
            name: "sign-in-flow".into(),
            title: "Sign-in flow".into(),
            version: 2.0,
            anchor,
            picked: None,
        }),
    )
}

fn whole() -> CanvasAnchor {
    anchor(json!({ "kind": "whole" }))
}

fn passage() -> GatheredComment {
    on_canvas(
        "b",
        "Say Sign in",
        anchor(json!({ "kind": "passage", "text": "Continue", "heading": "Sign in" })),
    )
}

#[test]
fn a_comment_on_a_canvas_says_where_it_points_the_whole_canvas_the_words_it_is_on_an_area_or_the_element_by_its_label()
 {
    assert_eq!(canvas_place(&whole()), "Whole canvas");
    assert_eq!(
        canvas_place(&anchor(
            json!({ "kind": "passage", "text": "Continue", "heading": null })
        )),
        "“Continue”"
    );
    assert_eq!(
        canvas_place(&anchor(
            json!({ "kind": "area", "x": 0, "y": 0, "width": 0.5, "height": 0.5 })
        )),
        "An area of it"
    );
    assert_eq!(
        canvas_place(&anchor(
            json!({ "kind": "element", "selector": "main > button", "label": "button.continue", "text": "Continue" })
        )),
        "button.continue"
    );
}

#[test]
fn a_comment_on_a_canvas_shows_on_its_chip_and_card_the_canvass_title_its_name_and_version_and_the_words_it_is_on()
 {
    let made = composer_comment(&passage(), 1);
    assert_eq!(
        (
            made.id.as_str(),
            made.n,
            made.note.as_str(),
            made.place.as_str()
        ),
        ("b", 1, "Say Sign in", "Sign-in flow")
    );
    let facts: Vec<(&str, &str)> = made
        .facts
        .iter()
        .map(|fact| (fact.label.as_str(), fact.value.as_str()))
        .collect();
    assert_eq!(facts, [("Canvas", "sign-in-flow v2"), ("On", "Continue")]);
    let whole = composer_comment(&on_canvas("a", "Shorter", whole()), 2);
    let facts: Vec<(&str, &str)> = whole
        .facts
        .iter()
        .map(|fact| (fact.label.as_str(), fact.value.as_str()))
        .collect();
    assert_eq!(facts, [("Canvas", "sign-in-flow v2")]);
}

#[test]
fn a_comment_on_a_canvas_is_sent_for_the_runtime_to_keep_with_the_message_apart_from_those_on_pages_which_a_page_pins()
 {
    let all = [
        on_canvas("a", "Shorter", whole()),
        comment("p", "On the page"),
        passage(),
    ];
    let sent = canvas_comments_of(&all);
    assert_eq!(sent.len(), 2);
    assert_eq!(
        (
            sent[0].canvas_id.as_str(),
            f64::from(sent[0].version),
            sent[0].body.as_str()
        ),
        ("cnv_1", 2.0, "Shorter")
    );
    assert_eq!(sent[0].anchor, whole());
    assert_eq!(sent[1].body, "Say Sign in");
    assert_eq!(
        page_comments_of(&all)
            .iter()
            .map(|one| one.id.as_str())
            .collect::<Vec<_>>(),
        ["p"]
    );
}

fn board_anchor(text: &str, page: bool, board: bool) -> CanvasAnchor {
    let mut value = json!({ "kind": "element", "selector": "main > button.continue", "label": "button.continue", "text": text });
    if page {
        value["page"] = json!("Sign in");
    }
    if board {
        value["board"] = json!("Desktop");
    }
    anchor(value)
}

fn on_board(
    id: &str,
    note: &str,
    anchor: CanvasAnchor,
    picked: Option<Picked>,
    crop: Option<ReadImage>,
) -> GatheredComment {
    let mut one = on_canvas(id, note, anchor);
    if let CommentOn::Canvas(spot) = &mut one.on {
        spot.picked = picked;
    }
    one.crop = crop;
    one
}

#[test]
fn a_comment_on_a_canvas_on_a_part_of_a_board_shows_and_reads_what_the_board_drew_of_it_and_leaves_out_what_it_didnt()
 {
    let part = on_board(
        "e",
        "Bigger",
        board_anchor("Continue", true, true),
        Some(picked()),
        Some(crop()),
    );
    let made = composer_comment(&part, 1);
    assert_eq!(made.place, "button.continue on Desktop");
    assert_eq!(
        made.crop.as_ref().map(|crop| (crop.width, crop.height)),
        Some((616.0, 80.0))
    );
    let facts: Vec<(&str, &str)> = made
        .facts
        .iter()
        .map(|fact| (fact.label.as_str(), fact.value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Canvas", "sign-in-flow v2"),
            ("Board", "Desktop · Sign in"),
            ("Element", "button.continue"),
            ("Text", "Continue"),
            ("Size", "592 × 56"),
            ("Font", "15px · 400 · Inter Variable"),
            ("Colour", "#26262b"),
            ("Background", "#f6e3e1"),
            ("Selector", "main > button.continue"),
        ]
    );
    assert_eq!(
        comments_text(&[part], 1, true),
        [
            "A comment on a canvas:",
            &[
                "1. Bigger",
                "   - On canvas sign-in-flow v2: button.continue on Desktop",
                "   - On `button.continue` (“Continue”), 592 × 56",
                "   - Selector: `main > button.continue`",
                "   - Board: Desktop on the page Sign in, 639 × 702",
                "   - Picture 2 of those attached.",
            ]
            .join("\n"),
        ]
        .join("\n\n")
    );

    // A part with no words, on no board, drawn plainly: only what there is.
    let arrow = anchor(
        json!({ "kind": "element", "selector": "svg > g.arrow", "label": "g.arrow", "text": "" }),
    );
    let plain_picked = Picked {
        font: String::new(),
        colour: String::new(),
        background: String::new(),
        ..picked()
    };
    let plain = on_board(
        "g",
        "Point it right",
        arrow.clone(),
        Some(plain_picked),
        None,
    );
    let made = composer_comment(&plain, 1);
    assert_eq!(made.place, "Sign-in flow");
    let facts: Vec<(&str, &str)> = made
        .facts
        .iter()
        .map(|fact| (fact.label.as_str(), fact.value.as_str()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Canvas", "sign-in-flow v2"),
            ("Element", "g.arrow"),
            ("Size", "592 × 56"),
            ("Selector", "svg > g.arrow")
        ]
    );
    let unmeasured = on_board("g", "Point it right", arrow, None, None);
    assert_eq!(
        comments_text(&[unmeasured], 0, true),
        [
            "A comment on a canvas:",
            &[
                "1. Point it right",
                "   - On canvas sign-in-flow v2: g.arrow",
                "   - On `g.arrow`",
                "   - Selector: `svg > g.arrow`"
            ]
            .join("\n"),
        ]
        .join("\n\n")
    );
}

#[test]
fn a_comment_on_a_canvas_on_a_part_of_a_board_is_read_the_same_after_a_restart_with_what_the_board_drew_of_it()
 {
    let s = stand();
    let key = "thread:board-restart";
    let part = on_board(
        "e",
        "Bigger",
        board_anchor("Go", true, true),
        Some(picked()),
        None,
    );
    s.comments.gather(key, part);
    let before = comments_text(&s.comments.comments_of(key), 0, true);
    assert!(before.contains("Board: Desktop on the page Sign in, 639 × 702"));
    s.comments.restart();
    assert_eq!(comments_text(&s.comments.comments_of(key), 0, true), before);
    assert!(
        matches!(&s.comments.comments_of(key)[0].on, CommentOn::Canvas(spot) if spot.picked == Some(picked()))
    );

    // What the board drew, unreadable as it was kept: the comment stays, without it.
    let torn = json!([{
        "id": "e", "note": "Bigger",
        "on": { "kind": "canvas", "canvasId": "cnv_1", "name": "sign-in-flow", "title": "Sign-in flow", "version": 2,
                "anchor": { "kind": "element", "selector": "main > button.continue", "label": "button.continue", "text": "Go", "page": "Sign in", "board": "Desktop" },
                "picked": { "label": "button" } },
    }]);
    s.saved
        .set("althar.drafts.comments:thread:board-torn", torn.to_string());
    let read = s.comments.comments_of("thread:board-torn");
    assert_eq!(read.len(), 1);
    assert!(matches!(&read[0].on, CommentOn::Canvas(spot) if spot.picked.is_none()));
}

#[test]
fn a_comment_on_a_canvas_is_read_by_the_agent_with_the_canvas_its_version_and_where_it_points_among_those_on_pages()
 {
    assert_eq!(
        comments_text(&[passage()], 0, true),
        [
            "A comment on a canvas:",
            "1. Say Sign in\n   - On canvas sign-in-flow v2: “Continue”"
        ]
        .join("\n\n")
    );
    let said = comments_text(
        &[
            on_canvas("a", "Shorter,\nplease", whole()),
            comment("p", "On the page"),
        ],
        0,
        true,
    );
    assert!(said.starts_with("2 comments:"));
    assert!(said.contains("1. Shorter,\n   please\n   - On canvas sign-in-flow v2: Whole canvas"));
    assert!(said.contains("   - Picture 1 of those attached."));
}

#[test]
fn an_address_is_shown_as_the_bar_shows_it() {
    use althar_window::shared::composer::picked::shown_address;
    assert_eq!(
        shown_address("http://localhost:5173/refunds"),
        "localhost:5173/refunds"
    );
    assert_eq!(shown_address("https://althar.ai/"), "althar.ai");
    assert_eq!(
        shown_address("http://example.com/a?b=1#c"),
        "http://example.com/a?b=1#c"
    );
    assert_eq!(shown_address("about:blank"), "about:blank");
}
