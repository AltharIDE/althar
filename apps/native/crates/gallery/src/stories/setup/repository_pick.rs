//! `setup/RepositoryPick`: `<RepositoryPick repositories picked onPick onAdd? text? />`, and its stories' `Picking`,
//! which keeps what is ticked as a consumer does, in a column 520 wide.

use althar_kit_setup::repository_pick::{RepositoryPick, RepositoryPickProps};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/RepositoryPick/RepositoryPick.tsx";
const STORIES: &str = "src/setup/RepositoryPick/RepositoryPick.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RepositoryPick", repository_pick);
    registry.local(STORIES, "Picking", picking);
}

fn repository_pick(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut pick = RepositoryPick::new(props.id()).props(props.de::<RepositoryPickProps>());
    if let Some(on_pick) = props.handler("onPick") {
        pick = pick.on_pick(move |id, _, _| on_pick.call((id.to_string(),)));
    }
    if let Some(on_add) = props.handler("onAdd") {
        pick = pick.on_add(move |_, _| on_add.call(()));
    }
    pick.into_any_element()
}

/// `Picking`: ticks one at once, and the story hears of it.
fn picking(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let given = props.de::<RepositoryPickProps>();
    let picked = window.use_keyed_state((props.id(), "picked"), cx, |_, _| given.picked.clone());
    let now = picked.read(cx).clone();
    let on_pick = props.handler("onPick");
    let mut pick = RepositoryPick::new(props.id())
        .props(RepositoryPickProps {
            picked: now,
            ..given
        })
        .on_pick(move |id, _, cx| {
            picked.update(cx, |picked, cx| {
                match picked.iter().position(|one| one == id) {
                    Some(at) => {
                        picked.remove(at);
                    }
                    None => picked.push(id.clone()),
                }
                cx.notify();
            });
            if let Some(on_pick) = &on_pick {
                on_pick.call((id.to_string(),));
            }
        });
    if let Some(on_add) = props.handler("onAdd") {
        pick = pick.on_add(move |_, _| on_add.call(()));
    }
    div().w(px(520.)).child(pick).into_any_element()
}
