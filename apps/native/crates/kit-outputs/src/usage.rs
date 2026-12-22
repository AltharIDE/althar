//! `outputs/Usage`: what a task's agents took of the person's accounts. [`UsageLines`]: a line for each account, its
//! mark and name, the models and tokens under them, its figure centred at the end; a figure that can't be known says
//! why on hover or focus. [`UsageCard`]: the same as a card in Outputs, one row with each account's figure by its mark,
//! opening to the lines. Their figures are worked out in `althar_kit::foundations::usage`, where the composer's ring
//! reads them too.
//!
//! The web's `title` on an estimated figure (what an estimate is, on hover) has no counterpart in GPUI.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        BrandMark,
        usage::{UsageLine, usage_figure, usage_glance, usage_text, usage_what},
    },
    primitives::{
        Align, Caret, Disclosure, DisclosureTrigger, Fold, HoverCard, OpenWith, Opening, Placement,
        Pressable,
    },
    slot::Slotted,
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

static STYLES: Module = Module::new("outputs/Usage/Usage.module.css");

/// A line's figure; one that can't be known, with why, says it on hover or focus.
fn figure(id: &ElementId, line: &UsageLine, window: &mut Window, cx: &mut App) -> El {
    let t = usage_text();
    let said = usage_figure(line, t);
    match (said == t.unknown, &line.why) {
        (true, Some(why)) => {
            let (root, pointer) = Pressable::new(
                (id.clone(), "why").into(),
                said.clone().into(),
                forced::take(Kind::new("button")),
            )
            .build(window, cx);
            let button = el(&STYLES, "figure")
                .tag("button")
                .attr("type", "button")
                .attr("data-why", "true")
                .pointer(pointer)
                .on(root)
                .observed()
                .text(said);
            El::new().style("display", "contents").element(
                HoverCard::new(
                    (id.clone(), "why-card"),
                    button.into_any_element(),
                    why.clone(),
                    why.clone(),
                )
                .placement(Placement::Above)
                .align(Align::End)
                .width(240.),
            )
        }
        _ => el(&STYLES, "figure")
            .tag("b")
            .when(line.estimated, |figure| {
                figure.attr("title", t.estimate_note)
            })
            .text(said),
    }
}

/// A line for each account.
#[derive(IntoElement)]
pub struct UsageLines {
    id: ElementId,
    lines: Vec<UsageLine>,
    heading: Option<SharedString>,
}

impl UsageLines {
    pub fn new(id: impl Into<ElementId>, lines: Vec<UsageLine>) -> UsageLines {
        UsageLines {
            id: id.into(),
            lines,
            heading: None,
        }
    }

    /// Whose usage, above the lines: This task so far, Today.
    pub fn heading(mut self, heading: impl Into<SharedString>) -> UsageLines {
        self.heading = Some(heading.into());
        self
    }

    /// Its tree, for a part that holds it.
    fn el(self, window: &mut Window, cx: &mut App) -> El {
        let t = usage_text();
        let id = self.id;
        let lines: Vec<El> = self
            .lines
            .iter()
            .map(|line| {
                let at: ElementId = (id.clone(), line.id.clone()).into();
                El::new()
                    .tag("li")
                    .on(div().id(at.clone()).role(Role::ListItem))
                    .observed()
                    .child(
                        el(&STYLES, "name")
                            .tag("span")
                            .when_some(line.mark, |name, mark| {
                                name.child(
                                    El::new().tag("svg").styling(BrandMark::new(mark).size(13.)),
                                )
                            })
                            .child(El::new().tag("span").text(line.name.clone())),
                    )
                    .child(
                        el(&STYLES, "what")
                            .tag("span")
                            .when(line.mark.is_some(), |what| what.attr("data-marked", "true"))
                            .text(usage_what(line, &[], t)),
                    )
                    .child(figure(&at, line, window, cx))
            })
            .collect();
        el(&STYLES, "usage")
            .when_some(self.heading, |usage, heading| {
                usage.child(el(&STYLES, "heading").tag("span").text(heading))
            })
            .child(
                el(&STYLES, "lines")
                    .tag("ul")
                    .on(div().id((id, "lines")).role(Role::List))
                    .observed()
                    .children(lines),
            )
    }
}

impl RenderOnce for UsageLines {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.el(window, cx)
    }
}

/// What hears it open or close.
pub type OpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Usage as a card in Outputs: one row with each account's figure by its mark, opening to the lines. Whether it is
/// open is the person's, kept by whoever holds it.
#[derive(IntoElement)]
pub struct UsageCard {
    id: ElementId,
    lines: Vec<UsageLine>,
    open: bool,
    on_open_change: Option<OpenChange>,
}

impl UsageCard {
    pub fn new(id: impl Into<ElementId>, lines: Vec<UsageLine>, open: bool) -> UsageCard {
        UsageCard {
            id: id.into(),
            lines,
            open,
            on_open_change: None,
        }
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> UsageCard {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

/// The card's row: its title, each account's figure at a glance, and its caret; the button that opens it.
#[derive(IntoElement)]
struct UsageToggle {
    id: ElementId,
    lines: Vec<UsageLine>,
    open: bool,
    opening: Opening,
}

impl RenderOnce for UsageToggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = usage_text();
        let glances: Vec<String> = self
            .lines
            .iter()
            .map(|line| usage_glance(line, t))
            .collect();
        // Named by what it holds, the glance too while it shows (`aria-hidden` once open).
        let name = match self.open {
            true => t.title.to_owned(),
            false => [t.title.to_owned()]
                .into_iter()
                .chain(glances.iter().cloned())
                .collect::<Vec<_>>()
                .join(" "),
        };
        let (root, pointer) = Pressable {
            slot: Slotted::from(&self.opening),
            ..Pressable::new(self.id, name.into(), forced::take(Kind::new("button")))
        }
        .build(window, cx);
        let glance = self.lines.iter().zip(glances).map(|(line, said)| {
            El::new()
                .tag("span")
                .when_some(line.mark, |one, mark| {
                    one.child(El::new().tag("svg").styling(BrandMark::new(mark).size(12.)))
                })
                .text(said)
        });
        el(&STYLES, "toggle")
            .tag("button")
            .attr("type", "button")
            .pointer(pointer)
            .on(root)
            .observed()
            .child(el(&STYLES, "title").tag("span").text(t.title))
            .child(
                el(&STYLES, "glance")
                    .tag("span")
                    .children(glance.collect::<Vec<_>>()),
            )
            .element(Caret::new().open(self.open))
    }
}

impl RenderOnce for UsageCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let lines = UsageLines::new((id.clone(), "lines"), self.lines.clone()).el(window, cx);
        let (toggle_id, toggle_lines, open) =
            ((id.clone(), "toggle").into(), self.lines, self.open);
        let toggle = OpenWith(Box::new(move |opening| {
            let toggle = UsageToggle {
                id: toggle_id,
                lines: toggle_lines,
                open,
                opening,
            };
            (toggle.into_any_element(), true)
        }));
        let mut disclosure = Disclosure::new((id.clone(), "card")).open(self.open);
        if let Some(on) = self.on_open_change {
            disclosure = disclosure.on_open_change(move |open, window, cx| on(open, window, cx));
        }
        let disclosure = disclosure.child(DisclosureTrigger::new(toggle)).child(
            Fold::new()
                .bleed(false)
                .child(el(&STYLES, "body").child(lines)),
        );
        el(&STYLES, "card")
            .attr("data-state", if self.open { "open" } else { "closed" })
            .styling(disclosure)
    }
}
