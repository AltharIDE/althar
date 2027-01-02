//! `dock/ListPeek`: a list in the dock (the project's knowledge, a task's artifacts), by section, each entry a press
//! away where it opens, flagged in violet where something about it needs the person.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    primitives::{ClickHandler, Pressable, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{peek_detail, peek_section};

static STYLES: Module = Module::new("dock/ListPeek/ListPeek.module.css");

/// One entry of the list.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ListEntry {
    pub id: SharedString,
    pub title: SharedString,
    /// Where it came from, and how it is used: Decision · 4 Mar · used by 9 tasks.
    #[serde(default)]
    pub meta: Option<SharedString>,
    /// Something about it needs you.
    #[serde(default)]
    pub flagged: bool,
}

/// Entries under a label; a section without one is just the entries.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ListSection {
    #[serde(default)]
    pub label: Option<SharedString>,
    pub entries: Vec<ListEntry>,
}

/// What a story's JSON gives the peek beside its slot and handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ListPeekProps {
    /// What the list is, in a line.
    pub about: Option<SharedString>,
    pub sections: Vec<ListSection>,
}

/// What opens an entry: its id.
pub type OpenEntry = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// A list in the dock.
#[derive(IntoElement)]
pub struct ListPeek {
    id: ElementId,
    props: ListPeekProps,
    on_open: Option<OpenEntry>,
    action: Option<AnyElement>,
}

impl ListPeek {
    pub fn new(id: impl Into<ElementId>, props: ListPeekProps) -> ListPeek {
        ListPeek {
            id: id.into(),
            props,
            on_open: None,
            action: None,
        }
    }

    /// Opens one entry. Without it, entries are plain.
    pub fn on_open(
        mut self,
        open: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ListPeek {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// A way to the full view, at the top.
    pub fn action(mut self, action: impl IntoElement) -> ListPeek {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for ListPeek {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.dock.list_peek;
        let id = self.id;
        let on_open = self.on_open;
        let entry = |entry: ListEntry, window: &mut Window, cx: &mut App| {
            let at: ElementId = (id.clone(), entry.id.clone()).into();
            let title = el(&STYLES, "title")
                .tag("span")
                .when(entry.flagged, |title| {
                    title
                        .child(el(&STYLES, "flag").tag("span"))
                        .inline(VisuallyHidden::new(text.before(text.flagged)))
                })
                .text(entry.title.clone());
            let inner = |line: El| {
                line.child(title)
                    .when_some(entry.meta.clone(), |line, meta| {
                        line.child(el(&STYLES, "meta").tag("span").text(meta))
                    })
            };
            let line = match &on_open {
                Some(open) => {
                    let open = open.clone();
                    let which = entry.id.clone();
                    // Named by what it holds, as a button is: the flag's words, its title, then where it came from.
                    let mut name = match entry.flagged {
                        true => format!("{} {}", text.before(text.flagged), entry.title),
                        false => entry.title.to_string(),
                    };
                    if let Some(meta) = &entry.meta {
                        name = format!("{name} {meta}");
                    }
                    let (root, pointer) = Pressable {
                        on_click: Some(Rc::new(
                            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                open(&which, window, cx)
                            },
                        ) as ClickHandler),
                        ..Pressable::new(
                            (at.clone(), "open").into(),
                            name.into(),
                            forced::take(Kind::new("button")),
                        )
                    }
                    .build(window, cx);
                    inner(
                        el(&STYLES, "entry opens")
                            .tag("button")
                            .attr("type", "button")
                            .pointer(pointer)
                            .on(root)
                            .observed(),
                    )
                }
                None => inner(el(&STYLES, "entry")),
            };
            El::new()
                .tag("li")
                .on(div().id(at).role(Role::ListItem))
                .observed()
                .child(line)
        };
        let mut lists = Vec::new();
        for (at, section) in self.props.sections.into_iter().enumerate() {
            let entries: Vec<El> = section
                .entries
                .into_iter()
                .map(|one| entry(one, window, cx))
                .collect();
            let list = el(&STYLES, "list")
                .tag("ul")
                .on(div()
                    .id((id.clone(), SharedString::from(format!("list-{at}"))))
                    .role(Role::List))
                .observed()
                .children(entries);
            lists.push(match section.label {
                Some(label) => peek_section(&id, label, [list]),
                None => list,
            });
        }
        // The web's fragment: its parts are its parent's children.
        El::new()
            .style("display", "contents")
            .when_some(self.action, |peek, action| {
                peek.child(el(&STYLES, "action").element(action))
            })
            .when_some(self.props.about, |peek, about| {
                peek.child(peek_detail(about))
            })
            .children(lists)
    }
}
