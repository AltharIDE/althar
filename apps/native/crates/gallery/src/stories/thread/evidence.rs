//! `thread/Evidence`: `<Evidence built? pieces unverified? headingLevel?>`.

use althar_kit::{css::El, primitives::HeadingLevel};
use althar_kit_thread::{
    evidence::{Evidence, EvidencePiece},
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

const EVIDENCE: &str = "src/thread/Evidence/Evidence.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(EVIDENCE, "Evidence", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

fn level(rank: u32) -> HeadingLevel {
    match rank {
        1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut evidence = Evidence::new(
        props.id(),
        props
            .get::<Vec<EvidencePiece>>("pieces")
            .unwrap_or_default(),
    )
    .unverified(
        props
            .get::<Vec<SharedString>>("unverified")
            .unwrap_or_default(),
    );
    if let Some(built) = props.str("built") {
        evidence = evidence.built(built.to_owned());
    }
    if let Some(rank) = props.get::<u32>("headingLevel") {
        evidence = evidence.heading_level(level(rank));
    }
    evidence.into_el(window, cx)
}
