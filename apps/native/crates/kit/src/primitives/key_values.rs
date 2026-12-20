//! `primitives/KeyValues`: a few named values, keys on the left: a description list.

use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Refineable, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, div, px,
};

use crate::{ActiveTheme, theme::colour};

/// A few named values, keys on the left: `KeyValues::new([("Branch", "main".into_any_element())])`. Each pair is a row
/// of the list's two columns, the keys' as wide as `key_width` (90px unless told), the values' the rest.
#[derive(IntoElement)]
pub struct KeyValues {
    items: Vec<(SharedString, AnyElement)>,
    key_width: f32,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl KeyValues {
    pub fn new(items: impl IntoIterator<Item = (SharedString, AnyElement)>) -> KeyValues {
        KeyValues {
            items: items.into_iter().collect(),
            key_width: 90.,
            style: StyleRefinement::default(),
        }
    }

    /// The width of the keys' column, in px.
    pub fn key_width(mut self, width: f32) -> KeyValues {
        self.key_width = width;
        self
    }
}

impl Styled for KeyValues {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for KeyValues {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        // `grid-template-columns: var(--key) 1fr; gap: 5px 14px`: a row of two cells for each pair, as tall as its
        // taller, which a column of rows lays out the same.
        let mut list = div().flex().flex_col().gap(px(5.)).text_size(px(12.5));
        list.style().refine(&self.style);
        list.children(self.items.into_iter().map(|(key, value)| {
            div()
                .flex()
                .gap(px(14.))
                .child(
                    div()
                        .flex_none()
                        .w(px(self.key_width))
                        .text_color(colour(theme.t_3))
                        .child(key),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_color(colour(theme.t_1))
                        .child(value),
                )
        }))
    }
}
