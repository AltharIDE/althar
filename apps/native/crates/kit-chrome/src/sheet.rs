//! What the chrome's sheets (the dialogs that ask before something is removed, abandoned, attached or quit) share and
//! the web writes out in each one's CSS module: a handler called with nothing, and the bulleted list of what stays and
//! what goes (`.list`: `display: grid; gap: 6px; margin: 0; padding-left: 18px`, a `ul` of `li`s with their discs).

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, OverflowWrap, ParentElement,
    Role, StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder as _, px,
};

use althar_kit::{ActiveTheme, observe::Observe, theme::colour};

/// Called with nothing: a close, a press, a step back.
pub(crate) type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// `padding-left: 18px`: where each item's words start, its disc hung in the room before them.
const INDENT: f32 = 18.;
/// `gap: 6px`.
const GAP: f32 = 6.;

/// The bullets of a `ul` in the dialog's body, as Chromium draws `list-style: disc` at the body's 13px on 1.55: a disc
/// a third of the font's size across, hung outside the item, its right edge 11px before the words, and its centre
/// 4px above the first line's baseline. Drawn as a shape, as Chromium draws a disc marker, so it is no line of text.
const DISC: f32 = 13. / 3.;
/// From the disc's left edge to the item's.
const DISC_LEFT: f32 = -15.;
/// From the first line's top to the disc's.
const DISC_TOP: f32 = 8.6;

/// A bulleted list: `ul.list` with an `li` for each of `items`, the words of each as the dialog's body sets them.
/// `anywhere`: `overflow-wrap: anywhere`, so a long path or branch breaks rather than running past the edge.
pub(crate) fn bulleted(
    id: impl Into<ElementId>,
    items: impl IntoIterator<Item = AnyElement>,
    anywhere: bool,
    cx: &App,
) -> AnyElement {
    let id: ElementId = id.into();
    let ink = colour(cx.theme().tokens.t_2);
    div()
        .id(id.clone())
        .role(Role::List)
        .flex()
        .flex_col()
        .gap(px(GAP))
        .pl(px(INDENT))
        .when(anywhere, |list| list.overflow_wrap(OverflowWrap::Anywhere))
        .children(items.into_iter().enumerate().map(|(at, item)| {
            div()
                .id(ElementId::NamedInteger("item".into(), at as u64))
                .role(Role::ListItem)
                .relative()
                .min_w(px(0.))
                .child(
                    div()
                        .absolute()
                        .left(px(DISC_LEFT))
                        .top(px(DISC_TOP))
                        .size(px(DISC))
                        .rounded_full()
                        // In the words' colour, as a marker takes its item's `color`: the body's `--t-2`.
                        .bg(ink),
                )
                .child(item)
                .observe()
        }))
        .observe()
        .into_any_element()
}
