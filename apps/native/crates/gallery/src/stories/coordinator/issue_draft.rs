//! `coordinator/IssueDraft`: `<IssueDraft mark source container title body labels … state onFile? onChange?
//! onDiscard? onAlwaysAtOnce? onAlwaysAsk? />`, and the stories' own `Filer` and `Kept`, which move it on.

use std::time::Duration;

use althar_kit_coordinator::{
    FiledIssue, IssueDraft, IssueDraftEdit, IssueDraftProps, IssueDraftState,
};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/coordinator/IssueDraft/IssueDraft.tsx";
const STORIES: &str = "src/coordinator/IssueDraft/IssueDraft.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "IssueDraft", issue_draft);
    registry.local(STORIES, "Filer", filer);
    registry.local(STORIES, "Kept", kept);
}

fn issue_draft(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut draft = IssueDraft::new(props.id(), props.de::<IssueDraftProps>());
    if let Some(on) = props.handler("onFile") {
        draft = draft.on_file(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onChange") {
        draft = draft.on_change(move |edit, _, _| on.call(said(edit)));
    }
    if let Some(on) = props.handler("onDiscard") {
        draft = draft.on_discard(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onAlwaysAtOnce") {
        draft = draft.on_always_at_once(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onAlwaysAsk") {
        draft = draft.on_always_ask(move |_, _| on.call(()));
    }
    draft.into_any_element()
}

fn said(edit: &IssueDraftEdit) -> serde_json::Value {
    serde_json::json!({
        "title": edit.title.as_ref(),
        "body": edit.body.as_ref(),
        "labels": edit.labels.iter().map(AsRef::<str>::as_ref).collect::<Vec<_>>(),
    })
}

/// Filed or discarded from the card, a moment after File is pressed.
fn filer(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state((props.id(), "filer"), cx, |_, _| IssueDraftState::Pending);
    let mut data = props.de::<IssueDraftProps>();
    data.state = *state.read(cx);
    data.issue = Some(FiledIssue {
        key: "KES-244".into(),
        href: "https://linear.app/kestrel/issue/KES-244".into(),
    });
    let discard = state.clone();
    IssueDraft::new(props.id(), data)
        .on_file(move |window, cx| {
            state.update(cx, |state, _| *state = IssueDraftState::Filing);
            window.refresh();
            let state = state.clone();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    let _ = cx.update(|window, cx| {
                        state.update(cx, |state, _| *state = IssueDraftState::Filed);
                        window.refresh();
                    });
                })
                .detach();
        })
        .on_change(|_, _, _| {})
        .on_discard(move |window, cx| {
            discard.update(cx, |state, _| *state = IssueDraftState::Discarded);
            window.refresh();
        })
        .into_any_element()
}

/// Its owner saves an edit a moment after it is sent.
fn kept(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let store = window.use_keyed_state((props.id(), "kept-draft"), cx, |_, _| {
        None::<(IssueDraftEdit, bool)>
    });
    let mut data = props.de::<IssueDraftProps>();
    if let Some((edit, saving)) = store.read(cx).clone() {
        data.saving = saving;
        if !saving {
            data.title = edit.title;
            data.body = edit.body;
            data.labels = edit.labels;
        }
    }
    let saved = props.handler("onSaved");
    IssueDraft::new(props.id(), data)
        .on_change(move |edit, window, cx| {
            if let Some(saved) = &saved {
                saved.call(said(edit));
            }
            let edit = edit.clone();
            store.update(cx, |store, _| *store = Some((edit, true)));
            window.refresh();
            let store = store.clone();
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    let _ = cx.update(|window, cx| {
                        store.update(cx, |store, _| {
                            if let Some((_, saving)) = store {
                                *saving = false;
                            }
                        });
                        window.refresh();
                    });
                })
                .detach();
        })
        .on_file(|_, _| {})
        .on_discard(|_, _| {})
        .into_any_element()
}
