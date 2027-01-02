//! `dock/Dock`: the dock beside a task, a side panel holding one peek (a call, a change to accept, a task's work, a
//! list), and what the peeks share: a title and the line under it ([`peek_head`]), quieter detail ([`peek_detail`]),
//! labelled parts ([`peek_section`]) and their actions at the end ([`peek_foot`]).
//!
//! The panel is the kit's [`SidePanel`], which is paper already (`.dock`). The module's `.body` (its padding, and
//! the peek rising in as it opens) stands inside the panel's scroller, filling it, whose own padding gives way to
//! it: on the web `.body` is the scroller itself.

use althar_kit::{
    css::{El, Module, el},
    observe::ObservePart as _,
    primitives::{SidePanel, SidePanelBody},
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};

static STYLES: Module = Module::new("dock/Dock/Dock.module.css");

/// What closes the dock.
type Close = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// The dock: a side panel, its head a name and a line after it, holding one peek.
#[derive(IntoElement)]
pub struct Dock {
    id: ElementId,
    label: SharedString,
    name: SharedString,
    sub: Option<SharedString>,
    call: bool,
    on_close: Close,
    children: Vec<AnyElement>,
}

impl Dock {
    /// A dock named `label` for assistive technology, headed `name`.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        name: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Dock {
        Dock {
            id: id.into(),
            label: label.into(),
            name: name.into(),
            sub: None,
            call: false,
            on_close: std::rc::Rc::new(on_close),
            children: Vec::new(),
        }
    }

    /// A line after the name: where it came from, and when.
    pub fn sub_line(mut self, sub: impl Into<SharedString>) -> Dock {
        self.sub = Some(sub.into());
        self
    }

    /// It holds a call of yours: its name in violet.
    pub fn call(mut self, call: bool) -> Dock {
        self.call = call;
        self
    }

    /// The peek.
    pub fn child(mut self, child: impl IntoElement) -> Dock {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for Dock {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let close = self.on_close;
        let head = el(&STYLES, "head")
            .tag("span")
            .child(
                el(&STYLES, if self.call { "name call" } else { "name" })
                    .attr("dir", "auto")
                    .tag("span")
                    .text(self.name),
            )
            .when_some(self.sub, |head, sub| {
                head.child(el(&STYLES, "sub").tag("span").text(sub))
            });
        SidePanel::new(self.id.clone(), self.label, move |window, cx| {
            close(window, cx)
        })
        .head(head)
        .child(
            SidePanelBody::new((self.id.clone(), "body"))
                .p_0()
                .flex()
                .flex_col()
                .child(
                    el(&STYLES, "body")
                        // It fills the scroller, as the web's `.body`, which is the scroller, does.
                        .style("flex", "1 0 auto")
                        .id((self.id.clone(), "peek"))
                        .on(div().id((self.id, "peek")))
                        // The part the capture follows as the peek rises in.
                        .finish(|host| host.part("body").into_any_element())
                        .children(
                            self.children
                                .into_iter()
                                .map(|child| El::new().element(child)),
                        ),
                ),
        )
    }
}

/// The peek's title, and the line under it.
pub fn peek_head(id: &ElementId, title: SharedString, lead: Option<AnyElement>) -> Vec<El> {
    let mut head = vec![
        el(&STYLES, "title")
            .tag("h2")
            .on(div()
                .id((id.clone(), "title"))
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone()))
            .observed()
            .text(title),
    ];
    if let Some(lead) = lead {
        head.push(el(&STYLES, "lead").tag("p").inline(lead));
    }
    head
}

/// The peek's title and the line under it, in words.
pub fn peek_head_words(id: &ElementId, title: SharedString, lead: Option<SharedString>) -> Vec<El> {
    let mut head = peek_head(id, title, None);
    if let Some(lead) = lead {
        head.push(el(&STYLES, "lead").tag("p").text(lead));
    }
    head
}

/// A labelled part of a peek.
pub fn peek_section(
    id: &ElementId,
    label: SharedString,
    children: impl IntoIterator<Item = El>,
) -> El {
    // Chromium names it as it is painted, after `text-transform: uppercase`.
    let name = label.to_uppercase();
    peek_section_with(id, name.into(), label, None, children)
}

/// A labelled part of a peek whose label holds more than words (`Files +48 −9`), named `name` as it reads.
pub fn peek_section_with(
    id: &ElementId,
    name: SharedString,
    label: SharedString,
    more: Option<AnyElement>,
    children: impl IntoIterator<Item = El>,
) -> El {
    el(&STYLES, "section")
        .tag("section")
        .child(
            el(&STYLES, "label")
                .tag("h3")
                .on(div()
                    .id((id.clone(), SharedString::from(format!("label-{name}"))))
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(name))
                .observed()
                .text(label)
                .when_some(more, |label, more| label.element(more)),
        )
        .children(children)
}

/// The peek's actions, or its last word, at the end.
pub fn peek_foot(children: impl IntoIterator<Item = El>) -> El {
    el(&STYLES, "foot").children(children)
}

/// Quieter detail under the lead.
pub fn peek_detail(detail: SharedString) -> El {
    el(&STYLES, "detail").tag("p").text(detail)
}
