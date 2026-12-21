//! `thread/AltharLine`: `<AltharLine tone? details? logs?>{children}</AltharLine>`.

use althar_kit::css::El;
use althar_kit_thread::{
    althar_line::{AltharLine, Tone},
    failed_logs::FailedLog,
    part::IntoEl as _,
};
use gpui_kit::{App, IntoElement, Window};

use super::flow::{pieces, put};
use crate::tree::{Props, Registry};

pub const ALTHAR_LINE: &str = "src/thread/AltharLine/AltharLine.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(ALTHAR_LINE, "AltharLine", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let made = pieces(props.nodes("children"), window, cx);
    let mut line = AltharLine::new(props.id(), move |words| put(words, made)).tone(
        match props.str("tone") {
            Some("warning") => Tone::Warning,
            _ => Tone::Info,
        },
    );
    if let Some(logs) = props.get::<Vec<FailedLog>>("logs") {
        line = line.logs(logs);
    }
    if let Some(details) = props.str("details") {
        line = line.details(details.to_owned());
    }
    line.into_el(window, cx)
}
