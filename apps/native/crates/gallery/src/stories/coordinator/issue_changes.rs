//! `coordinator/IssueChanges`: `<IssueChanges issues note? noteHref? task? state onApply? onDiscard? onAlwaysAtOnce?
//! onAlwaysAsk? />`.

use althar_kit_coordinator::{IssueChanges, IssueChangesProps, IssueChangesState};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/coordinator/IssueChanges/IssueChanges.tsx",
        "IssueChanges",
        issue_changes,
    );
    registry.story("coordinator-issuechanges--applying-folds", applying_folds);
}

/// The story's own render: Apply moves it to applied.
fn applying_folds(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let state =
        window.use_keyed_state((props.id(), "state"), cx, |_, _| IssueChangesState::Pending);
    let mut data = props.de::<IssueChangesProps>();
    data.state = *state.read(cx);
    IssueChanges::new(props.id(), data)
        .on_apply(move |window, cx| {
            state.update(cx, |state, _| *state = IssueChangesState::Applied);
            window.refresh();
        })
        .into_any_element()
}

fn issue_changes(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut changes = IssueChanges::new(props.id(), props.de::<IssueChangesProps>());
    if let Some(on) = props.handler("onApply") {
        changes = changes.on_apply(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDiscard") {
        changes = changes.on_discard(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onAlwaysAtOnce") {
        changes = changes.on_always_at_once(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onAlwaysAsk") {
        changes = changes.on_always_ask(move |_, _| on.call(()));
    }
    changes.into_any_element()
}
