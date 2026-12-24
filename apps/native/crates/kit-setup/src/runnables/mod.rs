//! `setup/Runnables`: what a project runs, kept by the person (ADR-044): adding something more to run, three ways
//! (typing its command, picking from the repository's `package.json` scripts, or asking the coordinator to work it
//! out); changing one; and the whole list, in the person's order, the first its default, to reorder by dragging, edit
//! and remove. Each is a dialog the consumer mounts to open (`AddRunnable`, `EditRunnable`, `Runnables`), the list
//! itself (`RunnableList`) on a page of the project's settings or in the dialog.
//!
//! `AddWay` and `RunFrom` are `chrome/RunButton`'s types, which another area's crate can't be imported for: they are
//! written here as the web writes them.

mod add;
mod dragging;
mod edit;
mod list;

#[cfg(test)]
mod drawn;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use althar_kit::{
    css::Module,
    foundations::IconName,
    primitives::{Button, ButtonVariant, Dialog, SelectOption},
};
use althar_words::{types::RunnablesText, words};
use gpui_kit::{App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window};
use serde::Deserialize;

pub use add::{AddRunnable, AddRunnableProps, Typed, add_ready, script_matches};
pub use dragging::{Dragged, follow, moved, place_of};
pub use edit::{Changed, EditRunnable, EditRunnableProps, kept_command};
pub use list::{LONG_LIST, RunKind, RunnableList, RunnableListProps, kind_of};

static STYLES: Module = Module::new("setup/Runnables/Runnables.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// How something to run is added (`chrome/RunButton`'s `AddWay`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AddWay {
    #[default]
    Type,
    Scripts,
    Ask,
}

impl AddWay {
    fn as_str(self) -> &'static str {
        match self {
            AddWay::Type => "type",
            AddWay::Scripts => "scripts",
            AddWay::Ask => "ask",
        }
    }

    fn from_value(value: &str) -> AddWay {
        match value {
            "scripts" => AddWay::Scripts,
            "ask" => AddWay::Ask,
            _ => AddWay::Type,
        }
    }
}

/// Who said how one runs (`chrome/RunButton`'s `RunFrom`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunFrom {
    #[default]
    Repository,
    Person,
    Coordinator,
    Agent,
}

/// A script in the project's `package.json` files, not kept yet.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PickableScript {
    pub id: SharedString,
    /// The command that runs it from its repository's root.
    pub command: SharedString,
    /// What the script itself says.
    pub body: SharedString,
    /// Its repository, said where the project has more than one.
    pub repository: Option<SharedString>,
}

/// One of what the project runs, as the list shows it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListedRunnable {
    pub id: SharedString,
    pub name: Option<SharedString>,
    pub command: SharedString,
    /// Where it runs and who said how, in a line: althar · Added by you.
    pub about: SharedString,
    /// Who said how it runs: in a long list, a way to find the person's own.
    pub from: Option<RunFrom>,
}

/// The repositories as a select's options.
fn repository_options(repositories: &[SharedString]) -> Vec<SelectOption> {
    repositories
        .iter()
        .map(|one| SelectOption {
            value: one.clone(),
            label: one.clone(),
            disabled: false,
        })
        .collect()
}

/// The name a person typed, or `None` where there is none.
pub fn named(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (!typed.is_empty()).then(|| typed.to_string())
}

/// The whole list, in a dialog: the way to add another under it, and Done.
#[derive(IntoElement)]
pub struct Runnables {
    id: ElementId,
    project: SharedString,
    list: RunnableList,
    on_add: Option<Then>,
    on_close: Option<Then>,
}

impl Runnables {
    pub fn new(
        id: impl Into<ElementId>,
        project: impl Into<SharedString>,
        list: RunnableList,
    ) -> Runnables {
        Runnables {
            id: id.into(),
            project: project.into(),
            list,
            on_add: None,
            on_close: None,
        }
    }

    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Runnables {
        self.on_add = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Runnables {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Runnables {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t: RunnablesText = words().kit.setup.runnables;
        let id = self.id;
        // Focus goes to Done as it opens, not to a grip, whose tooltip would open over the list.
        let done_focus = althar_kit::control::focus_handle(&sub(&id, "done"), window, cx);
        let on_close = self.on_close;
        let close = move |window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_close {
                on(window, cx);
            }
        };
        let on_add = self.on_add;
        let add = Button::new(sub(&id, "add"), t.add)
            .variant(ButtonVariant::Quiet)
            .icon(IconName::Plus)
            .class(&STYLES, "remove")
            .on_click(move |_, window, cx| {
                if let Some(on) = &on_add {
                    on(window, cx);
                }
            });
        let done = Button::new(sub(&id, "done"), t.done)
            .variant(ButtonVariant::Ink)
            .track_focus(&done_focus)
            .on_click({
                let close = close.clone();
                move |_, window, cx| close(window, cx)
            });
        let holding = self.list.holding.clone();
        Dialog::new(id.clone(), t.title(&self.project), close)
            .on_escape_key_down(move |key, _, _| {
                if holding.get() {
                    key.prevent_default();
                }
            })
            .description(t.description)
            .width(640.)
            .auto_focus(&done_focus)
            .actions([add.into_any_element(), done.into_any_element()])
            .child(self.list)
    }
}
