//! `composer/PickedWords`: the words written, drawn over the field letter for letter, with each pick in them (a skill
//! after `/`) as a chip. The field's own text goes clear under it, and its caret and selection stay the field's. A chip
//! is only drawn, its letters where the field has them, so it never moves a word: its padding is a ring that takes no
//! room.

use std::ops::Range;

use althar_kit::css::{El, Module, el};
use gpui_kit::{App, IntoElement, RenderOnce, SharedString, Window};

static STYLES: Module = Module::new("composer/PickedWords/PickedWords.module.css");

/// The words written, with their picks as chips ([module docs](self)).
#[derive(IntoElement)]
pub struct PickedWords {
    value: SharedString,
    ranges: Vec<Range<usize>>,
    /// The box as the field is set (its font, padding and wrapping): the consumer's class.
    class: Option<(&'static Module, &'static str)>,
}

impl PickedWords {
    /// `ranges`: where the picks are in `value`, in order, none overlapping, as byte offsets.
    pub fn new(value: impl Into<SharedString>, ranges: Vec<Range<usize>>) -> PickedWords {
        PickedWords {
            value: value.into(),
            ranges,
            class: None,
        }
    }

    /// A class of the consumer's module, as `className` gives one.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> PickedWords {
        self.class = Some((module, class));
        self
    }

    /// The element, for a consumer that draws it among its own.
    pub fn el(self) -> El {
        let mut words = el(&STYLES, "words")
            .attr("dir", "auto")
            .attr("aria-hidden", "true");
        if let Some((module, class)) = self.class {
            words = words.class(module, class);
        }
        let value = self.value.as_ref();
        let mut at = 0;
        for range in &self.ranges {
            if range.start > at {
                words = words.text(value[at..range.start].to_string());
            }
            words = words.child(
                el(&STYLES, "chip")
                    .tag("span")
                    .text(value[range.clone()].to_string()),
            );
            at = range.end;
        }
        words = words.text(value[at..].to_string());
        // A last empty line, as the field keeps one after a line break, is as tall here.
        if value.ends_with('\n') {
            words = words.text(" ");
        }
        words
    }
}

impl RenderOnce for PickedWords {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el()
    }
}
