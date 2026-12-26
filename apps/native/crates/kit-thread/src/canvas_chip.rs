//! `thread/Canvas/CanvasChip`: a canvas beside a conversation (ADR-104): what it is, floating on it, as a design
//! tool's controls do, never in the conversation's own header. Its name opens the artifact itself, where it is saved,
//! downloaded and its versions stepped through; then, where it takes them, a comment on the whole of it; and its
//! close. A canvas of boards and a page draw it in their own view, beside their other controls; the window draws it
//! over the rest.
//!
//! Drawn from `Canvas.module.css`. Not as the web's: its name's `title` attribute (the whole of a long title on
//! hover) has no counterpart in GPUI; and `z-index` isn't drawn, so what floats it draws it after what it floats on
//! (`CanvasPanel` does).

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{Align, IconButton, IconButtonSize, Placement, Pressable, Tipped as _},
};
use althar_words::words;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};

static STYLES: Module = Module::new("thread/Canvas/Canvas.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A canvas's name and ways, floating on it: `CanvasChip::new("chip", title, on_close).on_open(…)`.
#[derive(IntoElement)]
pub struct CanvasChip {
    id: ElementId,
    title: SharedString,
    on_open: Option<Then>,
    on_close: Then,
    comment: Option<(bool, Then)>,
    bare: bool,
    classes: Vec<(&'static Module, &'static str)>,
    close: Option<SharedString>,
}

impl CanvasChip {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CanvasChip {
        CanvasChip {
            id: id.into(),
            title: title.into(),
            on_open: None,
            on_close: Rc::new(on_close),
            comment: None,
            bare: false,
            classes: Vec::new(),
            close: None,
        }
    }

    /// Opens the artifact itself. Without it, its name is words alone.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CanvasChip {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// A comment on the whole of it, where it takes one here: pressed while one is being written.
    pub fn comment(
        mut self,
        pressed: bool,
        on_press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CanvasChip {
        self.comment = Some((pressed, Rc::new(on_press)));
        self
    }

    /// Inside a cluster of controls that floats already, rather than floating on its own.
    pub fn bare(mut self, bare: bool) -> CanvasChip {
        self.bare = bare;
        self
    }

    /// A class a part made of it gives it, as `className` does (the panel's `.chipApart`).
    pub fn class(mut self, module: &'static Module, class: &'static str) -> CanvasChip {
        self.classes.push((module, class));
        self
    }

    /// Close's name, in place of the chip's own (`text={{ close }}`).
    pub fn close_text(mut self, close: impl Into<SharedString>) -> CanvasChip {
        self.close = Some(close.into());
        self
    }
}

impl RenderOnce for CanvasChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let CanvasChip {
            id,
            title,
            on_open,
            on_close,
            comment,
            bare,
            classes,
            close,
        } = self;
        let t = words().kit.thread.canvas_chip;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let mark = || {
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Canvas).size(14.))
        };
        let words = el(&STYLES, "chipWords").tag("span").text(title.clone());

        let name = match on_open {
            None => el(&STYLES, "chipName")
                .tag("span")
                .attr("title", title.clone())
                .child(mark())
                .child(words),
            Some(open) => {
                let press = child("open");
                let (host, pointer) = Pressable {
                    on_click: Some(Rc::new(move |_, window, cx| open(window, cx))),
                    description: Some(t.open(&title).into()),
                    ..Pressable::new(
                        press.clone(),
                        t.open(&title).into(),
                        forced::take(Kind::new("button").attr("class", "chipName")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "chipName")
                    .tag("button")
                    .attr("title", t.open(&title))
                    .id(press)
                    .pointer(pointer)
                    .on(host)
                    .observed()
                    .child(mark())
                    .child(words)
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Expand).size(12.)),
                    )
            }
        };

        let mut chip = classes.into_iter().fold(
            el(&STYLES, if bare { "chipBare" } else { "chip" })
                .tag("span")
                .id(id.clone()),
            |chip, (module, class)| chip.class(module, class),
        );
        chip = chip.child(name);
        if let Some((pressed, press)) = comment {
            chip = chip.element(
                IconButton::new(child("comment"), IconName::Comment, t.comment)
                    .tooltip(Some(Placement::Below))
                    .size(IconButtonSize::Small)
                    .pressed(pressed)
                    .on_click(move |_, window, cx| press(window, cx))
                    .tipped(child("comment-tip"), window, cx),
            );
        }
        chip.element(
            IconButton::new(
                child("close"),
                IconName::Close,
                close.unwrap_or(t.close.into()),
            )
            .tooltip(Some(Placement::Below))
            .tooltip_align(Align::End)
            .size(IconButtonSize::Small)
            .on_click(move |_, window, cx| on_close(window, cx))
            .tipped(child("close-tip"), window, cx),
        )
    }
}
