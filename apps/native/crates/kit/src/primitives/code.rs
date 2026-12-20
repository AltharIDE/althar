//! `primitives/Code`: code in running text.

use gpui_kit::{
    AnyElement, App, IntoElement, OverflowWrap, ParentElement, Refineable, RenderOnce,
    StyleRefinement, Styled, Window, div, px,
};

use crate::{ActiveTheme, fonts::Family, text::Typed as _, theme::colour};

/// Code in running text: a name, a path, a command. A chip of the mono face at 0.88 of the words around it; a long
/// path breaks rather than running past the edge.
///
/// CSS draws the chip on each line a code that wraps takes (`box-decoration-break: clone`); a GPUI box is one box, so a
/// code that wraps has one chip round all its lines, and a code among words sits in the line as a box of its own (the
/// gallery lays a line's boxes in a row).
#[derive(IntoElement)]
pub struct Code {
    children: Vec<AnyElement>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl Code {
    pub fn new() -> Code {
        Code {
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl Default for Code {
    fn default() -> Code {
        Code::new()
    }
}

impl ParentElement for Code {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Code {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Code {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        // `font: 0.88em var(--mono)`: the shorthand sets the line height back to `normal` too.
        let size = window.text_style().font_size.to_pixels(window.rem_size()) * 0.88;
        let mut code = div()
            .px(px(5.))
            .py(px(1.))
            .rounded(px(4.))
            .bg(colour(theme.chip))
            .family(Family::Mono)
            .text_size(size)
            .text_color(colour(theme.t_1))
            .overflow_wrap(OverflowWrap::Anywhere);
        code.style().refine(&self.style);
        code.children(self.children)
    }
}
