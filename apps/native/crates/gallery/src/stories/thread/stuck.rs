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

const STUCK: &str = "src/thread/Stuck/Stuck.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(STUCK, "Stuck", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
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
            on_browse: on_browse.map(|on| {
                Rc::new(move |_, _: &mut Window, _: &mut App| on.call(()))
                    as Rc<dyn Fn(_, &mut Window, &mut App)>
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
    stuck.into_el(window, cx)
}
