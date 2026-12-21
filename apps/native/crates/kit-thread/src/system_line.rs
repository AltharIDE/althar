//! `thread/SystemLine`: what Althar did between two messages, as one quiet line at the messages' own left edge: no
//! icon, no name, no rule. Where there is more to it, a chevron after its words opens it, to the whole of the one
//! thing it says ([`SystemLineDetail`]) or to a row for each ([`SystemLineRows`], [`SystemLineRow`]). Only what went
//! as it should goes in one: what needs the person, or failed, stands on its own (Problem, AltharLine).
//!
//! The chevron turns a quarter when its line opens (`transform: rotate(90deg)`, which the engine doesn't draw): the
//! opened one is the glyph drawn pointing down. Folding, its turn is not eased.

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::Observe as _,
    primitives::{Disclosure, DisclosureTrigger, Fold, OpenWith, Pressable},
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};

use crate::{
    part::{Held, IntoEl},
    worked_for::shimmer,
};

static STYLES: Module = Module::new("thread/SystemLine/SystemLine.module.css");

/// Fills an element with what the web passes as `children`: its words, and what sits among them.
type Fill = Box<dyn FnOnce(El) -> El>;

/// The line, a button or plain words: what it says in a few words, and what goes on now after them.
#[derive(IntoElement)]
pub struct SystemLine {
    id: ElementId,
    words: SharedString,
    now: Option<SharedString>,
    said: Option<Fill>,
    children: Option<Vec<Held>>,
    default_open: bool,
}

impl SystemLine {
    /// `words` say what happened, in a few words: Queued #1571 and #1572, compacted the context. Empty while there is
    /// only what goes on now.
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> SystemLine {
        SystemLine {
            id: id.into(),
            words: words.into(),
            now: None,
            said: None,
            children: None,
            default_open: false,
        }
    }

    /// What goes on now, after them, with the light of work under way over it.
    pub fn now(mut self, now: Option<impl Into<SharedString>>) -> SystemLine {
        self.now = now.map(Into::into);
        self
    }

    /// In place of its words, where the line doesn't open: the same, with its links.
    pub fn said(mut self, said: impl FnOnce(El) -> El + 'static) -> SystemLine {
        self.said = Some(Box::new(said));
        self
    }

    /// What it opens to. Without it, the line says all there is.
    pub fn held(mut self, children: impl IntoIterator<Item = Held>) -> SystemLine {
        self.children = Some(children.into_iter().collect());
        self
    }

    pub fn default_open(mut self, open: bool) -> SystemLine {
        self.default_open = open;
        self
    }

    /// Its accessible name, and the title that says its words whole: its words and what goes on now, after a dot.
    fn title(&self) -> String {
        [Some(self.words.as_ref()), self.now.as_deref()]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// What goes on now, after the words: a dot between them where there are words, then the words shimmering.
fn going(words: &str, now: Option<SharedString>, mut line: El) -> El {
    if let Some(now) = now {
        if !words.is_empty() {
            line = line.child(El::new().tag("span").attr("aria-hidden", "true").text("·"));
        }
        line = line.child(shimmer(now).class(&STYLES, "now"));
    }
    line
}

impl RenderOnce for SystemLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for SystemLine {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let title = self.title();
        let now_words = self.now.clone();
        let id = self.id.clone();
        let Some(children) = self.children else {
            let mut plain = el(&STYLES, "plain");
            if !self.words.is_empty() {
                let span = El::new().tag("span");
                plain = plain.child(match self.said {
                    Some(said) => said(span),
                    None => span.text(self.words.clone()),
                });
            }
            return el(&STYLES, "line")
                .attr("data-rhythm", Rhythm::Line.name())
                .child(going(&self.words, self.now, plain));
        };

        let default_open = self.default_open;
        let own = window.use_keyed_state((id.clone(), "line-open"), cx, move |_, _| default_open);
        let open = *own.read(cx);
        let mut head = el(&STYLES, "head").tag("button");
        if !self.words.is_empty() {
            head = head.child(el(&STYLES, "words").tag("span").text(self.words.clone()));
        }
        head = going(&self.words, self.now, head).child(chevron(open));
        let toggle_id: ElementId = (id.clone(), "head").into();
        // Named by what it holds: its words and what goes on now (the dot between them is hidden from a reader).
        let name: SharedString = [Some(self.words.as_ref()), now_words.as_deref()]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .into();
        let said = title.clone();
        let mut fold = Fold::new().bleed(false);
        for held in children {
            fold = fold.child(match held {
                Held::El(part) => part.into_any_element(),
                Held::Any(element) => element,
            });
        }
        el(&STYLES, "line")
            .attr("data-state", if open { "open" } else { "closed" })
            .attr("data-rhythm", Rhythm::Line.name())
            .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                let forced = forced::take(Kind::new("button"));
                let mut pressable = Pressable::new(toggle_id.clone(), name.clone(), forced);
                pressable.focus = Some(opening.focus);
                pressable.expanded = opening.expanded;
                // The title says the words whole where the line cuts them short; it is the button's description
                // where it says more than the name does.
                pressable.description = (said != *name).then(|| said.clone().into());
                (
                    Toggle {
                        pressable,
                        toggle: head.attr("title", said).id(toggle_id),
                        fits: true,
                    }
                    .into_any_element(),
                    true,
                )
            }))))
            .element(fold)
            .on(div().id((id.clone(), "line")))
            .finish(move |host| {
                Disclosure::new(id)
                    .open(open)
                    .on_open_change(move |next, _, cx| {
                        own.update(cx, |own, cx| {
                            *own = next;
                            cx.notify();
                        })
                    })
                    .child(host)
                    .into_any_element()
            })
    }
}

/// The chevron that says a line or a row opens: pointing on, and down once open.
fn chevron(open: bool) -> El {
    el(&STYLES, "chevron").tag("svg").styling(
        Icon::new(if open {
            IconName::ChevronD
        } else {
            IconName::Chevron
        })
        .size(10.),
    )
}

/// A button its disclosure's trigger presses. `fits`: as wide as its words, where the module says `width:
/// fit-content`, which the engine doesn't read: the button is a flex item of a row, which is as wide as it holds.
#[derive(IntoElement)]
struct Toggle {
    pressable: Pressable,
    toggle: El,
    fits: bool,
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = self.pressable.build(window, cx);
        let button = self.toggle.pointer(pointer).on(root).observed();
        match self.fits {
            true => div().flex().child(button).into_any_element(),
            false => button.into_any_element(),
        }
    }
}

/// The whole of the one thing a line says, under it.
#[derive(IntoElement)]
pub struct SystemLineDetail {
    children: Fill,
}

impl SystemLineDetail {
    pub fn new(children: impl FnOnce(El) -> El + 'static) -> SystemLineDetail {
        SystemLineDetail {
            children: Box::new(children),
        }
    }
}

impl IntoEl for SystemLineDetail {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        (self.children)(el(&STYLES, "detail"))
    }
}

/// What a line of several things opens to: a row for each, in order, in one list.
#[derive(IntoElement)]
pub struct SystemLineRows {
    id: ElementId,
    rows: Vec<SystemLineRow>,
}

impl SystemLineRows {
    pub fn new(id: impl Into<ElementId>, rows: impl IntoIterator<Item = SystemLineRow>) -> Self {
        SystemLineRows {
            id: id.into(),
            rows: rows.into_iter().collect(),
        }
    }
}

impl IntoEl for SystemLineRows {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let mut rows = el(&STYLES, "rows")
            .tag("ul")
            .on(div().id(self.id).role(Role::List));
        rows = rows.observed();
        for row in self.rows {
            rows = rows.child(row.into_el(window, cx));
        }
        rows
    }
}

/// One thing in a line of several: its words, when it happened, and the whole of it where it has more to say.
#[derive(IntoElement)]
pub struct SystemLineRow {
    id: ElementId,
    words: SharedString,
    when: Option<(SharedString, SharedString)>,
    children: Option<Fill>,
    item: Option<SharedString>,
}

impl SystemLineRow {
    /// `words` say the one thing, in a few words.
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> SystemLineRow {
        SystemLineRow {
            id: id.into(),
            words: words.into(),
            when: None,
            children: None,
            item: None,
        }
    }

    /// When it happened, as a clock says it, and as the instant it was (ISO).
    pub fn when(
        mut self,
        at: impl Into<SharedString>,
        iso: impl Into<SharedString>,
    ) -> SystemLineRow {
        self.when = Some((at.into(), iso.into()));
        self
    }

    /// The whole of it. Without it, its words say all there is.
    pub fn children(mut self, children: impl FnOnce(El) -> El + 'static) -> SystemLineRow {
        self.children = Some(Box::new(children));
        self
    }

    pub fn item(mut self, item: Option<impl Into<SharedString>>) -> SystemLineRow {
        self.item = item.map(Into::into);
        self
    }
}

impl IntoEl for SystemLineRow {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id.clone();
        let open_state = window.use_keyed_state((id.clone(), "row-open"), cx, |_, _| false);
        let open = *open_state.read(cx);
        let name: SharedString = match &self.when {
            Some((at, _)) => format!("{} {at}", self.words).into(),
            None => self.words.clone(),
        };
        let words = el(&STYLES, "words").tag("span").text(self.words);
        let when = self.when.map(|(at, iso)| {
            el(&STYLES, "when")
                .tag("time")
                .attr("datetime", iso)
                .text(at)
        });
        let li = El::new()
            .tag("li")
            .on(div().id((id.clone(), "item")).role(Role::ListItem))
            .observed()
            .when_some(self.item, |li, item| li.attr("data-item", item));
        let Some(children) = self.children else {
            let mut row = el(&STYLES, "row").child(words);
            if let Some(when) = when {
                row = row.child(when);
            }
            return li.child(row);
        };

        let mut head = el(&STYLES, "row opens").tag("button").child(words);
        head = head.child(chevron(open));
        if let Some(when) = when {
            head = head.child(when);
        }
        let toggle_id: ElementId = (id.clone(), "row").into();
        // The disclosure is drawn round the item, which carries the state its parts' selectors read.
        li.attr("data-state", if open { "open" } else { "closed" })
            .element(DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                let forced = forced::take(Kind::new("button"));
                let mut pressable = Pressable::new(toggle_id.clone(), name, forced);
                pressable.focus = Some(opening.focus);
                pressable.expanded = opening.expanded;
                (
                    Toggle {
                        pressable,
                        toggle: head.id(toggle_id),
                        fits: false,
                    }
                    .into_any_element(),
                    true,
                )
            }))))
            .element(
                Fold::new()
                    .bleed(false)
                    .child(children(el(&STYLES, "body"))),
            )
            .finish(move |host| {
                Disclosure::new(id)
                    .open(open)
                    .on_open_change(move |next, _, cx| {
                        open_state.update(cx, |open, cx| {
                            *open = next;
                            cx.notify();
                        })
                    })
                    .child(host.observe())
                    .into_any_element()
            })
    }
}

macro_rules! render_once {
    ($($part:ty),*) => {$(
        impl RenderOnce for $part {
            fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
                self.into_el(window, cx)
            }
        }
    )*};
}

render_once!(SystemLineDetail, SystemLineRows, SystemLineRow);

#[cfg(test)]
mod window_tests {
    use gpui_kit::{IntoElement as _, Role};

    use super::{SystemLine, SystemLineRow, SystemLineRows};
    use crate::{
        flow_test::{app, named, names, open, press, says},
        part::{Held, IntoEl as _},
    };

    #[test]
    fn it_opens_to_a_row_for_each_thing_each_drawn_only_once_opened() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            let rows = SystemLineRows::new(
                "rows",
                [
                    SystemLineRow::new("queued", "Queued #1")
                        .when("20:48", "2026-12-16T20:48:00Z")
                        .children(|body| body.text("It merges once its checks pass.")),
                    SystemLineRow::new("reconnected", "Reconnected"),
                ],
            );
            SystemLine::new("line", "Queued #1, reconnected")
                .held([Held::part(rows, window, cx)])
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(named(Role::Button, "Queued #1, reconnected", cx).is_some());
        assert!(names(Role::ListItem, cx).is_empty());
        press(Role::Button, "Queued #1, reconnected", cx);
        assert_eq!(names(Role::ListItem, cx).len(), 2);
        assert!(!says("It merges once its checks pass.", cx));
        press(Role::Button, "Queued #1 20:48", cx);
        assert!(says("It merges once its checks pass.", cx));
        // A row that says all there is isn't a button.
        assert!(named(Role::Button, "Reconnected", cx).is_none());
    }

    #[test]
    fn it_is_plain_words_where_there_is_nothing_to_open_with_what_goes_on_now_after_them() {
        let mut app = app();
        let cx = open(&mut app, |window, cx| {
            SystemLine::new("line", "Lost the connection")
                .now(Some("Waiting for the connection"))
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(names(Role::Button, cx).is_empty());
        assert!(says("Lost the connection", cx));
        assert!(says("Waiting for the connection", cx));
    }
}
