//! `thread/Snippet`: a command to copy. A long one shows whole on request: you should see what you are about to
//! paste.
//!
//! Whether the command overflows its line is read as the web reads it (`scrollWidth > clientWidth + 1`): its width set
//! in the mono face, against the box it was last laid out in. The toggle's chevron turns over when it opens
//! (`transform: rotate(180deg)`, which the engine doesn't draw): the opened one is the glyph turned, drawn as itself.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    fonts::Family,
    foundations::IconName,
    primitives::{ActionButton, CopyButton, CopyText},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, Pixels, RenderOnce, SharedString, TextRun,
    Window, div, font, px,
};

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/Snippet/Snippet.module.css");

/// The size the module sets the command in: `font: 12px/1.6 var(--mono)`.
const SIZE: f32 = 12.;

/// A command to copy.
#[derive(IntoElement)]
pub struct Snippet {
    id: ElementId,
    cmd: SharedString,
}

impl Snippet {
    pub fn new(id: impl Into<ElementId>, cmd: impl Into<SharedString>) -> Snippet {
        Snippet {
            id: id.into(),
            cmd: cmd.into(),
        }
    }
}

impl RenderOnce for Snippet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// Whether `cmd` set on one line is wider than the room it is laid out in, as `scrollWidth > clientWidth + 1`.
fn overflows(natural: Pixels, room: Pixels) -> bool {
    natural > room + px(1.)
}

impl IntoEl for Snippet {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.snippet;
        let id = self.id.clone();
        let opened = window.use_keyed_state((id.clone(), "snippet-open"), cx, |_, _| false);
        let open = *opened.read(cx);
        // Whether it overflows changes with the width it is given, not only the command: the box it was laid out in.
        let room = window.use_keyed_state((id.clone(), "snippet-room"), cx, |_, _| {
            Rc::new(Cell::new(None::<Bounds<Pixels>>))
        });
        let room = room.read(cx).clone();
        let natural = {
            let run = TextRun {
                len: self.cmd.len(),
                font: font(Family::Mono.name()),
                color: Default::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(self.cmd.clone(), px(SIZE), &[run], None)
                .width
        };
        let long = room
            .get()
            .is_some_and(|bounds| overflows(natural, bounds.size.width));

        let mut actions = el(&STYLES, "actions").tag("span");
        if long || open {
            let toggle: ElementId = (id.clone(), "toggle").into();
            let label = if open { t.less } else { t.show_all };
            actions = actions.element(lazy(move |_, _| {
                ActionButton::new(toggle, label)
                    .icon(if open {
                        IconName::ChevronU
                    } else {
                        IconName::ChevronD
                    })
                    .expanded(open)
                    .on_click(move |_, _, cx| {
                        opened.update(cx, |open, cx| {
                            *open = !*open;
                            cx.notify();
                        })
                    })
            }));
        }
        let (copy, cmd) = (t.copy.copy, self.cmd.clone());
        actions = actions.element(lazy(move |_, _| {
            CopyButton::new((id.clone(), "copy"), cmd)
                .text(CopyText {
                    copy: Some(copy.into()),
                    ..CopyText::default()
                })
                .ghost(true)
        }));
        // The copy button's live region, which the web draws after it as a flex item of its own: the gap goes round it.
        actions = actions.child(El::new().tag("span"));

        el(&STYLES, if open { "snippet open" } else { "snippet" })
            .attr("data-rhythm", Rhythm::Snippet.name())
            .child(
                el(&STYLES, "prompt")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text("$"),
            )
            .child(
                el(&STYLES, "text")
                    .tag("code")
                    .id((self.id.clone(), "text"))
                    .on(div().id((self.id, "text")))
                    .finish(move |text| {
                        Measure {
                            child: text.into_any_element(),
                            into: room,
                        }
                        .into_any_element()
                    })
                    .text(self.cmd),
            )
            .child(actions)
    }
}

/// An element, its box kept as it is laid out: a box that changes asks for another frame, which reads it again.
struct Measure {
    child: AnyElement,
    into: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Element for Measure {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.into.replace(Some(bounds)) != Some(bounds) {
            window.refresh();
        }
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::overflows;
    use gpui_kit::px;

    #[test]
    fn a_command_wider_than_its_line_is_long() {
        assert!(overflows(px(300.), px(200.)));
        assert!(!overflows(px(200.), px(200.)));
        assert!(!overflows(px(200.5), px(200.)));
    }
}
