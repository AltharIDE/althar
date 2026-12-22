//! Settings › Computers (`ComputersSection.tsx`): where the workspace's agents run (ADR-103). The workspace, with its
//! readings as the load meter's peek has them and, opened out, its Agents at once; its workers, each where it stands,
//! opened out to what it runs, what it has free, what it is, and taking it out; and Add a worker, which says what it
//! takes. What is opened out is in the address, so the peek's row for a worker opens it here. The workspace is read
//! every three seconds while the section shows, and so are its workers. It is the window's workspace it reads: in a
//! window on a Linux workspace, that workspace by its name. Adding a worker, picking its projects and taking it out are
//! where this connection may; its agents sign in from here over the SSH address it was set up at. A workspace that takes
//! workers only by its operator's certificates gets the commands that add one by hand.
//!
//! Under them, the phones paired with the workspace, each with Remove and, where this window may let it, whether it
//! approves, and Pair a phone…; in a window that may not pair one, where that's done instead.
//!
//! Not ported: Althar Cloud's line, which no workspace has yet.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Workspace, code_words};
use althar_contract::{
    ErrorCode, ErrorCodeForbidden, ErrorCodeForbiddenWhy, Load, ProjectList, WorkspaceWorker,
    WorkspaceWorkers, calls,
};
use althar_kit::css::{Module, el};
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant, Problem, fewer_of};
use althar_kit_setup::computers::AddWorkerDialog;
use althar_kit_setup::computers::by_hand::AddWorkerByHandDialog;
use althar_kit_setup::computers::overview::{
    ComputerAway, ComputerCalls, ComputerWorker, ComputerWorkers, ComputerWorkspace, Computers,
    ProjectPick,
};
use althar_kit_setup::computers::worker_sheet::{SignInStep, WorkerSignInView};
use althar_kit_setup::phones::{
    PairPhoneTile, PhoneApproval, PhoneApprovalActions, PhoneList, PhoneListProps,
};
use althar_kit_setup::relay::RelayFar;
use althar_kit_setup::{
    AgentsAtOnce, AgentsAtOnceProps, AtOnceMachine, FewerForNow, SettingGroup, SettingList,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _,
};
use jiff::Timestamp;

use super::add_worker::{AddWorker, Outside};
use super::choices::{Choices, alike};
use super::page::held_settings;
use super::sections_view::{MOST_AT_ONCE, at_once_note, failed};
use super::task_folders::TaskFoldersModel;
use super::task_folders_view::task_folders;
use crate::features::phones::approvals::{Approval, Approvals};
use crate::features::phones::model::PairedPhones;
use crate::features::phones::view::{PhonesDialog, listed};
use crate::features::start::model::StartModel;
use crate::features::tabs::load::{SLOTS, glance_of};
use crate::features::tabs::load_view::{agents_of, drawn_glance};
use crate::features::updates::view::update_of;
use crate::features::workspaces::holds_view::Holds;
use crate::features::workspaces::window_workspace::{Away, WindowWorkspace, workspace_of};
use crate::host::Hosted;
use crate::model::{Scope, State};
use crate::navigation::place::Place;
use crate::shared::computers::computer_workers::{computer_worker_of, with_check, workers};
use crate::shared::computers::places::PlacesModel;
use crate::shared::computers::polled::Polled;
use crate::shared::computers::worker_check::{WorkerChecks, WorkerReaches, checked_worker};
use crate::shared::computers::worker_presses::WorkerPresses;
use crate::shared::computers::worker_reach::{Between, away_facts_of, away_line_of, away_view_of};
use crate::shared::computers::worker_release::WorkerRelease;
use crate::shared::computers::worker_sign_in::{Step as SignStep, WorkerSignIns};
use crate::shared::computers::worker_updates::{WorkerUpdates, updated_of};
use crate::shared::relay::view::RelayPlace;
use crate::shared::words::device;
use crate::views::{Goes, Going};

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

/// What of the settings the section is drawn from, beside its own.
pub struct Around<'a> {
    pub choices: &'a Rc<Choices>,
    pub start: &'a Rc<StartModel>,
    pub goes: &'a Goes,
}

/// The section, and what it holds while it shows.
pub struct ComputersSection {
    workspace: Rc<Workspace>,
    away: Option<Away>,
    host: Hosted,
    load: Polled<Load>,
    places: PlacesModel,
    workers: Polled<WorkspaceWorkers>,
    projects: Watch<ProjectList>,
    presses: Rc<WorkerPresses>,
    updates: WorkerUpdates,
    /// What they are brought to.
    release: WorkerRelease,
    _updates: Rc<Scope>,
    signing: Rc<WorkerSignIns>,
    checks: Rc<WorkerChecks>,
    reaches: Rc<WorkerReaches>,
    adder: Rc<AddWorker>,
    /// Finished tasks' folders on another workspace's disk: under it, opened out, after its agents at once.
    folders: Option<Rc<TaskFoldersModel>>,
    phones: Rc<PairedPhones>,
    /// Reaching this computer from anywhere: at the head, and at Add a worker's foot, each signing in in place.
    relay: Option<RelayPlace>,
    relay_for_worker: Option<RelayPlace>,
    approvals: Rc<Approvals>,
    /// Pair a phone, over the section until it is closed.
    pairing: Rc<RefCell<Option<Entity<PhonesDialog>>>>,
    /// The computer opened out: the workspace, or a worker by its id.
    opened: State<Option<String>>,
    /// The workers as last read, so what follows from a read is done once for each.
    heard: RefCell<Option<Rc<WorkspaceWorkers>>>,
}

/// How many agents may start now, where that is fewer than the setting: short of memory, or processes.
pub(super) fn fewer_now(places: &PlacesModel) -> Option<FewerForNow> {
    (places.places())
        .and_then(|places| fewer_of(&agents_of(&places)))
        .map(|(at_once, why)| FewerForNow { at_once, why })
}

impl ComputersSection {
    pub fn new(
        workspace: Rc<Workspace>,
        away: Option<Away>,
        host: Hosted,
        goes: &Goes,
        scope: &Scope,
        cx: &App,
    ) -> ComputersSection {
        let here = workspace_of(&workspace, away.as_ref());
        // Its agents sign in over the SSH address the workspace gives, with the person's own SSH: only from a window
        // that may manage the workspace's workers, never one paired over the network.
        let bridge = host.workers().filter(|_| here.can_manage_workers);
        let updates = WorkerUpdates::of(&workspace);
        let told = scope.clone();
        let projects = workspace
            .reads()
            .watch(&keys::projects(), true, move || told.changed());
        let opens = goes.clone();
        let async_cx = cx.to_async();
        let adder = AddWorker::new(
            workspace.clone(),
            bridge.clone(),
            Outside {
                here: !here.standalone,
                workspace: here.name.clone(),
                added: Box::new(move |id| {
                    let going = Going::OpenComputer(Some(id.to_owned()));
                    async_cx.update(|cx| opens.tell(going, cx));
                }),
            },
            scope,
        );
        ComputersSection {
            load: Polled::new(workspace.clone(), keys::load, scope),
            places: PlacesModel::new(workspace.clone(), scope),
            workers: workers(&workspace, scope),
            projects,
            presses: Rc::new(WorkerPresses::new(workspace.clone(), scope)),
            _updates: updates.hear(scope),
            release: WorkerRelease::new(host.workers(), scope),
            updates,
            signing: WorkerSignIns::new(bridge.clone(), scope),
            checks: Rc::new(WorkerChecks::new(bridge.clone(), scope)),
            reaches: Rc::new(WorkerReaches::new(bridge, scope)),
            adder,
            folders: (here.standalone).then(|| TaskFoldersModel::new(workspace.clone(), scope)),
            phones: PairedPhones::new(workspace.clone(), scope),
            relay: RelayPlace::new(&workspace, host.clone(), scope),
            relay_for_worker: RelayPlace::new(&workspace, host.clone(), scope),
            approvals: Approvals::new(workspace.clone(), scope),
            pairing: Rc::default(),
            opened: State::new(None, scope),
            heard: RefCell::default(),
            workspace,
            away,
            host,
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.load.set_shown(shown);
        self.places.set_shown(shown);
        self.workers.set_shown(shown);
        self.projects.set_shown(shown);
        if let Some(folders) = &self.folders {
            folders.set_shown(shown);
        }
    }

    /// Opens a computer out; none for all of them.
    pub fn open(&self, id: Option<String>) {
        self.opened.set(id);
    }

    pub fn add_worker(&self) {
        self.adder.open();
    }

    fn here(&self) -> WindowWorkspace {
        workspace_of(&self.workspace, self.away.as_ref())
    }

    /// The workers were read again: what was held over them until they said so is let go, and one opened out that isn't
    /// connected is asked at once whether it reaches its workspace, so its view opens on why rather than on a press.
    fn follow(&self, workers: Option<&Rc<WorkspaceWorkers>>) {
        let Some(workers) = workers else {
            return;
        };
        let read = !(self.heard.borrow().as_ref()).is_some_and(|heard| Rc::ptr_eq(heard, workers));
        if read {
            *self.heard.borrow_mut() = Some(workers.clone());
            self.signing.confirmed(&workers.workers);
            self.checks.confirmed(&workers.workers);
            self.reaches.confirmed(&workers.workers);
            self.adder.set_workers(Some(workers.clone()));
        }
        let opened = self.opened.cloned();
        let asks = (workers.workers.iter())
            .find(|one| Some(&one.worker_id) == opened.as_ref())
            .filter(|one| !one.connected && self.reaches.of(&one.worker_id).is_none());
        if let Some(worker) = asks {
            self.reaches.ask(worker, workers.addresses.as_deref());
        }
    }

    /// A worker as Computers has it, with what was pressed, checked and asked from here over what the workspace says.
    fn shown_of(
        &self,
        read: &WorkspaceWorker,
        workers: &WorkspaceWorkers,
        start: &StartModel,
        here: &WindowWorkspace,
    ) -> ComputerWorker {
        let check = self.checks.of(&read.worker_id);
        let mut worker = read.clone();
        if let Some(held) = self.signing.held(&read.worker_id) {
            worker.signed_in = Some(held);
        }
        let worker = checked_worker(&worker, check.as_ref());
        let agents = start.agents().unwrap_or_default();
        let name = |id: &str| {
            (agents.iter().find(|agent| agent.id == id))
                .map_or_else(|| id.to_owned(), |agent| agent.name.clone())
        };
        let signs_in = here.can_manage_workers && self.host.workers().is_some();
        let mut shown = with_check(
            computer_worker_of(&worker, &name, signs_in, &agents),
            check.as_ref(),
        );
        if !read.connected {
            let now = Timestamp::now();
            let mut facts = away_facts_of(read);
            // Not connected: never, or since when, and why where it was asked.
            if let Some(asked) = self.reaches.of(&read.worker_id) {
                facts.found = asked.found;
                facts.checking = asked.checking;
                facts.checked_at = asked.at.map(|at| at.to_string());
            }
            let between = Between {
                name: &shown.name,
                workspace: &here.name,
                addresses: workers.addresses.as_deref(),
            };
            shown.away = Some(ComputerAway {
                never: Some(facts.never),
                line: away_line_of(&here.name, &facts, now),
                reach: Some(away_view_of(between, &facts, now)),
            });
        }
        let said = self.updates.said();
        shown.update = updated_of(read, workers.release.as_deref(), &said).map(update_of);
        shown
    }

    fn calls(
        &self,
        here: &WindowWorkspace,
        read: Option<&Rc<WorkspaceWorkers>>,
        goes: &Goes,
    ) -> ComputerCalls {
        let find = {
            let read = read.cloned();
            move |id: &str| {
                let read = read.as_ref()?;
                read.workers.iter().find(|one| one.worker_id == id).cloned()
            }
        };
        let to = |goes: &Goes| {
            let goes = goes.clone();
            move |id: Option<String>, cx: &mut App| goes.tell(Going::OpenComputer(id), cx)
        };
        let (opens, leaves, tasks) = (to(goes), to(goes), goes.clone());
        let on = self.workspace.id.clone();
        let adder = self.adder.clone();
        let removes = self.presses.clone();
        let (updates, anyway, cancels) = (
            self.updates.clone(),
            self.updates.clone(),
            self.updates.clone(),
        );
        let mut calls = ComputerCalls {
            on_open: Some(Rc::new(move |id, _, cx| opens(id.map(str::to_owned), cx))),
            on_add: Some(Rc::new(move |_, _| adder.open())),
            on_remove: Some(Rc::new(move |id, _, cx| {
                leaves(None, cx);
                removes.remove(id);
            })),
            on_task: Some(Rc::new(move |id, _, cx| {
                tasks.go(Place::thread(id).in_workspace(on.clone()), cx);
            })),
            on_update: Some(Rc::new(move |ids, _, _| updates.update(ids, false))),
            on_update_anyway: Some(Rc::new(move |ids, _, _| anyway.update(ids, true))),
            on_cancel_update: Some(Rc::new(move |id, _, _| cancels.cancel(id))),
            kept: (here.older_workspace)
                .then(|| words().app.settings.setting.older_workspace(&here.name)),
            ..ComputerCalls::default()
        };
        if !here.can_manage_workers {
            return calls;
        }
        let (at_once, picks) = (self.presses.clone(), self.presses.clone());
        calls.on_at_once = Some(Rc::new(move |id, count, _, _| {
            at_once.set_at_once(id, count)
        }));
        let projects = self.all_projects();
        calls.on_projects = Some(Rc::new(move |id, picked, _, _| {
            let picked = (projects.iter())
                .filter(|project| picked.contains(&project.id))
                .map(|project| (project.id.clone(), project.name.clone()))
                .collect();
            picks.set_projects(id, picked);
        }));
        if self.host.workers().is_none() {
            return calls;
        }
        let signing = || self.signing.clone();
        let (signs, pastes, looks, ends) = (signing(), signing(), signing(), signing());
        let (checks, reaches, host) =
            (self.checks.clone(), self.reaches.clone(), self.host.clone());
        let (finds, found) = (find.clone(), find.clone());
        calls.on_sign_in = Some(Rc::new(move |id, agent, _, _| {
            if let Some(worker) = finds(id) {
                signs.start(&worker, agent);
            }
        }));
        calls.on_paste = Some(Rc::new(move |code, _, _| pastes.paste(code)));
        calls.on_check_sign_in = Some(Rc::new(move |_, _| looks.check()));
        calls.on_cancel_sign_in = Some(Rc::new(move |_, _| ends.cancel()));
        calls.on_check_worker = Some(Rc::new(move |id, _, _| {
            if let Some(worker) = found(id) {
                checks.check(&worker);
            }
        }));
        calls.on_open_link = Some(Rc::new(move |url, _, _| host.open_page(url)));
        // One opened out that isn't connected, where this window can reach it over SSH.
        let askable = (self.opened.cloned().as_deref().and_then(&find))
            .is_some_and(|worker| !worker.connected && worker.ssh.is_some());
        if askable {
            let addresses = read.and_then(|read| read.addresses.clone());
            calls.on_reach = Some(Rc::new(move |id, _, _| {
                if let Some(worker) = find(id) {
                    reaches.ask(&worker, addresses.as_deref());
                }
            }));
        }
        calls
    }

    fn all_projects(&self) -> Vec<ProjectPick> {
        (self.projects.data().iter())
            .flat_map(|list| &list.projects)
            .map(|project| ProjectPick {
                id: project.id.clone(),
                name: project.name.clone(),
            })
            .collect()
    }

    /// The workspace's own settings, opened out: its Agents at once, and another's finished tasks' folders.
    fn settings(&self, around: &Around, here: &WindowWorkspace) -> Vec<AnyElement> {
        let at_once = self.at_once(around.choices, here);
        let folders = (self.folders.as_ref())
            .and_then(|model| task_folders(model, false, around.goes, &self.workspace.id))
            .map(|folders| SettingList::new().child(folders).into_any_element());
        let parts: Vec<_> = at_once.into_iter().chain(folders).collect();
        if parts.is_empty() {
            return parts;
        }
        let holds = Holds::of(&self.workspace, here.name.clone());
        held_settings(&holds, "held-computer", parts)
    }

    fn at_once(&self, choices: &Rc<Choices>, here: &WindowWorkspace) -> Option<AnyElement> {
        let kept = choices.settings()?;
        let at_once = &kept.agents_at_once;
        let count = |count| -> u32 { alike(&count).unwrap_or(1) };
        let fewer = fewer_now(&self.places);
        let changes = choices.clone();
        let mut slider = AgentsAtOnce::new(
            "computers-at-once",
            AgentsAtOnceProps {
                count: count(at_once.count),
                own: Some(at_once.own.is_some()),
                machine: AtOnceMachine {
                    count: count(at_once.machine.count),
                    memory: at_once.machine.memory as f64,
                    cores: at_once.machine.cores as f64,
                },
                most: MOST_AT_ONCE,
                fewer,
                compact: false,
                disabled: !choices.takes::<calls::SetAgentsAtOnce>(),
            },
        )
        .note(at_once_note(
            if here.standalone {
                &here.name
            } else {
                device().this
            },
            &at_once.machine,
        ))
        .on_change(move |count, _, _| changes.set_at_once(count));
        // Named by the workspace it's about: this computer's, or runner-1's.
        if here.standalone {
            slider = slider.about(here.name.clone());
        }
        Some(SettingList::new().rows(slider).into_any_element())
    }

    pub fn draw<V: 'static>(&self, around: &Around, cx: &mut Context<V>) -> Vec<AnyElement> {
        let here = self.here();
        let read = self.workers.data();
        self.follow(read.as_ref());
        let shown = read.as_ref().map(|read| {
            let mut shown = self.presses.over(read);
            shown.release = self.release.of(Some(&shown));
            shown
        });
        let computers = Computers::new(
            "computers",
            ComputerWorkspace {
                name: here.name.clone(),
                load: self.load.data().map(|load| drawn_glance(glance_of(&load))),
                agents: self.places.places().map(|places| agents_of(&places)),
            },
            shown.as_ref().map(|workers| ComputerWorkers {
                enabled: workers.enabled,
                list: (workers.workers.iter())
                    .map(|one| self.shown_of(one, workers, around.start, &here))
                    .collect(),
            }),
        )
        .opened(self.opened.cloned())
        .can_remove(here.can_manage_workers)
        .newest(shown.as_ref().and_then(|workers| workers.release.clone()))
        .all_projects(self.all_projects())
        .signing_in(self.signing.signing_in().map(|on| WorkerSignInView {
            worker_id: on.worker_id,
            agent: on.agent,
            step: sign_in_step(on.step),
        }))
        .workspace_settings(self.settings(around, &here))
        .slots(Some(SLOTS))
        .calls(self.calls(&here, read.as_ref(), around.goes));
        let phone = self.phones.first_name();
        let mut parts: Vec<_> = (self.relay.iter())
            .flat_map(|relay| relay.band(phone.clone()))
            .collect();
        parts.push(computers.into_any_element());
        parts.push(self.phones_group(&here, cx));
        parts.extend(
            self.pairing
                .borrow()
                .clone()
                .map(IntoElement::into_any_element),
        );
        let t = &words().app.settings.setting;
        for (at, (_, _, why)) in self.presses.failed().into_iter().enumerate() {
            let said = Problem::new(("worker-failed", at), why).into_any_element();
            parts.push(el(&STYLES, "failed").element(said).into_any_element());
        }
        parts.extend(failed(
            "at-once-failed",
            around.choices.at_once.failed(),
            t.failed,
        ));
        parts.extend(self.adding(&here, read.as_deref()));
        parts
    }

    fn phones_group<V: 'static>(&self, here: &WindowWorkspace, cx: &mut Context<V>) -> AnyElement {
        let t = words().app.settings.computers;
        let devices = self.phones.devices();
        let (workspace, name) = (self.workspace.clone(), here.name.clone());
        let me = cx.entity().downgrade();
        let (pairing, host) = (self.pairing.clone(), self.host.clone());
        let pair = move |cx: &mut App| {
            let (slot, back) = (pairing.clone(), me.clone());
            let dialog = cx.new(|cx| {
                PhonesDialog::new(
                    workspace.clone(),
                    name.clone(),
                    host.clone(),
                    move |_, cx| {
                        *slot.borrow_mut() = None;
                        let _ = back.update(cx, |_, cx| cx.notify());
                    },
                    cx,
                )
            });
            *pairing.borrow_mut() = Some(dialog);
            let _ = me.update(cx, |_, cx| cx.notify());
        };
        let mut group = SettingGroup::new("phones", t.phones);
        if !here.can_pair {
            // Where that's done instead, as the workspace says.
            let done = code_words(&ErrorCode::Forbidden(ErrorCodeForbidden {
                tag: Default::default(),
                why: ErrorCodeForbiddenWhy::Admin,
                extra: Default::default(),
            }));
            return group
                .child(el(&STYLES, "quiet").tag("p").text(done.unwrap_or_default()))
                .into_any_element();
        }
        match &devices {
            None => {}
            Some(devices) if devices.is_empty() => {
                group = group
                    .child(PairPhoneTile::new("pair-phone").on_click(move |_, _, cx| pair(cx)));
            }
            Some(_) => {
                let removes = self.phones.clone();
                let mut phones = listed(&self.phones);
                for phone in &mut phones {
                    phone.approval = self.approvals.of(&phone.id).map(approval_view);
                }
                let mut list = PhoneList::new(
                    "phones-paired",
                    PhoneListProps {
                        workspace: here.name.clone().into(),
                        phones,
                        dense: false,
                    },
                )
                .on_remove(move |id, _, _| removes.remove(id));
                if self.approvals.shows() {
                    let approvals = || self.approvals.clone();
                    let (lets, confirms, stops) = (approvals(), approvals(), approvals());
                    list = list.approvals(PhoneApprovalActions {
                        on_let_approve: Rc::new(move |id, _, _| lets.let_approve(id)),
                        on_confirm: Rc::new(move |id, _, _| confirms.confirm(id)),
                        on_stop: Rc::new(move |id, _, _| stops.stop(id)),
                    });
                }
                group = group
                    .action(
                        Button::new("pair-a-phone", t.pair_phone)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, _, cx| pair(cx)),
                    )
                    .child(list);
            }
        }
        for (id, problem) in [
            ("phones-failed", self.phones.problem()),
            ("approvals-failed", self.approvals.problem()),
        ] {
            if let Some(problem) = problem {
                let said = Problem::new(id, problem).into_any_element();
                group = group.child(el(&STYLES, "failed").element(said));
            }
        }
        group.into_any_element()
    }

    /// Add a worker, over the section, by what the workspace takes.
    fn adding(
        &self,
        here: &WindowWorkspace,
        read: Option<&WorkspaceWorkers>,
    ) -> Option<AnyElement> {
        if !self.adder.is_open() {
            return None;
        }
        let adder = || self.adder.clone();
        let t = &words().app.settings.setting;
        // Asked before the workspace's workers are read, as from the workspaces' menu: held until they are, to pick the
        // right way to add one.
        let Some(read) = read else {
            self.workers.failed()?;
            let (closes, reads) = (adder(), self.workspace.clone());
            let said = Problem::new("workers-unread", t.workers_unread(&here.name))
                .action(
                    Button::new("workers-again", t.workers_again)
                        .size(ButtonSize::Small)
                        .disabled(self.workers.reading())
                        .on_click(move |_, _, _| {
                            let key = keys::workers().key;
                            (reads.reads()).refetch(&key, althar_contract::Lane::Immediate);
                        }),
                )
                .action(
                    Button::new("workers-cancel", t.workers_cancel)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, _, _| closes.close()),
                );
            return Some(
                el(&STYLES, "failed")
                    .element(said.into_any_element())
                    .into_any_element(),
            );
        };
        let closes = adder();
        if read.adds != Some(true) || !here.can_manage_workers {
            return Some(
                AddWorkerByHandDialog::new("add-worker-by-hand", here.name.clone(), move |_, _| {
                    closes.close();
                })
                .enabled(read.enabled)
                .standalone(here.standalone)
                .into_any_element(),
            );
        }
        let (ways, types, adds, trusts, again, stops) =
            (adder(), adder(), adder(), adder(), adder(), adder());
        let (checks, reaches, allows, looks) = (adder(), adder(), adder(), adder());
        let dialog =
            AddWorkerDialog::new("add-worker", here.name.clone(), move |_, _| closes.close())
                .way(self.adder.way())
                .on_way(move |way, _, _| ways.set_way(way))
                .ssh(self.adder.ssh())
                .address(self.adder.address())
                .on_address(move |address, _, _| types.set_address(address))
                .address_error(self.adder.address_error().map(Into::into))
                .on_add(move |_, _| adds.add())
                .setup(self.adder.setup())
                .on_trust(move |_, _| trusts.trust())
                .on_again(move |_, _| again.again())
                .on_stop(move |_, _| stops.stop())
                .on_check_worker(move |_, _| checks.check_worker())
                .on_reach(move |_, _| reaches.reach())
                .on_allow(move |_, _| allows.allow())
                .code(self.adder.code())
                .unavailable(self.adder.unavailable())
                .on_check(move |_, _| looks.check())
                .checking(self.adder.checking());
        let offer =
            (self.relay_for_worker.as_ref()).and_then(|relay| relay.offer(RelayFar::Worker));
        Some(match offer {
            Some(offer) => dialog.relay(offer).into_any_element(),
            None => dialog.into_any_element(),
        })
    }
}

/// A phone's approval as the kit's row draws it.
fn approval_view(approval: Approval) -> PhoneApproval {
    match approval {
        Approval::Off => PhoneApproval::Off,
        Approval::Waiting { left } => PhoneApproval::Waiting { left: left as f64 },
        Approval::Confirm {
            print,
            place,
            unlock,
        } => PhoneApproval::Confirm {
            print: print.into(),
            place: place.into(),
            unlock: unlock.into(),
        },
        Approval::On { since, place } => PhoneApproval::On {
            since: since.into(),
            place: place.into(),
        },
    }
}

fn sign_in_step(step: SignStep) -> SignInStep {
    match step {
        SignStep::Starting => SignInStep::Starting,
        SignStep::Getting { percent } => SignInStep::Getting { percent },
        SignStep::Terminal {
            command,
            checking,
            not_yet,
        } => SignInStep::Terminal {
            command,
            checking: Some(checking),
            not_yet: Some(not_yet),
        },
        SignStep::Code { code, page } => SignInStep::Code { code, page },
        SignStep::Browser {
            link,
            paste,
            refused,
        } => SignInStep::Browser {
            link,
            paste,
            refused,
        },
        SignStep::Failed { message } => SignInStep::Failed { message },
    }
}
