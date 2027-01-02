//! `thread/ModelMove`: `<ModelMove from to plan percent window resetsAt kept onKeep? onUndo? busy? />`, and the
//! stories' own `KeptLine` and `KeepingLine`, which hold `kept` in a state of their own, as their `useState` does.

use althar_kit::css::El;
use althar_kit_thread::{model_move::ModelMove, part::IntoEl as _};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

pub const MODEL_MOVE: &str = "src/thread/ModelMove/ModelMove.tsx";
const STORIES: &str = "src/thread/ModelMove/ModelMove.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODEL_MOVE, "ModelMove", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    registry.local(STORIES, "KeptLine", |props, window, cx| {
        stateful(props, true, window, cx)
    });
    registry.local(STORIES, "KeepingLine", |props, window, cx| {
        stateful(props, false, window, cx)
    });
}

fn line(props: &Props) -> ModelMove {
    ModelMove::new(
        props.id(),
        props.text("from"),
        props.text("to"),
        props.text("plan"),
        props.f32("percent").unwrap_or_default() as f64,
        props.text("window"),
    )
    .resets_at(props.str("resetsAt").map(str::to_owned))
    .busy(props.bool("busy"))
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut line = line(props).kept(props.bool("kept"));
    if let Some(keep) = props.handler("onKeep") {
        line = line.on_keep(move |_, _| keep.call(()));
    }
    if let Some(undo) = props.handler("onUndo") {
        line = line.on_undo(move |_, _| undo.call(()));
    }
    line.into_el(window, cx)
}

/// `const [kept, setKept] = useState(initial)`, Keep setting it and Undo clearing it (`KeptLine` has no Keep).
fn stateful(props: &Props, initial: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let kept = window.use_keyed_state((props.id(), "kept"), cx, move |_, _| initial);
    let now = *kept.read(cx);
    let undo = kept.clone();
    let mut line = line(props).kept(now).on_undo(move |_, cx| {
        undo.update(cx, |kept, cx| {
            *kept = false;
            cx.notify();
        })
    });
    if !initial {
        line = line.on_keep(move |_, cx| {
            kept.update(cx, |kept, cx| {
                *kept = true;
                cx.notify();
            })
        });
    }
    line.into_el(window, cx).into_any_element()
}
