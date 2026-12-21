//! `thread/ReviewDraft`: `<ReviewDraft mark source repository number title author outside? drafter? as? summary
//! summaryView? comments suggested verdict state error? review? onVerdict? onKeep? onChange? onPost? onPostFromNow?
//! onDiscard? onReach? saving? />`.
//!
//! Two of its stories keep the draft themselves, and write a handler of their own where the others pass a mock:
//! `Kept` (Saving), which takes 200 ms to save what the form gives it, and `Poster` (PostedFromTheCard,
//! DiscardedFromTheCard), which posts it in 200 ms or throws it away. What each holds is kept here from frame to
//! frame, as their `useState`s and timeouts have it.
//!
//! InTheConversation draws the lead's words in a `Turn` (`thread/Turn`), which isn't in this tree yet: `turn` here
//! stands in for it, with Turn's element tree on Turn's own module, for what the story uses of it (a voice, when, and
//! what it said), until thread-flow's `Turn` lands.

use std::time::Duration;

use althar_kit::{
    css::{Module, el},
    foundations::vocabulary::ReviewDraftState,
};
use althar_kit_thread::review_draft::{ReviewDraft, ReviewDraftEdit, ReviewDraftProps};
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, Role, SharedString,
    StatefulInteractiveElement as _, Window, div,
};

use crate::tree::{Props, Registry};

/// Turn's module, which the stand-in is drawn on.
static TURN: Module = Module::new("thread/Turn/Turn.module.css");

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/thread/ReviewDraft/ReviewDraft.tsx",
        "ReviewDraft",
        review_draft,
    );
    registry.component("src/thread/Turn/Turn.tsx", "Turn", turn);
}

/// How long `Kept`'s save and `Poster`'s post take.
const TAKES: Duration = Duration::from_millis(200);

/// What `Kept` holds: the draft as it was last saved, and whether a save is under way.
#[derive(Default)]
struct Kept {
    saved: Option<ReviewDraftEdit>,
    saving: bool,
}

/// Sets what a story holds once `TAKES` has passed.
fn later<T: 'static>(
    held: &Entity<T>,
    window: &mut Window,
    cx: &mut App,
    set: impl FnOnce(&mut T) + 'static,
) {
    let held = held.downgrade();
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(TAKES).await;
            let Some(held) = held.upgrade() else { return };
            let _ = cx.update(|window, cx| {
                held.update(cx, |held, cx| {
                    set(held);
                    cx.notify();
                });
                window.refresh();
            });
        })
        .detach();
}

fn review_draft(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut given = props.de::<ReviewDraftProps>();
    let own = |name: &str| props.function(name).is_some_and(|function| !function.mock);
    let kept = own("onChange")
        .then(|| window.use_keyed_state((props.id(), "kept"), cx, |_, _| Kept::default()));
    let poster = own("onPost").then(|| {
        window.use_keyed_state((props.id(), "posted"), cx, |_, _| ReviewDraftState::Pending)
    });
    // `Kept` draws what was saved as plain text: its views go with the first save.
    let mut plain = false;
    if let Some(kept) = &kept {
        let kept = kept.read(cx);
        given.saving = kept.saving;
        if let Some(saved) = &kept.saved {
            plain = true;
            given.summary = saved.summary.clone();
            for comment in &mut given.comments {
                if let Some(edited) = saved.comments.iter().find(|one| one.id == comment.id) {
                    comment.body = edited.body.clone();
                }
            }
        }
    }
    if let Some(poster) = &poster {
        given.state = *poster.read(cx);
    }
    let mut draft = ReviewDraft::new(props.id(), given);
    if !plain {
        if let Some(view) = props.node("summaryView") {
            draft = draft.summary_view(view);
        }
        for comment in props.list("comments") {
            if let (Some(id), Some(view)) = (comment.str("id"), comment.node("bodyView")) {
                draft = draft.body_view(SharedString::from(id.to_owned()), view);
            }
        }
    }
    if let Some(on) = props.handler("onVerdict") {
        draft = draft.on_verdict(move |verdict, _, _| on.call(verdict));
    }
    if let Some(on) = props.handler("onKeep") {
        draft = draft.on_keep(move |id, kept, _, _| on.call((id.clone(), kept)));
    }
    if let Some(on) = props.handler("onChange") {
        draft = draft.on_change(move |edit, window, cx| {
            on.call(edit);
            let Some(kept) = &kept else { return };
            kept.update(cx, |kept, cx| {
                kept.saving = true;
                cx.notify();
            });
            let edit = edit.clone();
            later(kept, window, cx, move |kept| {
                kept.saved = Some(edit);
                kept.saving = false;
            });
        });
    }
    if let Some(on) = props.handler("onPost") {
        let poster = poster.clone();
        draft = draft.on_post(move |window, cx| {
            on.call(());
            let Some(poster) = &poster else { return };
            poster.update(cx, |state, cx| {
                *state = ReviewDraftState::Posting;
                cx.notify();
            });
            later(poster, window, cx, |state| {
                *state = ReviewDraftState::Posted
            });
        });
    }
    if let Some(on) = props.handler("onPostFromNow") {
        draft = draft.on_post_from_now(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDiscard") {
        draft = draft.on_discard(move |_, cx| {
            on.call(());
            if let Some(poster) = &poster {
                poster.update(cx, |state, cx| {
                    *state = ReviewDraftState::Discarded;
                    cx.notify();
                });
            }
        });
    }
    if let Some(on) = props.handler("onReach") {
        draft = draft.on_reach(move |_, _| on.call(()));
    }
    draft.into_any_element()
}

/// `thread/Turn` until thread-flow's `Turn` lands: a voice's turn, with its name line and what it said.
fn turn(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let voice = props.text("voice");
    let mut head = el(&TURN, "head")
        .tag("header")
        .child(el(&TURN, "who").tag("span").text(voice.clone()));
    if let Some(at) = props.str("at") {
        head = head.child(el(&TURN, "at").tag("span").text(at.to_owned()));
    }
    let mut turn = el(&TURN, "turn")
        .tag("article")
        .attr("data-arrivals", "")
        .attr("data-turn", "")
        .on(div().id(props.id()).role(Role::Article).aria_label(voice))
        .observed()
        .child(head);
    for node in props.nodes("children") {
        turn = match node.text() {
            Some(text) => turn.text(text),
            None => turn.element(node),
        };
    }
    turn.into_any_element()
}
