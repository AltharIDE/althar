//! A task's bar: its parts, its menu, its runs and its team, and what settles it.

use althar_contract::{TaskAction, TaskPhase, ThreadItem, ThreadSnapshot};
use althar_kit::foundations::vocabulary::TrackStep;
use althar_kit::motion::typed_title::typed_title;
use althar_kit::primitives::SegmentedOption;
use althar_kit_board::{Place as WaysPlace, SettleWays, SettleWaysProps, Way};
use althar_kit_chrome::back_crumb::{BackCrumb, BackCrumbProps};
use althar_kit_chrome::task_header::{HeaderWaits, TaskHeader, TaskHeaderProps, TaskHeaderStep};
use althar_kit_chrome::task_menu::{
    AllowEverythingProps, ConflictsProps, RunsOnProps, ShelfProps, ShelfTo, TaskConflicts,
    TaskMenu, TaskMenuHandlers, TaskMenuProps, TaskMenuTextOverride, TaskPlaceOption,
};
use althar_kit_chrome::task_waits::TaskWaitedBy;
use althar_kit_chrome::title_bar::{Lights, TitleBar, TitleBarProps};
use althar_kit_composer::model_browser::ModelBrowser;
use althar_words::words;
use gpui_kit::{AnyElement, App, Context, SharedString, Window};
use jiff::Timestamp;
use std::rc::Rc;

use super::{Abandoning, Attaching, TITLE_LENGTH, TaskRuns, TaskScreen};
use crate::features::browser::host::open_run;
use crate::features::runs::dialogs_view::{RunDialog, RunDialogs};
use crate::features::runs::model::{RunsModel, with_ask};
use crate::features::runs::running::{Have, Running};
use crate::features::runs::running_view::{RunsDrawn, RunsView};
use crate::features::task::composer_view::{Ways, lead_name};
use crate::features::task::model::{TaskModel, doing};
use crate::features::task::moving;
use crate::features::task::parts_view::{Act, PartsActions, task_parts};
use crate::features::task::standing::{
    Face, StandingBy, StepStands, elapsed_of, status_of, steps_of, took_of,
};
use crate::features::task::started_view::started_part;
use crate::features::team::{can_hold, team_change_of};
use crate::host::WorkerCopies;
use crate::model::State;
use crate::navigation::{At as Where, Place, ProjectSearch};
use crate::shared::code::open_in::text_in;
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::models::browser::Browse;
use crate::shared::models::catalog::{Keeping, catalog_of};
use crate::shared::tasks::kit_status::kit_status;
use crate::shared::thread::kit;
use crate::shared::thread::view::ThreadAct;
use crate::shared::words::clock;

impl TaskScreen {
    /// Run and what is open of it, as the task's runs stand now: in its worktree, where it has one.
    pub(super) fn draw_runs(
        &mut self,
        head: &ThreadSnapshot,
        now: &str,
        cx: &mut Context<TaskScreen>,
    ) -> Option<RunsDrawn> {
        let task = &head.task;
        if task.worktree.is_none() || task.review.is_some() {
            return None;
        }
        let runs = match &self.runs {
            Some(runs) => runs,
            None => {
                let made = self.make_runs(head, cx);
                self.runs.insert(made)
            }
        };
        Some(runs.draw(Have {
            project: head.project.name.clone(),
            runnables: task.runnables.clone(),
            launches: task.launches.clone(),
            tasks: None,
            now: now.to_owned(),
        }))
    }

    fn make_runs(&self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> RunsView {
        let workspace = self.model.workspace().clone();
        let project_id = head.project.id.clone();
        let (goes, at, saved) = (
            self.goes.clone(),
            self.workspace.clone(),
            self.saved.clone(),
        );
        let (scope, asks) = (&self.scope, project_id.clone());
        let drafts = Drafts::of(&saved, scope);
        let me = cx.weak_entity();
        RunsView {
            running: Running::new(
                workspace.clone(),
                &self.saved,
                &project_id,
                Some(&head.task.id),
                Rc::new(TaskRuns(self.model.clone())),
                scope,
            ),
            dialogs: RunDialogs {
                opened: Rc::default(),
                model: RunsModel::new(workspace, &project_id, scope),
                showing: State::new(None, scope),
                // The coordinator's conversation, the ask in its composer unsent, after what was written there.
                on_ask: Rc::new(move |_, cx| {
                    let key = draft_key::coordinator(&asks);
                    drafts.set_text(&key, with_ask);
                    drafts.focus_draft(&key, None);
                    let talk = Where::Project {
                        project_id: asks.clone(),
                        search: ProjectSearch {
                            room: Some("talk".into()),
                            section: None,
                            automation: None,
                        },
                    };
                    goes.go(Place::on(at.clone(), talk), cx);
                }),
                after_edit: Some(RunDialog::List),
            },
            on_connect: None,
            on_terminal: Rc::new(move |window, cx| {
                let foot = me.upgrade().and_then(|this| this.read(cx).foot.clone());
                if let Some(foot) = foot {
                    foot.update(cx, |foot, cx| foot.new_terminal(window, cx));
                }
            }),
        }
    }

    /// How its finished work is settled, inside where it stands.
    pub(super) fn settling(&self, head: &ThreadSnapshot) -> Option<SettleWays> {
        let way = Ways::of(head);
        if !way.done && !way.keep && way.ship.is_none() && way.found.is_none() {
            return None;
        }
        let board = &words().app.projects.board_view;
        let shared = &words().app.shared;
        let busy = self.conversation().busy();
        let under = [
            (doing::SHIP, Way::Ship),
            (doing::FIX_AFTER_MERGE, Way::Fix),
            (doing::LEAVE_AFTER_MERGE, Way::Leave),
            (doing::MARK_DONE, Way::Done),
            (doing::KEEP, Way::Keep),
        ];
        let props = SettleWaysProps {
            done_hint: way.done.then(|| board.done_hint.into()),
            keep_hint: way.keep.then(|| board.keep_hint.into()),
            ship_hint: way
                .ship
                .map(|commits| shared.ship.hint(commits, way.reviewed).into()),
            fix_hint: way
                .found
                .as_ref()
                .map(|found| shared.after_merge.fix_hint(found).into()),
            leave_hint: way
                .found
                .as_ref()
                .map(|_| shared.after_merge.leave_hint.into()),
            busy: under
                .into_iter()
                .find(|(key, _)| busy.contains(*key))
                .map(|(_, way)| way),
            place: WaysPlace::Header,
        };
        let does = |act: fn(&TaskModel)| {
            let model = self.model.clone();
            move |_: &mut Window, _: &mut App| act(&model)
        };
        let mut ways = SettleWays::new("settle", props);
        if way.found.is_some() {
            ways = ways
                .on_fix(does(TaskModel::fix_after_merge))
                .on_leave(does(TaskModel::leave_after_merge));
        }
        if way.ship.is_some() {
            ways = ways.on_ship(does(TaskModel::ship));
        }
        if way.done {
            ways = ways.on_done(does(TaskModel::mark_done));
        }
        if way.keep {
            ways = ways.on_keep(does(TaskModel::keep));
        }
        Some(ways)
    }

    /// What else it can do, each in its menu only when it applies.
    /// Opens everyone on the task's team, to change.
    pub(super) fn change_team(&mut self, cx: &mut Context<TaskScreen>) {
        let task = self.model.head().map(|head| head.task.id.clone());
        self.team = task.and_then(|task| self.model.change_team(&task, false));
        cx.notify();
    }

    /// Where the task runs and where else it can, as its menu offers it.
    pub(super) fn spots(
        &self,
        head: &ThreadSnapshot,
        items: &[ThreadItem],
    ) -> Option<moving::Spots> {
        let workers = self.model.workers(&head.project.id);
        let (list, agents) = (workers.list(), self.model.agents().unwrap_or_default());
        moving::spots_of(
            &head.task,
            self.model.choice(head, items).as_ref(),
            &moving::Listed {
                workers: list.as_deref().map_or(&[], Vec::as_slice),
                confirmed: list.is_some() && !workers.failed(),
                failed: workers.failed(),
            },
            &self.place().title,
            &|id| {
                let agent = agents.iter().find(|agent| agent.id == id);
                agent.map_or_else(|| id.to_owned(), |agent| agent.name.clone())
            },
        )
    }

    /// Every model a stuck step can be handed to, but the one that failed it.
    pub(super) fn models_browser(&self, cx: &mut Context<TaskScreen>) -> Option<ModelBrowser> {
        let browsing = self.browsing.as_ref()?;
        let agents = self.model.agents().unwrap_or_default();
        let known = self.model.models().unwrap_or_default();
        let (me, closes) = (cx.entity().downgrade(), cx.entity().downgrade());
        let browse = Browse {
            agents: &agents,
            without: browsing.without.as_deref(),
            value: "",
        };
        let catalog = catalog_of(&known, &agents, Keeping::default());
        let close = |this: &mut TaskScreen, cx: &mut Context<TaskScreen>| {
            cx.notify();
            this.browsing.take()
        };
        Some(self.browser.view(
            "hand-on-models",
            &browse,
            move |key, window, cx| {
                let info = catalog.models.iter().find(|info| info.id == key);
                let take = me.update(cx, close).ok().flatten();
                if let (Some(info), Some(browsing)) = (info, take) {
                    (browsing.take.0)(kit::model(info), window, cx);
                }
            },
            move |_, cx| {
                let _ = closes.update(cx, close);
            },
        ))
    }

    pub(super) fn menu(&self, head: &ThreadSnapshot, cx: &mut Context<TaskScreen>) -> TaskMenu {
        let task = &head.task;
        let can = |action: TaskAction| task.actions.contains(&action);
        let settled = task.phase == Some(TaskPhase::Settled);
        let me = cx.entity().downgrade();
        let does = |act: fn(&TaskModel)| -> Option<Act> {
            let model = self.model.clone();
            Some(Rc::new(move |_: &mut Window, _: &mut App| act(&model)))
        };
        let here = |act: fn(&mut TaskScreen, &mut Context<TaskScreen>)| -> Option<Act> {
            let me = me.clone();
            Some(Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, act);
            }))
        };
        let drafts: Vec<String> = task
            .changes
            .iter()
            .filter(|one| !settled && one.state.as_str() == "open" && one.draft)
            .map(|one| one.url.clone())
            .collect();
        let shelves = !settled
            && (task.scratch == Some(true)
                || (task.kind == Some(althar_contract::TaskKind::Plain)
                    && task.changes.is_empty()));
        let scratch = task.scratch == Some(true);
        let (editor, on_board) = (self.editor(head), self.model.on_board(&task.id));
        let props = TaskMenuProps {
            editor: editor.as_ref().map(|editor| editor.name.clone().into()),
            toward: task.toward.clone().map(Into::into),
            merged: can(TaskAction::LeaveOut),
            conflicts: (!settled).then_some(ConflictsProps {
                choice: match task.resolve_conflicts.task {
                    None => TaskConflicts::Project,
                    Some(true) => TaskConflicts::On,
                    Some(false) => TaskConflicts::Off,
                },
                project: task.resolve_conflicts.project,
            }),
            allow_everything: (!settled).then_some(AllowEverythingProps {
                on: task.allow_everything.task,
                project: task.allow_everything.project,
            }),
            runs_on: self
                .spots(head, &self.model.items())
                .map(|spots| RunsOnProps {
                    value: spots.value.into(),
                    places: spots
                        .places
                        .into_iter()
                        .map(|spot| TaskPlaceOption {
                            value: spot.value.into(),
                            label: spot.label.into(),
                            hint: spot.hint.map(Into::into),
                            disabled: spot.disabled,
                        })
                        .collect(),
                }),
            shelf: shelves.then_some(ShelfProps {
                to: if scratch {
                    ShelfTo::Board
                } else {
                    ShelfTo::Scratch
                },
            }),
            text: TaskMenuTextOverride {
                open: editor.as_ref().map(|editor| text_in(&editor.name).into()),
                ..TaskMenuTextOverride::default()
            },
            ..TaskMenuProps::default()
        };
        let plan = task.plan_id.clone().filter(|_| can(TaskAction::Start));
        let (starts, marks, saves) = (self.model.clone(), self.model.clone(), self.model.clone());
        let (resolving, allowing) = (self.model.clone(), self.model.clone());
        let title: String = {
            let units: Vec<u16> = task.title.encode_utf16().take(40).collect();
            String::from_utf16_lossy(&units)
        };
        let handlers = TaskMenuHandlers {
            on_rename: here(|this, cx| {
                this.renaming = true;
                cx.notify();
            }),
            on_start_now: plan.map(|plan| {
                Rc::new(move |_: &mut Window, _: &mut App| starts.start_plan(&plan)) as Act
            }),
            on_mark_ready: (!drafts.is_empty()).then(|| {
                Rc::new(move |_: &mut Window, _: &mut App| marks.mark_ready(&drafts)) as Act
            }),
            on_attach: (can(TaskAction::Abandon)
                && !settled
                && task.review.is_none()
                && task.worktree.is_some())
            .then(|| {
                here(|this, cx| {
                    this.conversation().dismiss_error();
                    this.attaching = Some(Attaching::default());
                    cx.notify();
                })
            })
            .flatten(),
            on_make_change: (task.to_change == Some(true))
                .then(|| does(TaskModel::make_change))
                .flatten(),
            on_hold: on_board
                .as_ref()
                .filter(|task| can_hold(task))
                .and_then(|task| task.plan.as_ref())
                .map(|plan| {
                    let (holds, plan) = (self.model.clone(), plan.id.clone());
                    Rc::new(move |_: &mut Window, _: &mut App| holds.hold_plan(&plan)) as Act
                }),
            on_open: editor.as_ref().map(|_| {
                let me = me.clone();
                Rc::new(move |_: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |this, _| this.open_file(None));
                }) as Act
            }),
            on_change_team: on_board
                .as_ref()
                .is_some_and(|task| team_change_of(task).is_some())
                .then(|| here(TaskScreen::change_team))
                .flatten(),
            on_save_preset: Some(Rc::new(move |_: &mut Window, _: &mut App| {
                saves.save_preset(&title)
            })),
            on_shelf_move: shelves
                .then(|| {
                    if scratch {
                        does(|model| model.shelve(false))
                    } else {
                        does(|model| model.shelve(true))
                    }
                })
                .flatten(),
            on_stop: can(TaskAction::Stop)
                .then(|| does(TaskModel::stop))
                .flatten(),
            on_resume: can(TaskAction::Resume)
                .then(|| does(TaskModel::resume))
                .flatten(),
            on_abandon: (can(TaskAction::Abandon) || can(TaskAction::LeaveOut))
                .then(|| {
                    here(|this, cx| {
                        this.conversation().dismiss_error();
                        this.abandoning = Some(Abandoning::default());
                        cx.notify();
                    })
                })
                .flatten(),
            on_reopen: can(TaskAction::Reopen)
                .then(|| does(TaskModel::reopen))
                .flatten(),
            on_rules: here(|this, cx| this.rules(cx)),
            on_conflicts_change: (!settled).then(|| {
                Rc::new(move |choice: TaskConflicts, _: &mut Window, _: &mut App| {
                    resolving.set_resolve_conflicts(match choice {
                        TaskConflicts::Project => None,
                        TaskConflicts::On => Some(true),
                        TaskConflicts::Off => Some(false),
                    })
                }) as _
            }),
            on_runs_on_move: Some({
                let me = me.clone();
                Rc::new(move |place: SharedString, _: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |this, cx| this.move_or_ask(&place, cx));
                }) as _
            }),
            on_allow_everything_change: (!settled).then(|| {
                Rc::new(move |on: bool, _: &mut Window, _: &mut App| {
                    allowing.set_allow_everything(on)
                }) as _
            }),
            ..TaskMenuHandlers::default()
        };
        TaskMenu::new("task-menu", props).handlers(handlers)
    }

    /// Copies its worker's files to a folder here: shown at once as copying, until they are there or the app has said why
    /// not. Pressed again meanwhile, that is the one.
    fn copy_worker(&mut self, copies: Rc<dyn WorkerCopies>, cx: &mut Context<TaskScreen>) {
        let Some(head) = self.model.head() else {
            return;
        };
        if self.copying {
            return;
        }
        let calls = self.model.workspace().calls().clone();
        let saving = copies.save(calls, &head.project.id, &head.task.id);
        self.copying = true;
        // Its own from here: the task's tab closed, the copy goes on, and says how it ended.
        cx.spawn(async move |this, cx| {
            saving.await;
            let _ = this.update(cx, |this, cx| {
                this.copying = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// What its parts do that is the screen's: what they open, and what they say to its lead.
    fn parts_actions(
        &self,
        head: &ThreadSnapshot,
        now: Timestamp,
        cx: &mut Context<TaskScreen>,
    ) -> PartsActions {
        let me = cx.entity().downgrade();
        let (outs, asks) = (me.clone(), me.clone());
        let open_task = self.opens_tasks(cx);
        let attaches = self.model.clone();
        PartsActions {
            see_changes: Some({
                let model = self.model.clone();
                Rc::new(move |_, _| model.changes().show(None))
            }),
            open_in_editor: self.editor(head).map(|editor| {
                let opens = me.clone();
                let open: Act = Rc::new(move |_, cx| {
                    let _ = opens.update(cx, |this, _| this.open_file(None));
                });
                (editor.name, open)
            }),
            copy_worker: crate::views::host(cx).worker_copies().map(|copies| {
                let copier = me.clone();
                let copy: Act = Rc::new(move |_, cx| {
                    let copies = copies.clone();
                    let _ = copier.update(cx, |this, cx| this.copy_worker(copies, cx));
                });
                (self.copying, copy)
            }),
            open_run: Rc::new({
                let me = me.clone();
                move |url, _, cx| {
                    let url = url.to_owned();
                    let _ = me.update(cx, |this, cx| {
                        let task = this.model.head().map(|head| head.task.id.clone());
                        this.with_runs(|runs| open_run(task.as_deref(), &url, None, runs, cx));
                    });
                }
            }),
            to_outputs: Rc::new(move |_, cx| {
                let _ = outs.update(cx, |this, cx| this.set_face(Face::Out, cx));
            }),
            ask_lead: Rc::new(move |words, _, cx| {
                let words = words.to_owned();
                let _ = asks.update(cx, |this, cx| this.act(ThreadAct::PassOn(words), cx));
            }),
            attach: Some(Rc::new(move |pull_request, _, _| {
                let going = attaches.attach(pull_request, false);
                attaches.scope().detach(async move {
                    going.await;
                });
            })),
            started: started_part(&self.model, head, now, &open_task),
        }
    }

    /// The bar is the header: the way back and which task, then where it stands, its faces and what it opens.
    pub(super) fn bar(
        &self,
        head: &Rc<ThreadSnapshot>,
        items: &[ThreadItem],
        now: Timestamp,
        run: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<TaskScreen>,
    ) -> TitleBar {
        let names = self.model.names();
        let agents = self.model.agents().unwrap_or_default();
        let at = now.to_string();
        // Its Ship and its merges as they stand here: pressed or called off, from the press on.
        let outputs = self.model.outputs();
        let ship = outputs.ship(&head.task, self.model.ship_pressed());
        let rerouted = head.task.shipping.is_some() && head.task.shipping != ship;
        let headed = rerouted.then(|| {
            let mut headed = (**head).clone();
            headed.task.shipping.clone_from(&ship);
            headed
        });
        let standing = status_of(
            headed.as_ref().unwrap_or(head),
            items,
            &StandingBy {
                agent_name: &|id| {
                    agents
                        .iter()
                        .find(|agent| agent.id == id)
                        .map_or_else(|| id.to_owned(), |agent| agent.name.clone())
                },
                place: &self.place().title,
                merge_waits: &|change| outputs.waits_green(&head.task, ship.as_ref(), change),
                clock: &|iso| clock(iso, now),
            },
        );
        let lead = lead_name(&self.model, head);
        let steps = steps_of(head, &lead, &|agent, model| {
            names.model(Some(agent), model, None).name
        });
        let graph = head
            .task
            .graph
            .as_ref()
            .is_some_and(|graph| !graph.is_empty());
        let face = self.shown_face(head);
        let faces: Vec<SegmentedOption> = Face::ALL
            .into_iter()
            .filter(|face| *face != Face::Graph || graph)
            .map(|face| SegmentedOption {
                value: face.id().into(),
                label: face.label().into(),
                kbd: Some(face.key().into()),
                icon: None,
                disabled: false,
                tooltip: None,
                dot: None,
                dot_label: None,
            })
            .collect();
        let props = TaskHeaderProps {
            title: head.task.title.clone().into(),
            status: Some(kit_status(standing.status)),
            state: Some(standing.state.into()),
            why: standing.why.map(Into::into),
            steps: steps
                .into_iter()
                .map(|step| TaskHeaderStep {
                    label: step.label.into(),
                    state: match step.stands {
                        StepStands::Done => TrackStep::Done,
                        StepStands::Now => TrackStep::Now,
                        StepStands::Todo => TrackStep::Next,
                    },
                    who: step.who.into(),
                })
                .collect(),
            took: took_of(head, &at).map(Into::into),
            elapsed: elapsed_of(head, items, &at).map(Into::into),
            faces,
            face: Some(face.id().into()),
        };
        let me = cx.entity().downgrade();
        let faced = me.clone();
        let mut header = TaskHeader::new(
            "task-header",
            head.task.title.clone(),
            kit_status(standing.status),
        )
        .props(props)
        .on_face(move |face, _, cx| {
            let _ = faced.update(cx, |this, cx| {
                if let Some(face) = Face::of(&face) {
                    this.set_face(face, cx);
                }
            });
        })
        .parts(task_parts(
            head,
            items,
            &self.model,
            self.parts_actions(head, now, cx),
        ));
        if let Some(run) = run {
            header = header.action(run);
        }
        header = header.action(self.menu(head, cx));
        let waited_by = self.waited_by(head);
        let waits = self.waits(head);
        // Finished and the person's to settle: Done and Keep for later, inside where it stands; else who waits for it.
        if let Some(settling) = self.settling(head) {
            header = header.beside(settling);
        } else if waits.is_none() && !waited_by.is_empty() {
            header = header.beside(TaskWaitedBy::new("task-waited-by", waited_by.clone()));
        }
        if let Some(waits_for) = waits {
            let plan = head
                .task
                .plan_id
                .clone()
                .filter(|_| head.task.actions.contains(&TaskAction::Start));
            let starts = self.model.clone();
            header = header.waits(HeaderWaits {
                waits_for,
                waited_by,
                on_start_now: plan.map(|plan| {
                    Rc::new(move |_: &mut Window, _: &mut App| starts.start_plan(&plan))
                        as Rc<dyn Fn(&mut Window, &mut App)>
                }),
            });
        }
        let (backs, renames, edits) = (me.clone(), self.model.clone(), me);
        let back_to = self
            .back_to()
            .1
            .unwrap_or_else(|| head.project.name.clone());
        // An agent's rename types itself into the title; the person's own shows at once.
        let title = SharedString::from(head.task.title.clone());
        let by_agent = self.renames.of(Some(&head.task.id));
        let named = SharedString::from(format!("task-title:{}", head.task.id));
        let typed = typed_title(named, &title, by_agent.as_deref(), window, cx);
        let crumb = BackCrumb::new("task-crumb", back_to.clone(), move |_, cx| {
            let _ = backs.update(cx, |this, cx| this.back(cx));
        })
        .props(BackCrumbProps {
            to: back_to.into(),
            kbd: Some(words().app.task.view.back_key.into()),
            title: Some(head.task.title.clone().into()),
            shown: Some(typed),
            unsent: self.model.title_unsent().map(Into::into),
            title_level: Some(1),
            max_length: Some(TITLE_LENGTH),
            editing: Some(self.renaming),
            ..BackCrumbProps::default()
        })
        .on_rename(move |title, _, _| renames.rename(title))
        .on_editing_change(move |editing, _, cx| {
            let _ = edits.update(cx, |this, cx| {
                this.renaming = editing;
                cx.notify();
            });
        });
        TitleBar::new(
            "task-bar",
            TitleBarProps {
                lights: Lights::None,
                ..TitleBarProps::default()
            },
        )
        .child(crumb)
        .end(header)
    }
}
