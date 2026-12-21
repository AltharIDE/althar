//! `setup/RepositoryClone`: `<RepositoryClone hosts repositories query chosen where … />`, and its stories'
//! `Choosing`, which keeps what is typed and what is chosen as a consumer does.

use althar_kit_setup::repository_clone::{RepositoryClone, RepositoryCloneProps};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/RepositoryClone/RepositoryClone.tsx";
const STORIES: &str = "src/setup/RepositoryClone/RepositoryClone.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RepositoryClone", |props, _, _| {
        clone(props, props.de::<RepositoryCloneProps>()).into_any_element()
    });
    registry.local(STORIES, "Choosing", choosing);
}

/// The component with the story's handlers.
fn clone(props: &Props, given: RepositoryCloneProps) -> RepositoryClone {
    let mut clone = RepositoryClone::new(props.id(), given);
    if let Some(connecting) = props.node("connecting") {
        clone = clone.connecting(connecting);
    }
    if let Some(on) = props.handler("onRetry") {
        clone = clone.on_retry(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onQuery") {
        clone = clone.on_query(move |query, _, _| on.call([query.to_string()]));
    }
    if let Some(on) = props.handler("onChoose") {
        clone = clone.on_choose(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = props.handler("onConnect") {
        clone = clone.on_connect(move |host, _, _| on.call([host.to_string()]));
    }
    if let Some(on) = props.handler("onWhere") {
        clone = clone.on_where(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClone") {
        clone = clone.on_clone(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onCancel") {
        clone = clone.on_cancel(move |_, _| on.call(()));
    }
    clone
}

fn choosing(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let given = props.de::<RepositoryCloneProps>();
    let kept = window.use_keyed_state((props.id(), "choosing"), cx, |_, _| {
        (given.query.clone(), given.chosen.clone())
    });
    let (query, chosen) = kept.read(cx).clone();
    let (on_query, on_choose) = (props.handler("onQuery"), props.handler("onChoose"));
    let (typed, picked) = (kept.clone(), kept);
    let clone = clone(
        props,
        RepositoryCloneProps {
            query,
            chosen,
            ..given
        },
    )
    .on_query(move |query: &SharedString, window, cx| {
        if let Some(on) = &on_query {
            on.call([query.to_string()]);
        }
        typed.update(cx, |kept, _| kept.0 = query.clone());
        window.refresh();
    })
    .on_choose(move |id: &SharedString, window, cx| {
        if let Some(on) = &on_choose {
            on.call([id.to_string()]);
        }
        picked.update(cx, |kept, _| kept.1 = Some(id.clone()));
        window.refresh();
    });
    div().max_w(px(936.)).child(clone).into_any_element()
}
