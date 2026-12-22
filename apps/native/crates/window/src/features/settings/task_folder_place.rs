//! Where new tasks' folders go (DEV-145), as Settings › Work on this computer shows it (`useTaskFolderPlace.ts`): read as
//! the page opens and again each time the window comes back to the front, so a drive taken out or put back shows. Going
//! back to the default shows at once and is undone, with a line, where the app couldn't keep it; another folder comes
//! from the system's picker, its answer when the person picks. A read that began before a change, or ends while one is
//! under way, is dropped, so it never puts the old place back; of changes, the last one asked for counts.

use std::rc::Rc;

use althar_words::words;
use futures_lite::future::BoxedLocal;

use crate::host::{Hosted, PlacedBy, TaskFolderPlace, TaskFoldersHost};
use crate::model::{Scope, State};

#[derive(Default)]
struct Inner {
    /// None until it is read.
    place: Option<TaskFolderPlace>,
    error: Option<String>,
    /// Changes asked for, and those still under way.
    changes: u64,
    pending: u64,
    reads: u64,
}

pub struct TaskFolderPlaceModel {
    host: Rc<dyn TaskFoldersHost>,
    state: State<Inner>,
}

impl TaskFolderPlaceModel {
    /// None where this window can't choose it.
    pub fn new(host: &Hosted, scope: &Scope) -> Option<Rc<TaskFolderPlaceModel>> {
        let model = Rc::new(TaskFolderPlaceModel {
            host: host.task_folders()?,
            state: State::new(Inner::default(), scope),
        });
        model.read();
        Some(model)
    }

    pub fn now(&self) -> Option<TaskFolderPlace> {
        self.state.read(|state| state.place.clone())
    }

    /// What went wrong just now: a pick refused, the folder that couldn't be shown.
    pub fn error(&self) -> Option<String> {
        self.state.read(|state| state.error.clone())
    }

    pub fn read(&self) {
        let (mine, since) = self.state.quietly(|state| {
            state.reads += 1;
            (state.reads, state.changes)
        });
        let (reading, state) = (self.host.read(), self.state.clone());
        self.state.scope().detach(async move {
            let read = reading.await;
            state.update_if(|state| {
                let current = state.reads == mine && state.changes == since && state.pending == 0;
                if current {
                    match read {
                        Ok(place) => state.place = Some(place),
                        Err(why) => state.error = Some(why),
                    }
                }
                current
            });
        });
    }

    /// Follows a change's answer, where it is still the last one asked for.
    fn latest<A: 'static>(
        &self,
        answer: BoxedLocal<Result<A, String>>,
        then: impl FnOnce(&mut Inner, Result<A, String>) + 'static,
    ) {
        let mine = self.state.quietly(|state| {
            state.changes += 1;
            state.pending += 1;
            state.changes
        });
        let state = self.state.clone();
        self.state.scope().detach(async move {
            let answer = answer.await;
            state.update(|state| {
                state.pending -= 1;
                if state.changes == mine {
                    then(state, answer);
                }
            });
        });
    }

    /// Another folder, from the system's picker, which is what the press shows.
    pub fn choose(&self) {
        self.state.update_if(|state| state.error.take().is_some());
        self.latest(self.host.choose(), |state, answer| match answer {
            Ok(None) => {}
            Ok(Some(place)) => state.place = Some(place),
            Err(why) => state.error = Some(why),
        });
    }

    pub fn use_default(&self) {
        let Some(before) = self.now() else {
            return;
        };
        // Shown at once: the default, from the platform, with nothing wrong.
        self.state.update(|state| {
            state.error = None;
            state.place = Some(TaskFolderPlace {
                shown: before.default_folder.clone(),
                crumbs: before.default_crumbs.clone(),
                in_use: before.default_folder.clone(),
                from: PlacedBy::Default,
                trouble: None,
                free: (before.free)
                    .filter(|_| before.trouble.is_none() && before.from == PlacedBy::Default),
                ..before.clone()
            });
        });
        self.latest(self.host.use_default(), move |state, answer| match answer {
            Ok(place) => state.place = Some(place),
            Err(why) => {
                let t = words().app.settings.task_folder_place;
                state.error = Some(t.not_back(&before.default_folder, &why));
                state.place = Some(before);
            }
        });
    }

    pub fn show(&self) {
        self.state.update_if(|state| state.error.take().is_some());
        let (showing, state) = (self.host.show(), self.state.clone());
        self.state.scope().detach(async move {
            if let Err(why) = showing.await {
                state.update(|state| state.error = Some(why));
            }
        });
    }
}
