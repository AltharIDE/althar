//! `chrome/TaskMenu/Move`: `Moving`, the story's own wiring of `<MoveTaskDialog … />` around the composer's model
//! picker, kept to what the worker's agent offers there. The picker is the composer's, so these stories are drawn where
//! the gallery is built with both areas.

use althar_kit::primitives::ModelInfo;
use althar_kit_chrome::task_menu::move_task::MoveTaskDialog;
use althar_kit_composer::model_pick::{ModelPick, ModelPickProps, ModelPickVariant, Opens};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};

use crate::{
    stories::composer::model_pick::models,
    tree::{Props, Registry},
};

const STORIES: &str = "src/chrome/TaskMenu/MoveTask.stories.tsx";

/// `SONNET`'s id (`fixtures/world/models.ts`).
const SONNET: &str = "claude-sonnet-5";

pub fn register(registry: &mut Registry) {
    registry.local(STORIES, "Moving", moving);
}

/// `Moving`: moving to a worker that doesn't offer the lead's model. The picker holds only what the worker's agent
/// offers there, and Move waits for one of them.
fn moving(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let picked = props.get::<bool>("picked").unwrap_or(false);
    let id = props.id();
    let kept = window.use_keyed_state((id.clone(), "picked"), cx, |_, _| {
        picked.then(|| SharedString::from(SONNET))
    });
    let now = kept.read(cx).clone();
    let list = models();
    let find = |id: &str| list.iter().find(|x| x.id.as_ref() == id).cloned();
    let sonnet = find(SONNET).unwrap_or_default();
    // What the worker's Claude Code offers there.
    let offered = vec![sonnet.clone()];
    let model = match &now {
        None => ModelInfo {
            name: "Pick a model".into(),
            ..sonnet.clone()
        },
        Some(id) => find(id).unwrap_or(sonnet),
    };
    let on_effort = props.handler("onEffort");
    let on_browse = props.handler("onBrowse");
    let picker = ModelPick::new(
        (id.clone(), "pick"),
        ModelPickProps {
            model,
            count: Some(offered.len() as f64),
            pinned: offered,
            effort: None,
            default_effort: None,
            owner: "Lead".into(),
            variant: ModelPickVariant::Field,
            placement: Opens::Below,
            ..ModelPickProps::default()
        },
    )
    .on_change(move |next, _, cx| kept.update(cx, |kept, _| *kept = Some(next)))
    .on_effort(move |level, _, _| {
        if let Some(on) = &on_effort {
            on.call([level.to_string()]);
        }
    })
    .on_browse(move |_, _| {
        if let Some(on) = &on_browse {
            on.call(());
        }
    });
    let on_move = props.handler("onMove");
    let on_close = props.handler("onClose");
    let dialog = MoveTaskDialog::new(
        (id, "move"),
        "runner-1",
        "Claude Opus 5",
        picker,
        move |_, _| {
            if let Some(on) = &on_close {
                on.call(());
            }
        },
    )
    .can_move(now.is_some())
    .on_move(move |_, _| {
        if let Some(on) = &on_move {
            on.call(());
        }
    });
    // The dialog is all the story draws, and it is drawn over the page: nothing of it stands in the story's root.
    div().w(px(0.)).h(px(0.)).child(dialog).into_any_element()
}
