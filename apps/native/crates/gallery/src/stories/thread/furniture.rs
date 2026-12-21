//! `thread/Furniture`: `<ThreadDivider icon details? action? onAction?>`, `<Interrupted />`, `<Restarted checking? />`,
//! `<LimitMoved what to? runtime resets project />`, `<ThreadEmpty kicker? title headingLevel?>`,
//! `<ModelSwap to note? />`, `<LeadLine model why />` and `<JumpToLatest count? onJump />`.

use althar_kit::{
    css::El,
    foundations::IconName,
    primitives::{HeadingLevel, ModelInfo},
};
use althar_kit_thread::{
    furniture::{
        Interrupted, JumpToLatest, LeadLine, LimitMoved, ModelSwap, Restarted, ThreadDivider,
        ThreadEmpty,
    },
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::{pieces, put};
use crate::tree::{Props, Registry};

const MODULE: &str = "src/thread/Furniture/Furniture.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "ThreadDivider", |props, window, cx| {
        divider(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "Interrupted", |props, window, cx| {
        interrupted(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "Restarted", |props, window, cx| {
        restarted(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "LimitMoved", |props, window, cx| {
        limit_moved(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "ThreadEmpty", |props, window, cx| {
        empty(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "ModelSwap", |props, window, cx| {
        swap(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "LeadLine", |props, window, cx| {
        lead(props, window, cx).into_any_element()
    });
    registry.component(MODULE, "JumpToLatest", |props, window, cx| {
        jump(props, window, cx).into_any_element()
    });
}

pub fn divider(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let made = pieces(props.nodes("children"), window, cx);
    let mut line = ThreadDivider::new(
        props.id(),
        props.get::<IconName>("icon").unwrap_or(IconName::Corner),
        move |said| put(said, made),
    );
    if let Some(details) = props.str("details") {
        line = line.details(details.to_owned());
    }
    if let Some(action) = props.str("action") {
        let on = props.handler("onAction");
        line = line.action(action.to_owned(), move |_, _| {
            if let Some(on) = &on {
                on.call(());
            }
        });
    }
    line.into_el(window, cx)
}

pub fn interrupted(_: &Props, window: &mut Window, cx: &mut App) -> El {
    Interrupted.into_el(window, cx)
}

pub fn restarted(props: &Props, window: &mut Window, cx: &mut App) -> El {
    Restarted::new(props.id())
        .checking(props.bool("checking"))
        .into_el(window, cx)
}

pub fn limit_moved(props: &Props, window: &mut Window, cx: &mut App) -> El {
    LimitMoved::new(
        props.id(),
        props.text("what"),
        props.text("runtime"),
        props.text("resets"),
        props.text("project"),
    )
    .to(props.get::<ModelInfo>("to"))
    .into_el(window, cx)
}

pub fn empty(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let made = pieces(props.nodes("children"), window, cx);
    let has = !made.is_empty();
    let mut empty = ThreadEmpty::new(props.id(), props.text("title"))
        .kicker(props.str("kicker").map(str::to_owned));
    if has {
        empty = empty.children(move |words| put(words, made));
    }
    if let Some(level) = props.f32("headingLevel") {
        empty = empty.heading_level(match level as u32 {
            1 => HeadingLevel::H1,
            3 => HeadingLevel::H3,
            4 => HeadingLevel::H4,
            5 => HeadingLevel::H5,
            6 => HeadingLevel::H6,
            _ => HeadingLevel::H2,
        });
    }
    empty.into_el(window, cx)
}

pub fn swap(props: &Props, window: &mut Window, cx: &mut App) -> El {
    ModelSwap::new(props.id(), props.get::<ModelInfo>("to").unwrap_or_default())
        .note(props.str("note").map(str::to_owned))
        .into_el(window, cx)
}

pub fn lead(props: &Props, window: &mut Window, cx: &mut App) -> El {
    LeadLine::new(
        props.id(),
        props.get::<ModelInfo>("model").unwrap_or_default(),
        props.text("why"),
    )
    .into_el(window, cx)
}

pub fn jump(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let on = props.handler("onJump");
    JumpToLatest::new(props.id(), move |_, _| {
        if let Some(on) = &on {
            on.call(());
        }
    })
    .count(props.f32("count").map(|count| count as u32))
    .into_el(window, cx)
}
