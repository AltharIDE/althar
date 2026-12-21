//! `composer/ModelPick`: `<ModelPick model pinned effort defaultEffort owner onChange onEffort … />`.

use std::{collections::HashMap, rc::Rc};

use althar_kit::primitives::ModelInfo;
use althar_kit_composer::model_pick::{ModelPick, ModelPickProps};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};
use serde::Deserialize as _;

use crate::tree::{Props, Registry};

const STORIES: &str = "src/composer/ModelPick/ModelPick.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/ModelPick/ModelPick.tsx",
        "ModelPick",
        model_pick,
    );
    registry.local(STORIES, "Example", example);
}

/// The demo's models (`fixtures/world/models.ts`' `MODEL_LIST`), as the export wrote them (`bun run stories`).
pub fn models() -> Vec<ModelInfo> {
    let list = crate::data::Data::new()
        .fixture("world/models#/MODEL_LIST")
        .expect("the demo's models: run `bun run stories`");
    Vec::<ModelInfo>::deserialize(&list).expect("the demo's models read as models")
}

/// The pins a consumer starts with (`DEFAULT_PINS`).
pub const DEFAULT_PINS: [&str; 3] = ["claude-opus-5", "gpt-5.2-codex", "claude-sonnet-5"];

/// A model's default effort (`effortFor`): yours if you set one, else High where the runtime has it, else its top.
pub fn effort_for(
    x: &ModelInfo,
    mine: &HashMap<SharedString, SharedString>,
) -> Option<SharedString> {
    if let Some(set) = mine.get(&x.id).filter(|set| x.efforts.contains(set)) {
        return Some(set.clone());
    }
    if x.efforts.iter().any(|level| level == "High") {
        return Some("High".into());
    }
    x.efforts.last().cloned()
}

/// What the Example keeps: the model in use, the effort this conversation moved to, and your default efforts.
#[derive(Clone, Default)]
struct Kept {
    id: SharedString,
    effort: Option<SharedString>,
    efforts: HashMap<SharedString, SharedString>,
}

/// `Example`: a consumer's wiring, your pins and defaults, the effort this conversation moved to. Browsing every model
/// opens `ModelBrowser` on the web; here it is recorded, as no story's play browses.
fn example(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let initial: SharedString = props
        .get::<String>("initial")
        .unwrap_or_else(|| "claude-opus-5".into())
        .into();
    let open = props.get::<bool>("open").unwrap_or(false);
    let browse = props.handler("onBrowse");
    let pick = wired(props.id(), initial, open, Some(browse), window, cx);
    // Inline-level, as the web's button lies in the line of the story's block: as wide as it is.
    div().flex().child(pick).into_any_element()
}

/// The Composer stories' `Picker`: the same wiring, with nothing to browse.
pub fn picker(id: gpui_kit::ElementId, window: &mut Window, cx: &mut App) -> AnyElement {
    wired(id, "claude-opus-5".into(), false, None, window, cx).into_any_element()
}

/// A consumer's wiring of a picker: your pins and defaults, and the effort this conversation moved to.
fn wired(
    id: gpui_kit::ElementId,
    initial: SharedString,
    open: bool,
    // `Some` where the consumer opens every model (its handler, if the story records it); `None` for no such row.
    browse: Option<Option<crate::tree::Handler>>,
    window: &mut Window,
    cx: &mut App,
) -> ModelPick {
    let kept = window.use_keyed_state(id.clone(), cx, |_, _| Kept {
        id: initial,
        ..Kept::default()
    });
    let now = kept.read(cx).clone();
    let list = models();
    let find = |id: &str| {
        list.iter()
            .find(|x| x.id.as_ref() == id)
            .cloned()
            .unwrap_or_default()
    };
    let current = find(&now.id);
    let default = effort_for(&current, &now.efforts);
    let pinned: Vec<ModelInfo> = DEFAULT_PINS.iter().map(|id| find(id)).collect();
    let pick_props = ModelPickProps {
        model: current,
        pinned,
        effort: now.effort.clone().or(default.clone()),
        default_effort: default,
        owner: "Lead".into(),
        default_open: open,
        count: Some(list.len() as f64),
        ..ModelPickProps::default()
    };
    let (change, effort, make_default) = (kept.clone(), kept.clone(), kept);
    let browse = browse.map(Rc::new);
    let mut pick = ModelPick::new((id, "pick"), pick_props)
        .on_change(move |next, _, cx| {
            change.update(cx, |kept, _| {
                kept.id = next;
                kept.effort = None;
            });
        })
        .on_effort(move |level, _, cx| effort.update(cx, |kept, _| kept.effort = Some(level)))
        .on_make_default(move |level, _, cx| {
            make_default.update(cx, |kept, _| {
                let id = kept.id.clone();
                kept.efforts.insert(id, level);
            })
        });
    if let Some(browse) = browse {
        pick = pick.on_browse(move |_, _| {
            if let Some(on) = browse.as_ref() {
                on.call(());
            }
        });
    }
    pick
}

pub fn model_pick(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let de = props.de::<ModelPickProps>();
    let runtime = de.model.runtime.clone();
    let mut pick = ModelPick::new(props.id(), de);
    if let Some(on) = props.handler("onChange") {
        pick = pick.on_change(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onEffort") {
        pick = pick.on_effort(move |level, _, _| on.call(level.to_string()));
    }
    if let Some(on) = props.handler("onMakeDefault") {
        pick = pick.on_make_default(move |level, _, _| on.call(level.to_string()));
    }
    if let Some(on) = props.handler("onBrowse") {
        pick = pick.on_browse(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTeam") {
        pick = pick.on_team(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onRemove") {
        pick = pick.on_remove(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpenChange") {
        pick = pick.on_open_change(move |open, _, _| on.call(open));
    }
    if let Some(confirm) = props.handler("confirm") {
        // The story's own function, which the export can't carry: a model of another runtime hands the conversation
        // over, and asks first (`ModelPick.stories.tsx`, HandingOver).
        pick = pick.confirm(move |x| {
            confirm.call(x.id.to_string());
            (x.runtime != runtime).then(|| {
                SharedString::from("Codex takes over from a brief; Claude Code’s turn stops.")
            })
        });
    }
    pick.into_any_element()
}
