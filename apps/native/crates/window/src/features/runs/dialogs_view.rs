//! The dialogs for what a project runs (the renderer's `RunDialogs`): adding one, three ways, and changing one. Each says
//! only what went wrong in it, and adding reads the repositories' scripts.

use std::rc::Rc;

use althar_contract::Runnable;
use althar_kit_setup::runnables::{
    AddRunnable, AddRunnableProps, AddWay, EditRunnable, EditRunnableProps, PickableScript, RunFrom,
};
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};

use super::model::{Keeping, RunsModel, script_id};
use crate::features::settings::choices::alike;
use crate::model::State;

type OnAsk = Rc<dyn Fn(&mut Window, &mut App)>;

/// Which dialog is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunDialog {
    Add,
    Edit(String),
}

/// The dialogs, over what the project runs.
#[derive(Clone)]
pub struct RunDialogs {
    pub model: RunsModel,
    pub showing: State<Option<RunDialog>>,
    /// Asks the coordinator to work out what the project runs, in its conversation.
    pub on_ask: OnAsk,
}

impl RunDialogs {
    pub fn show(&self, next: Option<RunDialog>) {
        self.model.dismiss_error();
        if next == Some(RunDialog::Add) {
            self.model.read_scripts();
        }
        self.showing.set(next);
    }

    /// The one open; `repositories` are the project's, by name.
    pub fn draw(&self, repositories: &[String]) -> Option<AnyElement> {
        match self.showing.cloned()? {
            RunDialog::Add => Some(self.adding(repositories)),
            RunDialog::Edit(id) => {
                let one = self.model.shown()?.into_iter().find(|one| one.id == id)?;
                Some(self.editing(&one, repositories))
            }
        }
    }

    fn closes(&self) -> impl Fn() + Clone + 'static {
        let me = self.clone();
        move || me.show(None)
    }

    fn adding(&self, repositories: &[String]) -> AnyElement {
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
                way: AddWay::Type,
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
        let (saved, dropped, close) = (self.closes(), self.closes(), self.closes());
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
