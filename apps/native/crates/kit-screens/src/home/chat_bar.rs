//! `screens/Home/ChatBar`: the bar over a chat open on the home, as wide as its conversation and on its edges: the way
//! back home, then the chat's title, which renames it in place; at its end, Pin, and a menu of the rest: Rename, Make it
//! a task in one of the person's projects, and Archive. Each is there when its handler is, so a chat put away offers only
//! what it still can. A chat not made yet shows them all, waiting, so nothing moves once it is.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::{IconName, ProjectMark},
    primitives::{Align, IconButton, Menu, MenuGroup, MenuItem, MenuSeparator, Placement},
};
use althar_kit_chrome::back_crumb::{BackCrumb, BackCrumbProps};
use althar_kit_home::ProjectRef;
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Window, div,
};

static STYLES: Module = Module::new("screens/Home/ChatBar.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnTitle = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnPin = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnMakeTask = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// A project a chat can be made a task in.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatBarProject {
    pub id: SharedString,
    pub project: ProjectRef,
}

/// The chat open, as its bar is given it.
#[derive(Clone, Default)]
pub struct HomeOpenChat {
    pub title: SharedString,
    /// What it was renamed to that didn't go through: renaming it starts from it.
    pub unsent: Option<SharedString>,
    /// Renames it, trimmed and different. Without it, the title is only read.
    pub on_rename: Option<OnTitle>,
    /// How long a title may be.
    pub max_length: Option<usize>,
    pub pinned: bool,
    /// Pins it, or takes its pin off. Without it, no Pin.
    pub on_pin: Option<OnPin>,
    /// The projects it can be made a task in.
    pub projects: Vec<ChatBarProject>,
    /// Makes it a task in a project, by the project's id. Without it, or without projects, not offered.
    pub on_make_task: Option<OnMakeTask>,
    /// Puts it away. Without it, no Archive.
    pub on_archive: Option<Then>,
    /// Not made yet: what can be done with it shows, and waits until it is.
    pub waiting: bool,
}

/// The bar over a chat open.
#[derive(IntoElement)]
pub struct ChatBar {
    id: ElementId,
    back: SharedString,
    back_key: SharedString,
    chat: HomeOpenChat,
    on_back: Then,
}

impl ChatBar {
    /// `back` is where back goes, and `back_key` the key that goes there, said in its tooltip.
    pub fn new(
        id: impl Into<ElementId>,
        back: impl Into<SharedString>,
        back_key: impl Into<SharedString>,
        chat: HomeOpenChat,
        on_back: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ChatBar {
        ChatBar {
            id: id.into(),
            back: back.into(),
            back_key: back_key.into(),
            chat,
            on_back: Rc::new(on_back),
        }
    }
}

/// What the bar keeps: its title being renamed, and that the menu's Rename started it, so the field has the focus and
/// not the menu's button.
#[derive(Default)]
struct Kept {
    renaming: bool,
    to_field: bool,
}

impl RenderOnce for ChatBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.screens.chat_bar;
        let (id, chat, on_back) = (self.id, self.chat, self.on_back);
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        let mut crumb = BackCrumb::new(
            (id.clone(), "crumb"),
            self.back.clone(),
            move |window, cx| on_back(window, cx),
        )
        .props(BackCrumbProps {
            to: self.back,
            kbd: Some(self.back_key),
            title: Some(chat.title),
            unsent: chat.unsent,
            title_level: Some(2),
            max_length: chat.max_length,
            editing: Some(kept.read(cx).renaming),
            ..BackCrumbProps::default()
        })
        .on_editing_change({
            let kept = kept.clone();
            move |editing, _, cx| {
                kept.update(cx, |kept, cx| {
                    kept.renaming = editing;
                    cx.notify();
                })
            }
        });
        if let Some(rename) = chat.on_rename.clone().filter(|_| !chat.waiting) {
            crumb = crumb.on_rename(move |title, window, cx| rename(title, window, cx));
        }
        let mut moves = el(&STYLES, "moves");
        if let Some(pin) = chat.on_pin {
            let pinned = chat.pinned;
            let (icon, label) = match pinned {
                true => (IconName::Unpin, text.unpin),
                false => (IconName::Pin, text.pin),
            };
            moves = moves.element(
                IconButton::new((id.clone(), "pin"), icon, label)
                    .tooltip(Some(Placement::Below))
                    .disabled(chat.waiting)
                    .on_click(move |_, window, cx| pin(!pinned, window, cx)),
            );
        }
        let make_task = chat.on_make_task.filter(|_| !chat.projects.is_empty());
        let (renames, makes) = (chat.on_rename.is_some(), make_task.is_some());
        if renames || makes || chat.on_archive.is_some() {
            let mut menu = Menu::new(
                (id.clone(), "menu"),
                IconButton::new((id.clone(), "more"), IconName::More, text.more)
                    .tooltip(Some(Placement::Below))
                    .tooltip_align(Align::End)
                    .disabled(chat.waiting),
                text.more,
            )
            .align(Align::End)
            .return_focus({
                let kept = kept.clone();
                move |cx| !kept.read(cx).to_field
            });
            if renames {
                let kept = kept.clone();
                menu = menu.child(MenuItem::new(text.rename).icon(IconName::Pencil).on_select(
                    move |_, _, cx| {
                        kept.update(cx, |kept, cx| {
                            kept.to_field = true;
                            kept.renaming = true;
                            cx.notify();
                        })
                    },
                ));
            }
            if let Some(make) = make_task {
                if renames {
                    menu = menu.child(MenuSeparator::new());
                }
                let mut group = MenuGroup::new(text.make_task);
                for ChatBarProject { id, project } in chat.projects {
                    let make = make.clone();
                    group = group.child(
                        MenuItem::new(project.name)
                            .lead(ProjectMark::new(project.seed, project.ink).size(16.))
                            .on_select(move |_, window, cx| make(&id, window, cx)),
                    );
                }
                menu = menu.child(group);
            }
            if let Some(archive) = chat.on_archive {
                if renames || makes {
                    menu = menu.child(MenuSeparator::new());
                }
                menu = menu.child(
                    MenuItem::new(text.archive)
                        .icon(IconName::Archive)
                        .on_select(move |_, window, cx| archive(window, cx)),
                );
            }
            moves = moves.element(menu);
        }
        // Renamed, or left as it was: the next time the menu shuts, its button has the focus again.
        if kept.read(cx).to_field && !kept.read(cx).renaming {
            kept.update(cx, |kept, _| kept.to_field = false);
        }
        el(&STYLES, "bar").tag("header").on(div().id(id)).child(
            el(&STYLES, "row")
                .child(el(&STYLES, "crumb").element(crumb))
                .child(moves),
        )
    }
}
