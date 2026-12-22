//! Settings › Computers (`computer/ComputersSection.tsx`), as the kit draws it: the workspace with its readings and, opened
//! out, its Agents at once; its workers, each where it stands; and, under them, the phones paired with the workspace, each
//! with Remove and whether it approves, and Pair a phone…

use std::rc::Rc;

use althar_client::code_words;
use althar_contract::{
    AgentStatus, ErrorCode, ErrorCodeForbidden, ErrorCodeForbiddenWhy, WorkspaceWorker,
    WorkspaceWorkers,
};
use althar_kit::css::{Module, el};
use althar_kit::primitives::{
    AgentsWhy, Button, ButtonSize, ButtonVariant, HeadingLevel, LoadAgents, Problem, WorkerState,
    fewer_of,
};
use althar_kit_setup::computers::overview::{
    ComputerAgent, ComputerAtOnce, ComputerAway, ComputerCalls, ComputerCantFetch, ComputerTask,
    ComputerUnready, ComputerWorker, ComputerWorkers, ComputerWorkspace, Computers, ProjectPick,
};
use althar_kit_setup::computers::{WorkerReachTone, WorkerReachView, WorkerReachWay};
use althar_kit_setup::phones::{
    PairPhoneTile, PhoneApproval, PhoneApprovalActions, PhoneList, PhoneListProps,
};
use althar_kit_setup::{
    AgentsAtOnce, AgentsAtOnceProps, AtOnceMachine, FewerForNow, SettingGroup, SettingList,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, SharedString};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::choices::{Choices, alike};
use super::computers::ComputersModel;
use super::sections_view::MOST_AT_ONCE;
use crate::features::phones::approvals::Approval;
use crate::features::phones::view::listed;
use crate::features::updates::view::update_of;
use crate::shared::computers::load::glance_of;
use crate::shared::computers::worker_reach::{AwayView, away_of};
use crate::shared::computers::worker_updates::{Said, name_of, tasks_of, worker_update_of};
use crate::shared::computers::workers::{
    Standing, cant_fetch_of, kind_of, mib_of, standing_of, unready_of,
};
use crate::shared::models::agents::brand_of;
use crate::shared::thread::kit::brand;

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

/// How many agents a row of places draws (`useLoad.ts`, `SLOTS`).
const SLOTS: usize = 40;

/// Opens a task by its thread.
pub type OnTask = Rc<dyn Fn(&str, &mut App)>;

/// What the section draws with, beside its model.
pub struct ComputersSection<'a> {
    pub model: &'a Rc<ComputersModel>,
    /// The workspace, as the window names it.
    pub name: String,
    pub choices: &'a Rc<Choices>,
    /// The agents this workspace knows.
    pub known: &'a [AgentStatus],
    /// Opens a task by its thread.
    pub on_task: OnTask,
}

fn reach_of(view: AwayView) -> WorkerReachView {
    WorkerReachView {
        title: view.title,
        line: Some(view.line),
        ways: view
            .ways
            .into_iter()
            .map(|way| WorkerReachWay {
                title: way.title,
                body: way.body,
                command: way.command,
            })
            .collect(),
        tone: Some(if view.waiting {
            WorkerReachTone::Waiting
        } else {
            WorkerReachTone::Failed
        }),
        ..WorkerReachView::default()
    }
}

impl ComputersSection<'_> {
    fn agents(&self, worker: &WorkspaceWorker) -> Vec<ComputerAgent> {
        let known = self.known;
        let installed = || known.iter().filter(|agent| agent.installed);
        let unsupported: Vec<&str> = installed()
            .map(|agent| agent.id.as_str())
            .filter(|id| {
                worker.connected
                    && worker.any_project == Some(true)
                    && !worker.providers.iter().any(|provider| provider == id)
            })
            .collect();
        worker
            .providers
            .iter()
            .map(String::as_str)
            .chain(unsupported.iter().copied())
            .map(|id| {
                let checked = worker
                    .readiness
                    .as_ref()
                    .and_then(|readiness| readiness.agents.as_ref())
                    .and_then(|agents| agents.iter().find(|agent| agent.provider_id == id));
                let signed_in = worker
                    .signed_in
                    .as_ref()
                    .map(|signed| signed.iter().any(|one| one == id));
                // Those its accounts here go through, for one not signed in there.
                let mut names: Vec<String> = Vec::new();
                if signed_in == Some(false)
                    && let Some(agent) = installed().find(|agent| agent.id == id)
                {
                    for account in &agent.accounts {
                        for provider in account.providers.iter().flatten() {
                            if !names.contains(&provider.name) {
                                names.push(provider.name.clone());
                            }
                        }
                    }
                }
                ComputerAgent {
                    id: Some(id.to_owned()),
                    name: known
                        .iter()
                        .find(|agent| agent.id == id)
                        .map_or_else(|| id.to_owned(), |agent| agent.name.clone()),
                    mark: brand_of(id).and_then(|mark| brand(&format!("{mark:?}"))),
                    signed_in,
                    started: checked.map(|checked| checked.starts),
                    problem: checked
                        .filter(|checked| !checked.starts)
                        .and_then(|checked| checked.problem.clone()),
                    checking: None,
                    note: None,
                    unsupported: unsupported.contains(&id).then_some(true),
                    provider_names: (!names.is_empty()).then_some(names),
                }
            })
            .collect()
    }

    fn worker(
        &self,
        worker: &WorkspaceWorker,
        read: &WorkspaceWorkers,
        said: &Said,
        now: Timestamp,
    ) -> ComputerWorker {
        let id = &worker.worker_id;
        let name = name_of(worker);
        let capacity = worker.capacity.as_ref();
        let cant_fetch = cant_fetch_of(worker);
        let addresses = read.addresses.as_deref().unwrap_or_default();
        ComputerWorker {
            id: id.clone(),
            kind: capacity.map(kind_of),
            state: match standing_of(worker) {
                Standing::Working => WorkerState::Working,
                Standing::Free => WorkerState::Free,
                Standing::Unready => WorkerState::Unready,
                Standing::Full => WorkerState::Full,
                Standing::Offline => WorkerState::Offline,
            },
            tasks: tasks_of(worker)
                .into_iter()
                .map(|task| ComputerTask {
                    id: task.thread_id.clone(),
                    title: task.title.clone(),
                    project: task.project.clone(),
                })
                .collect(),
            at_once: worker.at_once.as_ref().map(|at_once| ComputerAtOnce {
                count: alike(&at_once.count).unwrap_or(1),
                own: at_once.own.is_some(),
                machine: AtOnceMachine {
                    count: alike(&at_once.machine.count).unwrap_or(1),
                    memory: at_once.machine.memory as f64,
                    cores: at_once.machine.cores as f64,
                },
            }),
            in_use: (worker.connected && worker.in_use.is_some()).then_some(true),
            memory_free: capacity.map(|capacity| mib_of(capacity.free_memory_mib)),
            disk_free: capacity.map(|capacity| mib_of(capacity.free_disk_mib)),
            agents: self.agents(worker),
            projects: worker
                .projects
                .iter()
                .map(|project| project.name.clone())
                .collect(),
            project_ids: Some(
                worker
                    .projects
                    .iter()
                    .map(|project| project.id.clone())
                    .collect(),
            ),
            managed: Some(worker.any_project == Some(true)),
            // Its agents sign in over the SSH address it was set up at, which isn't ported yet.
            reachable: Some(false),
            // Offline, yet holding a task's folder: it keeps it until it says it stopped.
            stranded: Some(!worker.connected && worker.busy),
            away: (!worker.connected).then(|| {
                let away = away_of(worker);
                ComputerAway {
                    never: Some(away.never),
                    line: away.line(&self.name, now),
                    reach: Some(reach_of(away.view(&name, &self.name, addresses, now))),
                }
            }),
            unready: unready_of(worker).map(|unready| ComputerUnready {
                title: unready.title,
                body: Some(unready.body),
                command: unready.command,
                checking: None,
                note: None,
            }),
            cant_fetch: (!cant_fetch.is_empty()).then(|| {
                cant_fetch
                    .into_iter()
                    .map(|one| ComputerCantFetch {
                        repository: one.repository,
                        host: one.host,
                        problem: one.problem,
                        sign_in: one.sign_in,
                    })
                    .collect()
            }),
            release: worker.release.clone(),
            update: worker_update_of(
                worker,
                read.release.as_deref(),
                said.refused.get(id).map(String::as_str),
                said.cancel_refused.get(id).map(String::as_str),
            )
            .map(update_of),
            name,
        }
    }

    fn calls(&self) -> ComputerCalls {
        let model = || self.model.clone();
        let manages = self.model.manages();
        let on_task = self.on_task.clone();
        let (opens, removes, at_once, projects) = (model(), model(), model(), model());
        let updates = || self.model.updates.clone();
        let (update, cancel, anyway) = (updates(), updates(), updates());
        ComputerCalls {
            on_open: Some(Rc::new(move |id, _, _| opens.open(id))),
            on_remove: Some(Rc::new(move |id, _, _| removes.remove(id))),
            on_task: Some(Rc::new(move |id, _, cx| on_task(id, cx))),
            on_at_once: manages.then(|| {
                Rc::new(
                    move |id: &str, count: Option<u32>, _: &mut gpui_kit::Window, _: &mut App| {
                        at_once.set_at_once(id, count)
                    },
                ) as _
            }),
            on_projects: manages.then(|| {
                Rc::new(
                    move |id: &str, ids: &[String], _: &mut gpui_kit::Window, _: &mut App| {
                        projects.set_projects(id, ids)
                    },
                ) as _
            }),
            on_update: Some(Rc::new(move |ids, _, _| update.update(ids, false))),
            on_cancel_update: Some(Rc::new(move |id, _, _| cancel.cancel(id))),
            on_update_anyway: Some(Rc::new(move |ids, _, _| anyway.update(ids, true))),
            ..ComputerCalls::default()
        }
    }

    /// The workspace's own Agents at once, opened out.
    fn settings(&self, places: Option<&LoadAgents>) -> Option<AnyElement> {
        let settings = self.choices.settings()?;
        let at_once = &settings.agents_at_once;
        let count = |count| -> u32 { alike(&count).unwrap_or(1) };
        let choices = self.choices.clone();
        Some(
            SettingList::new()
                .child(
                    AgentsAtOnce::new(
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
                            fewer: places
                                .and_then(fewer_of)
                                .map(|(at_once, why)| FewerForNow { at_once, why }),
                            compact: false,
                            disabled: !self
                                .choices
                                .takes::<althar_contract::calls::SetAgentsAtOnce>(),
                        },
                    )
                    .on_change(move |count, _, _| choices.set_at_once(count)),
                )
                .into_any_element(),
        )
    }

    fn phones(&self) -> Vec<AnyElement> {
        let t = &words().app.settings.computers;
        let mut group =
            SettingGroup::new("computers-phones", t.phones).heading_level(HeadingLevel::H2);
        let Some(phones) = &self.model.phones else {
            // Said as the workspace says it to a window that may not.
            let elsewhere = code_words(&ErrorCode::Forbidden(ErrorCodeForbidden {
                tag: Default::default(),
                why: ErrorCodeForbiddenWhy::Admin,
                extra: Default::default(),
            }))
            .unwrap_or_default();
            return vec![
                group
                    .child(el(&STYLES, "quiet").tag("p").text(elsewhere))
                    .into_any_element(),
            ];
        };
        let pairs = self.model.clone();
        let some = phones.devices().map(|devices| !devices.is_empty());
        match some {
            None => {}
            Some(false) => {
                group = group.child(
                    PairPhoneTile::new("computers-pair-tile")
                        .on_click(move |_, _, _| pairs.pair(true)),
                );
            }
            Some(true) => {
                let (now, zone) = (Timestamp::now(), TimeZone::system());
                let approvals = self.model.approvals.as_ref();
                let mut list = listed(phones);
                for phone in &mut list {
                    phone.approval = approvals
                        .and_then(|approvals| approvals.of(&phone.id, now, &zone))
                        .map(|approval| match approval {
                            Approval::Off => PhoneApproval::Off,
                            Approval::Waiting(left) => PhoneApproval::Waiting { left: left as f64 },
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
                        });
                }
                let approves = list.iter().any(|phone| phone.approval.is_some());
                let removes = phones.clone();
                let mut listing = PhoneList::new(
                    "computers-phone-list",
                    PhoneListProps {
                        workspace: self.name.clone().into(),
                        phones: list,
                        dense: false,
                    },
                )
                .on_remove(move |id, _, _| removes.remove(id));
                if let Some(approvals) = approvals.filter(|_| approves) {
                    let (lets, confirms, stops) =
                        (approvals.clone(), approvals.clone(), approvals.clone());
                    listing = listing.approvals(PhoneApprovalActions {
                        on_let_approve: Rc::new(move |id, _, _| lets.let_approve(id)),
                        on_confirm: Rc::new(move |id, _, _| confirms.confirm(id)),
                        on_stop: Rc::new(move |id, _, _| stops.stop(id)),
                    });
                }
                group = group
                    .action(
                        Button::new("computers-pair", t.pair_phone)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, _, _| pairs.pair(true)),
                    )
                    .child(listing);
            }
        }
        let mut parts = vec![group.into_any_element()];
        let approvals = self.model.approvals.as_ref();
        parts.extend(phones.problem().map(|why| failed("phones", why)));
        parts.extend(
            approvals
                .and_then(|approvals| approvals.problem())
                .map(|why| failed("approvals", why)),
        );
        parts
    }

    pub fn draw(self) -> Vec<AnyElement> {
        let now = Timestamp::now();
        let read = self.model.workers();
        let said = self.model.updates.said();
        let places = self.model.places.places().map(|places| {
            let count = |of: i64| u32::try_from(of).unwrap_or_default();
            LoadAgents {
                busy: count(places.busy),
                configured: count(places.configured),
                at_once: count(places.at_once),
                why: places.why.as_ref().map(|why| match why.as_str() {
                    "memory" => AgentsWhy::Memory,
                    _ => AgentsWhy::Cpu,
                }),
                waiting: count(places.waiting),
                on_workers: places.on_workers.map(count),
            }
        });
        let settings = self.settings(places.as_ref());
        let computers = Computers::new(
            "computers",
            ComputerWorkspace {
                name: self.name.clone(),
                load: self.model.load().map(|load| glance_of(&load)),
                agents: places,
            },
            read.as_ref().map(|read| ComputerWorkers {
                enabled: read.enabled,
                list: read
                    .workers
                    .iter()
                    .map(|worker| self.worker(worker, read, &said, now))
                    .collect(),
            }),
        )
        .opened(self.model.opened())
        .can_remove(self.model.manages())
        .newest(read.as_ref().and_then(|read| read.release.clone()))
        .all_projects(
            self.model
                .projects()
                .into_iter()
                .map(|(id, name)| ProjectPick { id, name })
                .collect(),
        )
        .workspace_settings(settings)
        .slots(Some(SLOTS))
        .calls(self.calls());
        let mut parts = vec![computers.into_any_element()];
        parts.extend(self.phones());
        parts.extend(
            self.model
                .problems()
                .into_iter()
                .enumerate()
                .map(|(at, why)| failed(&format!("worker-{at}"), why)),
        );
        parts
    }
}

fn failed(id: &str, why: String) -> AnyElement {
    el(&STYLES, "failed")
        .element(Problem::new(
            SharedString::from(format!("computers-{id}-failed")),
            why,
        ))
        .into_any_element()
}
