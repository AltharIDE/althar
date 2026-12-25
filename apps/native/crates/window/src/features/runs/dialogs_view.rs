//! The dialogs for what a project runs (the renderer's `RunDialogs`): adding one, three ways, and changing one. Each says
//! only what went wrong in it, and adding reads the repositories' scripts.

use std::cell::Cell;
use std::rc::Rc;

use althar_contract::Runnable;
use althar_kit_setup::runnables::{
    AddRunnable, AddRunnableProps, AddWay, EditRunnable, EditRunnableProps, ListedRunnable,
    PickableScript, RunFrom, RunnableList, RunnableListProps, Runnables,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};

use super::model::{Keeping, RunsModel, script_id};
use crate::features::settings::choices::alike;
use crate::model::State;

pub type OnAsk = Rc<dyn Fn(&mut Window, &mut App)>;

/// Which dialog is open: adding one, a way; the whole list; or changing one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunDialog {
    Add(AddWay),
    List,
    Edit(String),
}

/// The dialogs, over what the project runs.
#[derive(Clone)]
pub struct RunDialogs {
    pub model: RunsModel,
    pub showing: State<Option<RunDialog>>,
    /// Asks the coordinator to work out what the project runs, in its conversation.
    pub on_ask: OnAsk,
    /// Where changing one goes back to once kept, removed or closed: the list it was opened from, or nothing where the
    /// list is on the page.
    pub after_edit: Option<RunDialog>,
    /// How many have been opened or closed: one kept once it is gone closes none opened since.
    pub opened: Rc<Cell<u64>>,
}

/// One of what the project runs, as the list shows it: where it runs, and who said how.
fn listed_of(one: &Runnable) -> ListedRunnable {
    let from = words().kit.chrome.run_button.from;
    let said = match alike(&one.from) {
        Some(RunFrom::Agent) => from.agent,
        Some(RunFrom::Person) => from.person,
        _ => from.repository,
    };
    ListedRunnable {
        id: one.id.clone().into(),
        name: one.name.clone().map(Into::into),
        command: one.command.clone().into(),
        about: format!("{} · {said}", one.repository).into(),
        from: alike(&one.from),
    }
}

impl RunDialogs {
    pub fn show(&self, next: Option<RunDialog>) {
        self.opened.set(self.opened.get() + 1);
        self.model.dismiss_error();
        if matches!(next, Some(RunDialog::Add(_))) {
            self.model.read_scripts();
        }
        self.showing.set(next);
    }

    /// The one open; `project` is the project's name, and `repositories` its own, by name.
    pub fn draw(&self, project: &str, repositories: &[String]) -> Option<AnyElement> {
        match self.showing.cloned()? {
            RunDialog::Add(way) => Some(self.adding(way, repositories)),
            RunDialog::List => Some(self.listing(project)),
            RunDialog::Edit(id) => {
                let one = self.model.shown()?.into_iter().find(|one| one.id == id)?;
                Some(self.editing(&one, repositories))
            }
        }
    }

    /// Closes the one open now, and never one opened after it.
    pub fn closes(&self) -> impl Fn() + Clone + 'static {
        self.gives_way(None)
    }

    fn goes_back(&self) -> impl Fn() + Clone + 'static {
        self.gives_way(self.after_edit.clone())
    }

    fn gives_way(&self, to: Option<RunDialog>) -> impl Fn() + Clone + 'static {
        let (me, this) = (self.clone(), self.opened.get());
        move || {
            if me.opened.get() == this {
                me.show(to.clone());
            }
        }
    }

    fn listing(&self, project: &str) -> AnyElement {
        let listed = self.model.shown().unwrap_or_default();
        let ids: Vec<String> = listed.iter().map(|one| one.id.clone()).collect();
        let (orders, firsts, drops) = (self.model.clone(), self.model.clone(), self.model.clone());
        let (edits, adds, close) = (self.clone(), self.clone(), self.closes());
        let list = RunnableList::new(
            "runnables-list",
            RunnableListProps {
                runnables: listed.iter().map(listed_of).collect(),
                error: self.model.error().map(Into::into),
                ..Default::default()
            },
        )
        .on_order(move |next, _, _| orders.order(next.iter().map(ToString::to_string).collect()))
        .on_default(move |id, _, _| {
            let rest = ids.iter().filter(|one| one.as_str() != id.as_ref());
            firsts.order(
                std::iter::once(id.to_string())
                    .chain(rest.cloned())
                    .collect(),
            );
        })
        .on_edit(move |id, _, _| edits.show(Some(RunDialog::Edit(id.to_string()))))
        .on_remove(move |id, _, _| drops.drop_one(id));
        Runnables::new("runnables", project.to_owned(), list)
            .on_add(move |_, _| adds.show(Some(RunDialog::Add(AddWay::Type))))
            .on_close(move |_, _| close())
            .into_any_element()
    }

    fn adding(&self, way: AddWay, repositories: &[String]) -> AnyElement {
        let fresh = self.model.fresh_scripts();
        let several = repositories.len() > 1;
        let scripts = fresh.as_ref().map(|all| {
            all.iter()
                .map(|script| PickableScript {
                    id: script_id(script).into(),
                    command: script.command.clone().into(),
                    body: script.body.clone().into(),
                    // With more than one repository, the same script can be in each: each says which.
                    repository: several.then(|| script.repository.clone().into()),
                })
                .collect()
        });
        let (typing, picking, asking) = (self.model.clone(), self.model.clone(), self.clone());
        let (typed, picked_all, close) = (self.closes(), self.closes(), self.closes());
        AddRunnable::new(
            "add-runnable",
            AddRunnableProps {
                way,
                repositories: repositories.iter().cloned().map(Into::into).collect(),
                scripts,
                busy: self.model.busy(),
                error: self.model.error().map(Into::into),
            },
        )
        .on_add(move |one, _, _| {
            typing.keep(
                Keeping {
                    id: None,
                    name: one.name.clone(),
                    command: Some(one.command.clone()),
                    repository: one.repository.clone(),
                },
                typed.clone(),
            );
        })
        .on_add_scripts(move |ids: &[SharedString], _, _| {
            let scripts: Vec<_> = fresh
                .iter()
                .flatten()
                .filter(|script| ids.iter().any(|id| id.as_ref() == script_id(script)))
                .cloned()
                .collect();
            picking.keep_scripts(&scripts, picked_all.clone());
        })
        .on_ask(move |window, cx| {
            asking.show(None);
            (asking.on_ask)(window, cx);
        })
        .on_close(move |_, _| close())
        .into_any_element()
    }

    fn editing(&self, one: &Runnable, repositories: &[String]) -> AnyElement {
        let (saving, dropping) = (self.model.clone(), self.model.clone());
        let (saved, dropped, close) = (self.goes_back(), self.goes_back(), self.goes_back());
        let (id, gone) = (one.id.clone(), one.id.clone());
        let mut all: Vec<SharedString> = repositories.iter().cloned().map(Into::into).collect();
        if all.is_empty() {
            all.push(one.repository.clone().into());
        }
        EditRunnable::new(
            SharedString::from(format!("edit-runnable-{}", one.id)),
            EditRunnableProps {
                name: one.name.clone().map(Into::into),
                command: one.command.clone().into(),
                own: one.own,
                from: alike(&one.from).unwrap_or(RunFrom::Repository),
                repository: one.repository.clone().into(),
                repositories: all,
                busy: self.model.busy(),
                error: self.model.error().map(Into::into),
            },
        )
        .on_save(move |changed, _, _| {
            saving.keep(
                Keeping {
                    id: Some(id.clone()),
                    name: changed.name.clone(),
                    command: changed.command.clone(),
                    repository: Some(changed.repository.clone()),
                },
                saved.clone(),
            );
        })
        // Gone at once, and back to where it was opened from; where it couldn't be removed, the list says why.
        .on_remove(move |_, _| {
            dropped();
            dropping.drop_one(&gone);
        })
        .on_close(move |_, _| close())
        .into_any_element()
    }
}
