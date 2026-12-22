//! `foundations/Scrollbars`: what scrolls, drawn by the kit's CSS engine as everything of the app's that scrolls is, with
//! its scrollbars shown (`capture`, as the web's shots of these have them).

use althar_kit::css::El;
use gpui_kit::{AnyElement, App, IntoElement as _, Window};

use crate::tree::{Props, Registry};

/// The stories whose shots have their scrollbars, as `SCROLLBARS_SHOWN` in the web's capture (`capture.ts`) says.
pub const SHOWN: &str = "foundations-scrollbars--";

pub fn register(registry: &mut Registry) {
    registry.story("foundations-scrollbars--shown", shown);
    registry.story("foundations-scrollbars--widths", widths);
    registry.story("foundations-scrollbars--said", said);
}

fn scroller(name: &'static str) -> El {
    El::new()
        .id(name)
        .style("width", "200px")
        .style("height", "140px")
        .style("overflow", "auto")
        .style("background", "var(--n-1)")
        .style("box-shadow", "inset 0 0 0 1px var(--line)")
}

fn held(wide: Option<u32>, tall: u32) -> El {
    let held = El::new()
        .style("height", format!("{tall}px"))
        .style("box-sizing", "border-box")
        .style("border", "4px solid var(--n-4)");
    match wide {
        Some(wide) => held.style("width", format!("{wide}px")),
        None => held,
    }
}

fn row(children: impl IntoIterator<Item = El>) -> AnyElement {
    let row = El::new()
        .style("display", "flex")
        .style("align-items", "flex-start")
        .style("gap", "16px");
    children.into_iter().fold(row, El::child).into_any_element()
}

fn shown(_: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    row([
        scroller("fits").child(held(None, 132)),
        scroller("down").child(held(None, 600)),
        scroller("both").child(held(Some(480), 400)),
        scroller("across")
            .style("height", "auto")
            .child(held(Some(480), 60)),
    ])
}

fn widths(_: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    row(["auto", "thin", "none"].map(|width| {
        scroller(width)
            .style("scrollbar-width", width)
            .child(held(Some(480), 400))
    }))
}

fn said(_: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    row([
        scroller("coloured")
            .style("scrollbar-color", "var(--live) var(--n-3)")
            .child(held(None, 600)),
        scroller("stable")
            .style("scrollbar-gutter", "stable both-edges")
            .child(held(None, 100)),
        scroller("short")
            .style("height", "20px")
            .child(held(None, 600)),
    ])
}
