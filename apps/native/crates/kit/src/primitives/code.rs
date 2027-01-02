//! `primitives/Code`: code in running text.

use gpui_kit::{
    AnyElement, App, IntoElement, OverflowWrap, ParentElement, Pixels, Refineable, RenderOnce,
    SharedString, StyleRefinement, Styled, Window, div, line_height_normal, px,
};

use crate::{
    ActiveTheme,
    css::{El, Module, el},
    fonts::Family,
    text::{Typed as _, inline::Span},
    theme::colour,
};

/// Code in running text: a name, a path, a command. A chip of the mono face at 0.88 of the words around it; a long
/// path breaks rather than running past the edge.
///
/// Among words it is a span of their lines ([`Code::span`], in an [`crate::text::inline::Inline`]): it breaks
/// where its line ends and goes on in the next, with its chip on each line it takes, as CSS draws it
/// (`box-decoration-break: clone`). As an element of its own it is one box, with one chip round all its lines.
#[derive(IntoElement)]
pub struct Code {
    children: Vec<AnyElement>,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

static STYLES: Module = Module::new("primitives/Code/Code.module.css");

impl Code {
    /// A block of code that says `words`, as an element of a tree: what holds it adds its own class to it, as a
    /// `className` it is given.
    pub fn el(words: impl Into<SharedString>) -> El {
        el(&STYLES, "code").tag("code").text(words)
    }

    pub fn new() -> Code {
        Code {
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl Code {
    /// The chip as a span of an inline formatting context, among words of `size`: what it holds is set in the
    /// words' own lines.
    pub fn span(size: Pixels, theme: &althar_tokens::Theme) -> Span {
        Span::new()
            .px(px(5.))
            .py(px(1.))
            .rounded(px(4.))
            .bg(colour(theme.chip))
            .family(Family::Mono)
            .text_size(size * 0.88)
            // `font: 0.88em var(--mono)`: the shorthand sets the line height back to `normal` too.
            .line_height(line_height_normal())
            .text_color(colour(theme.t_1))
            .overflow_wrap(OverflowWrap::Anywhere)
            .decoration_cloned()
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
