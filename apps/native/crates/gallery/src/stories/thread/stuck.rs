//! `thread/Stuck`: `<Stuck step what said? tried tries? read? output? handOn? onTell? onAgain? primary? fix?
//! onAbandon? onReport? onUndo? defaultResult? headingLevel? text?>`.

use std::rc::Rc;

use althar_kit::{
    css::El,
    primitives::{HeadingLevel, ModelInfo},
};
use althar_kit_thread::{
    part::IntoEl as _,
    stuck::{Stuck, StuckAttempt, StuckHandOn, StuckOutput, StuckWay, StuckWords},
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::fill;

use crate::tree::{Props, Registry};

/// What takes the model picked.
type HandTo = Rc<dyn Fn(ModelInfo, &mut Window, &mut App)>;
/// Opens every model, given what hands the step to the one picked there.
type OnBrowse = Rc<dyn Fn(HandTo, &mut Window, &mut App)>;

const STUCK: &str = "src/thread/Stuck/Stuck.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(STUCK, "Stuck", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
    #[cfg(feature = "composer")]
    registry.local(
        "src/thread/Stuck/Stuck.stories.tsx",
        "HandingOn",
        browsed::handing_on,
    );
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    stuck(props, None).into_el(window, cx)
}

/// The step, as its props say it: `browse` opens every model, in place of the story's own `onBrowse`.
fn stuck(props: &Props, browse: Option<OnBrowse>) -> Stuck {
    // Words, and what sits among them in their line (a path in code).
    let what = fill(El::new(), props.nodes("what"));
    let mut stuck = Stuck::new(props.id(), props.text("step"), what)
        .tried(props.get::<Vec<StuckAttempt>>("tried").unwrap_or_default())
        .text(props.get::<StuckWords>("text").unwrap_or_default());
    if let Some(said) = props.str("said") {
        stuck = stuck.said(said.to_owned());
    }
    if let Some(tries) = props.get::<f64>("tries") {
        stuck = stuck.tries(tries);
    }
    if let Some(read) = props.at("read")
        && let Some(by) = read.get::<ModelInfo>("by")
    {
        let says = read.nodes("says");
        stuck = stuck.read(by, move |p| fill(p, says));
    }
    if let Some(output) = props.get::<StuckOutput>("output") {
        stuck = stuck.output(output);
    }
    if let Some(hand_on) = props.at("handOn") {
        // Handed the model whole, as the story's list has it.
        let whole = hand_on
            .get::<Vec<serde_json::Value>>("models")
            .unwrap_or_default();
        let (on_hand_on, on_browse) = (hand_on.handler("onHandOn"), hand_on.handler("onBrowse"));
        stuck = stuck.hand_on(StuckHandOn {
            models: hand_on.get::<Vec<ModelInfo>>("models").unwrap_or_default(),
            on_hand_on: Rc::new(move |model, _, _| {
                if let Some(on) = &on_hand_on {
                    let id = model.id.to_string();
                    if let Some(model) = whole.iter().find(|one| one["id"] == id.as_str()) {
                        on.call([model]);
                    }
                }
            }),
            on_browse: browse.or_else(|| {
                on_browse.map(|on| {
                    Rc::new(move |_, _: &mut Window, _: &mut App| on.call(())) as OnBrowse
                })
            }),
            count: hand_on.get::<f64>("count"),
        });
    }
    if let Some(on) = props.handler("onTell") {
        stuck = stuck.on_tell(move |note, _, _| on.call(note.to_string()));
    }
    if let Some(on) = props.handler("onAgain") {
        stuck = stuck.on_again(move |_, _| on.call(()));
    }
    if let Some(primary) = props.get::<StuckWay>("primary") {
        stuck = stuck.primary(primary);
    }
    if let Some(fix) = props.at("fix") {
        let on = fix.handler("onFix");
        stuck = stuck.fix(fix.text("label"), move |_, _| {
            if let Some(on) = &on {
                on.call(());
            }
        });
    }
    if let Some(on) = props.handler("onAbandon") {
        stuck = stuck.on_abandon(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onReport") {
        stuck = stuck.on_report(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onUndo") {
        stuck = stuck.on_undo(move |_, _, _| on.call(()));
    }
    if let Some(level) = props.get::<u8>("headingLevel") {
        stuck = stuck.heading_level(match level {
            1 => HeadingLevel::H1,
            2 => HeadingLevel::H2,
            3 => HeadingLevel::H3,
            5 => HeadingLevel::H5,
            6 => HeadingLevel::H6,
            _ => HeadingLevel::H4,
        });
    }
    stuck
}

/// The stories' `HandingOn`: the consumer's wiring, with every model in the browser, where picking one hands it the step.
#[cfg(feature = "composer")]
mod browsed {
    use std::collections::HashMap;

    use althar_kit_composer::model_browser::{ModelBrowser, ModelBrowserProps};
    use gpui_kit::{AnyElement, ParentElement as _, SharedString, Styled as _, div};

    use super::*;
    use crate::stories::composer::{
        model_browser::runtimes,
        model_pick::{effort_for, models},
    };

    /// What is open, and what is pinned: the stories' own pins.
    struct Browsing {
        hand_to: Option<HandTo>,
        pins: Vec<SharedString>,
    }

    pub fn handing_on(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = props.id();
        let kept = window.use_keyed_state((id.clone(), "browsing"), cx, |_, _| Browsing {
            hand_to: None,
            pins: [
                "claude-opus-5",
                "gpt-5.2-codex",
                "claude-sonnet-5",
                "gemini-3-pro",
                "kimi-k2",
            ]
            .map(SharedString::from)
            .to_vec(),
        });
        let rendered = props
            .rendered_props(STUCK)
            .expect("the export's own render of it");
        let open = kept.clone();
        let step = stuck(
            &rendered,
            Some(Rc::new(
                move |hand_to, window: &mut Window, cx: &mut App| {
                    open.update(cx, |kept, _| kept.hand_to = Some(hand_to));
                    window.refresh();
                },
            )),
        );
        let now = kept.read(cx);
        let Some(hand_to) = now.hand_to.clone() else {
            return div().w_full().child(step).into_any_element();
        };
        let away = props.str("away").map(str::to_owned);
        let offered: Vec<ModelInfo> = models()
            .into_iter()
            .filter(|model| model.id != "claude-opus-5" && away.as_deref() != Some(&*model.runtime))
            .collect();
        let (listed, closed, pinned) = (offered.clone(), kept.clone(), kept.clone());
        let browser = ModelBrowser::new(
            (id, "browser"),
            ModelBrowserProps {
                models: offered,
                runtimes: runtimes(),
                pins: now.pins.clone(),
                ..ModelBrowserProps::default()
            },
        )
        .default_effort(|model| effort_for(model, &HashMap::new()))
        .on_close(move |window, cx| {
            closed.update(cx, |kept, _| kept.hand_to = None);
            window.refresh();
        })
        .on_toggle_pin(move |id, window, cx| {
            pinned.update(cx, |kept, _| {
                match kept.pins.iter().position(|pin| *pin == id) {
                    Some(at) => drop(kept.pins.remove(at)),
                    None => kept.pins.push(id),
                }
            });
            window.refresh();
        })
        .on_set_default_effort(|_, _, _, _| {})
        .on_pick(move |id, window, cx| {
            kept.update(cx, |kept, _| kept.hand_to = None);
            if let Some(model) = listed.iter().find(|model| model.id == id) {
                hand_to(model.clone(), window, cx);
            }
            window.refresh();
        });
        div().w_full().child(step).child(browser).into_any_element()
    }
}
