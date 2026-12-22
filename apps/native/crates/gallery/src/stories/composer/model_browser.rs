//! `composer/ModelBrowser`: `<ModelBrowser models runtimes value pins defaultEffort onPick onClose onTogglePin
//! onSetDefaultEffort … />`, and the stories' own `Example` (a consumer's wiring: your pins and default efforts, the
//! model in use, a button that opens it) and `Blocking` (the models a consumer keeps switched off).

use std::collections::HashMap;

use althar_kit::primitives::{Button, ModelInfo};
use althar_kit_composer::model_browser::{
    ModelBrowser, ModelBrowserProps, ModelBrowserWords, RuntimeInfo,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};
use serde::Deserialize as _;

use super::model_pick::{DEFAULT_PINS, effort_for, models};
use crate::tree::{Props, Registry};

const STORIES: &str = "src/composer/ModelBrowser/ModelBrowser.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/composer/ModelBrowser/ModelBrowser.tsx",
        "ModelBrowser",
        model_browser,
    );
    registry.local(STORIES, "Example", example);
    registry.local(STORIES, "Blocking", blocking);
}

/// The demo's runtimes (`fixtures/world/models.ts`' `RUNTIMES`).
pub fn runtimes() -> Vec<RuntimeInfo> {
    let list = crate::data::Data::new()
        .fixture("world/models#/RUNTIMES")
        .expect("the demo's runtimes: run `bun run stories`");
    Vec::<RuntimeInfo>::deserialize(&list).expect("the demo's runtimes read as runtimes")
}

/// What a story's `ModelBrowser` is given as data, and the handlers it is given as functions.
pub fn model_browser(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let de = props.de::<ModelBrowserProps>();
    // The stories' own `defaultEffort` is a function the export can't carry: `effortFor`, or, in the stories of
    // OpenCode's models (the only ones with that runtime), `() => 'high'`, which matches no level of the others.
    let high = de.models.iter().any(|model| model.runtime == "opencode");
    let mut browser = ModelBrowser::new(props.id(), de).default_effort(move |model| match high {
        true => Some("high".into()),
        false => effort_for(model, &HashMap::new()),
    });
    if let Some(on) = props.handler("onPick") {
        browser = browser.on_pick(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onClose") {
        browser = browser.on_close(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTogglePin") {
        browser = browser.on_toggle_pin(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onToggleBlocked") {
        browser = browser.on_toggle_blocked(move |id, _, _| on.call(id.to_string()));
    }
    if let Some(on) = props.handler("onSetDefaultEffort") {
        browser = browser.on_set_default_effort(move |id, level, _, _| {
            on.call((id.to_string(), level.to_string()))
        });
    }
    if let Some(on) = props.handler("onConnect") {
        browser = browser.on_connect(move |_, _| on.call(()));
    }
    if let Some(on) = props
        .at("failed")
        .and_then(|failed| failed.handler("retry"))
    {
        browser = browser.on_retry(move |_, _| on.call(()));
    }
    browser.into_any_element()
}

/// What the Example keeps: whether it is open, the model in use, your pins and your default efforts.
#[derive(Clone)]
struct Kept {
    open: bool,
    model: SharedString,
    pins: Vec<SharedString>,
    efforts: HashMap<SharedString, SharedString>,
}

/// `Example`: a button that opens the browser, which starts open. Picking a model uses it and closes the browser.
fn example(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let kept = window.use_keyed_state(id.clone(), cx, |_, _| Kept {
        open: true,
        model: "claude-opus-5".into(),
        pins: DEFAULT_PINS.iter().map(|pin| (*pin).into()).collect(),
        efforts: HashMap::new(),
    });
    let now = kept.read(cx).clone();
    let list = props.get::<Vec<ModelInfo>>("models").unwrap_or_else(models);
    let browse = {
        let kept = kept.clone();
        Button::new(
            (id.clone(), "browse"),
            format!("Browse models ({})", now.model),
        )
        .on_click(move |_, _, cx| kept.update(cx, |kept, _| kept.open = true))
    };
    // The web's is a fragment, whose one element in the page is the button: as wide as it is.
    let mut out = div().absolute().top_0().left_0().child(browse);
    if now.open {
        let efforts = now.efforts.clone();
        let mut browser = ModelBrowser::new(
            (id.clone(), "browser"),
            ModelBrowserProps {
                models: list,
                runtimes: runtimes(),
                value: now.model.clone(),
                pins: now.pins.clone(),
                text: ModelBrowserWords {
                    search: Some("Models for the lead".into()),
                    ..ModelBrowserWords::default()
                },
                ..ModelBrowserProps::default()
            },
        )
        .default_effort(move |model| effort_for(model, &efforts));
        let (close, pick, pin, effort) = (kept.clone(), kept.clone(), kept.clone(), kept);
        browser = browser
            .on_close(move |window, cx| {
                close.update(cx, |kept, _| kept.open = false);
                window.refresh();
            })
            .on_pick(move |id, window, cx| {
                pick.update(cx, |kept, _| {
                    kept.model = id;
                    kept.open = false;
                });
                window.refresh();
            })
            .on_toggle_pin(move |id, window, cx| {
                pin.update(cx, |kept, _| {
                    match kept.pins.iter().position(|p| *p == id) {
                        Some(at) => {
                            kept.pins.remove(at);
                        }
                        None => kept.pins.push(id),
                    }
                });
                window.refresh();
            })
            .on_set_default_effort(move |id, level, window, cx| {
                effort.update(cx, |kept, _| {
                    kept.efforts.insert(id, level);
                });
                window.refresh();
            });
        if let Some(on) = props.handler("onConnect") {
            browser = browser.on_connect(move |_, _| on.call(()));
        }
        out = out.child(browser);
    }
    out.into_any_element()
}

/// `Blocking`: the models a consumer keeps switched off, `GPT-5.2 Codex` to begin with.
fn blocking(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let blocked = window.use_keyed_state(id.clone(), cx, |_, _| {
        vec![SharedString::from("gpt-5.2-codex")]
    });
    let now = blocked.read(cx).clone();
    let toggle = blocked.clone();
    ModelBrowser::new(
        (id, "browser"),
        ModelBrowserProps {
            models: models(),
            runtimes: runtimes(),
            value: "claude-opus-5".into(),
            blocked: now,
            ..ModelBrowserProps::default()
        },
    )
    .default_effort(|model| effort_for(model, &HashMap::new()))
    .on_toggle_blocked(move |id, window, cx| {
        toggle.update(cx, |blocked, _| {
            match blocked.iter().position(|b| *b == id) {
                Some(at) => {
                    blocked.remove(at);
                }
                None => blocked.push(id),
            }
        });
        window.refresh();
    })
    .into_any_element()
}
