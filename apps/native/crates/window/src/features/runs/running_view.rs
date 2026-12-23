//! The Run button and, on the project, where it runs beside it (`Runs.tsx`), over [`Running`], with the dialogs they
//! open. A project's header and a task's bar draw the same.
//!
//! Not ported: a terminal from the list, until the window has its foot.

use std::rc::Rc;

use althar_kit_chrome::run_button::{
    AddWay, RunButton, RunButtonProps, RunState, RunTarget, RunTargetRun,
};
use althar_kit_chrome::run_place::{
    BranchChoice as KitChoice, PlaceKind as KitKind, RunPlace as KitPlace, RunPlacePicker,
    RunPlaceProps, RunRepository as KitRepository,
};
use althar_kit_setup::runnables::AddWay as DialogWay;
use gpui_kit::{AnyElement, App, IntoElement as _, Window};

use super::dialogs_view::{RunDialog, RunDialogs};
use super::places::{BranchChoice, PlaceKind, RunPlace, Target, TargetRun};
use super::running::{Have, Running};
use crate::features::browser::host::open_run;
use crate::features::browser::opener::run_opened_of;
use crate::features::settings::choices::alike;

type OnConnect = Rc<dyn Fn(&mut Window, &mut App)>;
pub type OnTerminal = Rc<dyn Fn(&mut Window, &mut App)>;

/// The Run button, its place and their dialogs, as one screen has them.
#[derive(Clone)]
pub struct RunsView {
    pub running: Running,
    pub dialogs: RunDialogs,
    /// Opens where a code host is connected.
    pub on_connect: Option<OnConnect>,
    /// Opens a terminal where the screen is, as its key does.
    pub on_terminal: OnTerminal,
}

/// What it draws: in the header's actions, and over the screen.
pub struct RunsDrawn {
    pub place: Option<AnyElement>,
    pub button: AnyElement,
    pub over: Option<AnyElement>,
}

fn kit_choice(choice: BranchChoice) -> KitChoice {
    match choice {
        BranchChoice::Pull {
            number,
            name,
            title,
            branch,
            author,
            draft,
            fork,
            repository,
        } => KitChoice::Pull {
            number,
            name,
            title,
            branch,
            author,
            draft,
            fork,
            repository,
        },
        BranchChoice::Branch { branch, repository } => KitChoice::Branch { branch, repository },
    }
}

fn choice_of(choice: KitChoice) -> BranchChoice {
    match choice {
        KitChoice::Pull {
            number,
            name,
            title,
            branch,
            author,
            draft,
            fork,
            repository,
        } => BranchChoice::Pull {
            number,
            name,
            title,
            branch,
            author,
            draft,
            fork,
            repository,
        },
        KitChoice::Branch { branch, repository } => BranchChoice::Branch { branch, repository },
    }
}

fn kit_place(place: RunPlace) -> KitPlace {
    KitPlace {
        key: place.key,
        kind: match place.kind {
            PlaceKind::Main => KitKind::Main,
            PlaceKind::Task => KitKind::Task,
            PlaceKind::Pull => KitKind::Pull,
            PlaceKind::Branch => KitKind::Branch,
        },
        label: place.label,
        detail: place.detail,
        running: place.running,
        failed: place.failed,
        choice: place.choice.map(kit_choice),
        several: place.several,
    }
}

fn place_of(place: KitPlace) -> RunPlace {
    RunPlace {
        key: place.key,
        kind: match place.kind {
            KitKind::Main => PlaceKind::Main,
            KitKind::Task => PlaceKind::Task,
            KitKind::Pull => PlaceKind::Pull,
            KitKind::Branch => PlaceKind::Branch,
        },
        label: place.label,
        detail: place.detail,
        running: place.running,
        failed: place.failed,
        choice: place.choice.map(choice_of),
        several: place.several,
    }
}

fn kit_run(run: TargetRun) -> RunTargetRun {
    let none = RunTargetRun::default();
    match run {
        TargetRun::Fetching => RunTargetRun {
            state: RunState::Fetching,
            ..none
        },
        TargetRun::Unfetched { why, since } => RunTargetRun {
            state: RunState::Unfetched,
            why: Some(why.into()),
            since: Some(since.into()),
            ..none
        },
        TargetRun::Starting { pending } => RunTargetRun {
            state: RunState::Starting,
            pending,
            ..none
        },
        TargetRun::Running { url, on, since } => RunTargetRun {
            state: RunState::Running,
            url: url.map(Into::into),
            on: on.map(Into::into),
            since: Some(since.into()),
            ..none
        },
        TargetRun::Ended { code, since } => RunTargetRun {
            state: RunState::Ended,
            code,
            since: Some(since.into()),
            ..none
        },
    }
}

fn kit_target(target: Target) -> RunTarget {
    RunTarget {
        id: target.id.into(),
        name: target.name.map(Into::into),
        command: target.command.into(),
        from: alike(&target.from).unwrap_or_default(),
        run: target.run.map(kit_run),
    }
}

impl RunsView {
    pub fn set_shown(&self, shown: bool) {
        self.running.set_shown(shown);
        self.dialogs.model.set_shown(shown);
    }

    pub fn draw(&self, have: Have) -> RunsDrawn {
        self.running.tell(have.clone());
        RunsDrawn {
            place: self.place(),
            button: self.button(),
            over: self
                .dialogs
                .draw(&have.project, &self.running.repository_names()),
        }
    }

    fn place(&self) -> Option<AnyElement> {
        let now = self.running.switcher()?;
        let props = RunPlaceProps {
            current: kit_place(now.current),
            places: now.places.into_iter().map(kit_place).collect(),
            remote: now
                .remote
                .map(|all| all.into_iter().map(kit_choice).collect()),
            note: now.note.map(Into::into),
            problem: None,
            create_from: now.create_from,
            repositories: now.repositories.map(|all| {
                all.into_iter()
                    .map(|one| KitRepository {
                        name: one.name,
                        default_branch: one.default_branch,
                        branch: one.branch,
                    })
                    .collect()
            }),
            hosts: now.hosts,
            searching: now.searching,
            query: Some(now.query),
            default_query: String::new(),
            open: Some(now.open),
            default_open: false,
        };
        let (picks, creates, types, opens) = (
            self.running.clone(),
            self.running.clone(),
            self.running.clone(),
            self.running.clone(),
        );
        let mut picker = RunPlacePicker::new("run-place", props)
            .on_pick(move |place, _, _| picks.picks(place_of(place)))
            .on_create(move |branch, repository, _, _| {
                creates.creates(&branch, repository.as_deref())
            })
            .on_query_change(move |query, _, _| types.types(&query))
            .on_open_change(move |open, _, _| opens.opens(open));
        if let Some(connect) = self.on_connect.clone() {
            picker = picker.on_connect(move |_, window, cx| connect(window, cx));
        }
        Some(picker.into_any_element())
    }

    fn button(&self) -> AnyElement {
        let props = RunButtonProps {
            targets: self.running.targets().into_iter().map(kit_target).collect(),
            ..Default::default()
        };
        let (runs, stops, opens, clears) = (
            self.running.clone(),
            self.running.clone(),
            self.running.clone(),
            self.running.clone(),
        );
        let (adds, edits) = (self.dialogs.clone(), self.dialogs.clone());
        let (owner, terminal) = (self.running.owner().to_owned(), self.on_terminal.clone());
        RunButton::new("run", props)
            .on_run(move |id, _, _| runs.runs(id))
            .on_stop(move |id, _, _| stops.stops(id))
            .on_open(move |id, _, cx| {
                // Beside the conversation on screen; the person's browser where it can have no page.
                let Some(launch) = opens.live(id) else { return };
                if let Some(url) = &launch.url {
                    open_run(Some(&owner), url, Some(run_opened_of(&launch)), None, cx);
                }
            })
            .on_clear(move |id, _, _| clears.clears(id))
            // Asking needs no dialog: it goes straight to the coordinator's composer.
            .on_add(move |way, window, cx| match way {
                AddWay::Ask => (adds.on_ask)(window, cx),
                AddWay::Type => adds.show(Some(RunDialog::Add(DialogWay::Type))),
                AddWay::Scripts => adds.show(Some(RunDialog::Add(DialogWay::Scripts))),
            })
            .on_edit(move |_, _| edits.show(Some(RunDialog::List)))
            .on_terminal(move |window, cx| terminal(window, cx))
            .into_any_element()
    }
}
