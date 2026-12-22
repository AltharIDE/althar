//! The bar's Updates as the kit draws them, a row an update (`features/updates/rows.ts`, `BarUpdates.tsx`), in the words
//! the rest of the window says each with.

use std::rc::Rc;

use althar_kit::foundations::device::device;
use althar_kit_chrome::updates::{
    Act, Still, UpdateEnd, UpdateKind, UpdateRow, UpdateTone, Updates, UpdatesProps,
};
use althar_kit_screens::update_workspace::{WorkspaceUpdateOffer, WorkspaceUpdateRun};
use althar_kit_setup::computers::worker_update::{
    self as kit, FleetState, FleetUpdate, WORKER_UPDATE_COMMAND, fleet_update,
};
use althar_words::words;
use gpui_kit::SharedString;

use super::hidden::Kind;
use super::model::UpdatesModel;
use crate::host::UpdateGlance;
use crate::shared::computers::worker_updates::{Step, UpdateView, UpdatingWorker, Wait};
use crate::views::{Goes, Going};

/// Althar's own update on this computer: none where none is ready.
pub fn app_row(glance: &UpdateGlance, restart: Act) -> Option<UpdateRow> {
    let version = glance.ready.as_deref()?;
    let (t, ready) = (
        &words().app.settings.updates,
        &words().kit.chrome.update_ready,
    );
    let row = |tone, title: String, line: Option<String>, end, hides| UpdateRow {
        kind: UpdateKind::App,
        tone,
        title: title.into(),
        line: line.map(SharedString::from),
        end,
        hides,
        who: t.althar(version).into(),
    };
    let press = |label: &str| UpdateEnd::Press {
        label: label.to_owned().into(),
        on_press: restart.clone(),
    };
    Some(if glance.restarting {
        row(
            UpdateTone::Running,
            t.restarting(version),
            None,
            Some(UpdateEnd::Spinner),
            false,
        )
    } else if let Some(why) = &glance.failed {
        row(
            UpdateTone::Failed,
            t.could_not_restart(version),
            Some(why.clone()),
            (!glance.working).then(|| press(t.try_again)),
            true,
        )
    } else if glance.working {
        // While work runs there is no Restart: it installs as Althar quits.
        row(
            UpdateTone::Quiet,
            ready.ready(version),
            Some(t.installs_on_quit.to_owned()),
            None,
            true,
        )
    } else {
        row(
            UpdateTone::Offer,
            ready.ready(version),
            None,
            Some(press(ready.restart)),
            true,
        )
    })
}

/// What a press on the workspace's row does.
pub struct HomeOn {
    pub update: Rc<dyn Fn()>,
    pub cancel: Rc<dyn Fn()>,
    /// Asks about its running tasks first, or no longer.
    pub ask: Rc<dyn Fn(bool)>,
}

/// The window's workspace's update, as Settings runs it: none while the newest is looked for, or none is newer.
pub fn home_row(
    name: &str,
    newest: Option<&str>,
    offer: &WorkspaceUpdateOffer,
    asking: bool,
    on: &HomeOn,
) -> Option<UpdateRow> {
    let all = words().kit.screens.workspace_welcome(device().this);
    let (t, rows) = (&all.update, &words().app.settings.updates);
    let idle = matches!(offer.run, None | Some(WorkspaceUpdateRun::Idle { .. }));
    if offer.release.is_some() || (newest.is_none() && idle) {
        return None;
    }
    let title = rows.workspace(name, newest.unwrap_or_default());
    let act = |does: &Rc<dyn Fn()>| {
        let does = does.clone();
        Act::new(move |_, _| does())
    };
    let row = |tone, title: String, line: String, end, hides| UpdateRow {
        kind: UpdateKind::Workspace,
        tone,
        title: title.into(),
        line: Some(line.into()),
        end: Some(end),
        hides,
        who: name.to_owned().into(),
    };
    let press = |label: &str, on_press| UpdateEnd::Press {
        label: label.to_owned().into(),
        on_press,
    };
    Some(match &offer.run {
        None => row(
            UpdateTone::Offer,
            title,
            rows.by_hand(name),
            UpdateEnd::Copy {
                command: offer.command.clone(),
            },
            true,
        ),
        Some(WorkspaceUpdateRun::Idle { busy, .. }) if asking && *busy > 0 => {
            let (ask, update, asked) = (on.ask.clone(), on.update.clone(), on.ask.clone());
            row(
                UpdateTone::Asking,
                t.stop(f64::from(*busy)),
                t.stop_line(name),
                UpdateEnd::Ask {
                    label: t.anyway.clone().into(),
                    on_press: Act::new(move |_, _| {
                        ask(false);
                        update();
                    }),
                    on_cancel: Act::new(move |_, _| asked(false)),
                },
                false,
            )
        }
        Some(WorkspaceUpdateRun::Idle { busy, moves }) => {
            let ask = on.ask.clone();
            // Its data is asked about before anything stops: one question at a time.
            let on_press = if *busy > 0 && !moves {
                Act::new(move |_, _| ask(true))
            } else {
                act(&on.update)
            };
            let line = match busy {
                0 => t.line(name),
                busy => t.busy(f64::from(*busy), name),
            };
            row(
                UpdateTone::Offer,
                title,
                line,
                press(rows.update, on_press),
                true,
            )
        }
        Some(WorkspaceUpdateRun::Confirm { from, to, busy }) => row(
            UpdateTone::Asking,
            t.moves.title(name, to),
            t.moves.line(name, from, f64::from(*busy)),
            UpdateEnd::Ask {
                label: t.moves.press.clone().into(),
                on_press: act(&on.update),
                on_cancel: act(&on.cancel),
            },
            false,
        ),
        Some(WorkspaceUpdateRun::Running(step)) => {
            let steps = [
                t.steps.getting.clone(),
                t.steps.restarting(name),
                t.steps.reconnecting.clone(),
            ];
            let at = *step as usize;
            row(
                UpdateTone::Running,
                t.running(name),
                steps[at].clone(),
                UpdateEnd::Steps {
                    steps: steps.into_iter().map(SharedString::from).collect(),
                    at,
                },
                false,
            )
        }
        Some(WorkspaceUpdateRun::Failed { problem, .. }) => row(
            UpdateTone::Failed,
            t.failed(name),
            problem.to_string(),
            press(&t.try_again, act(&on.update)),
            true,
        ),
    })
}

/// The row of the window's workspace, where that's another computer.
fn home_of(model: &Rc<UpdatesModel>) -> Option<UpdateRow> {
    let home = model.home()?;
    let (asks, updates, cancels) = (model.clone(), home.updating.clone(), home.updating.clone());
    let on = HomeOn {
        update: Rc::new(move || updates.update()),
        cancel: Rc::new(move || cancels.cancel()),
        ask: Rc::new(move |asking| asks.ask_home(asking)),
    };
    home_row(
        &home.name,
        home.newest.as_deref(),
        &home.offer,
        home.asking,
        &on,
    )
}

/// Hears which workers a press is for.
type OnWorkers = Rc<dyn Fn(&[String])>;

/// What a press on the workers' row does.
pub struct WorkersOn {
    pub update: OnWorkers,
    /// Updates these now, stopping the work at them: where they wait for their tasks.
    pub anyway: OnWorkers,
    pub cancel: Rc<dyn Fn(&str)>,
}

/// The workspace's workers' update, as the kit's fleet says it: none where no worker has one.
pub fn workers_row(fleet: Option<FleetUpdate>, count: usize, on: &WorkersOn) -> Option<UpdateRow> {
    let fleet = fleet?;
    let asks = |ids: Vec<String>, on: &OnWorkers| {
        let on = on.clone();
        Act::new(move |_, _| on(&ids))
    };
    let (tone, end, hides) = match fleet.state {
        FleetState::Offer | FleetState::Failed => (
            if fleet.state == FleetState::Offer {
                UpdateTone::Offer
            } else {
                UpdateTone::Failed
            },
            (fleet.press.clone())
                .filter(|_| !fleet.ids.is_empty())
                .map(|label| UpdateEnd::Press {
                    label: label.into(),
                    on_press: asks(fleet.ids.clone(), &on.update),
                }),
            true,
        ),
        FleetState::ByItself => (
            UpdateTone::Quiet,
            Some(UpdateEnd::Copy {
                command: WORKER_UPDATE_COMMAND.into(),
            }),
            true,
        ),
        // Waiting for its tasks: Update anyway, which stops them; else, waiting to connect, Cancel.
        FleetState::Waiting => (
            UpdateTone::Quiet,
            match (&fleet.anyway, &fleet.cancel) {
                (Some(ids), _) if !ids.is_empty() => Some(UpdateEnd::Press {
                    label: words().kit.setup.worker_update.press.anyway.into(),
                    on_press: asks(ids.clone(), &on.anyway),
                }),
                (_, Some(id)) => {
                    let (id, cancel) = (id.clone(), on.cancel.clone());
                    Some(UpdateEnd::Cancel {
                        on_press: Act::new(move |_, _| cancel(&id)),
                    })
                }
                _ => None,
            },
            true,
        ),
        FleetState::Running => (
            UpdateTone::Running,
            Some(match &fleet.step {
                None => UpdateEnd::Count {
                    done: fleet.done.unwrap_or_default() as f64,
                    of: fleet.of.unwrap_or_default() as f64,
                },
                Some(step) => UpdateEnd::Steps {
                    steps: step.names.iter().cloned().map(SharedString::from).collect(),
                    at: step.at,
                },
            }),
            false,
        ),
        FleetState::Done => (UpdateTone::Done, None, false),
    };
    Some(UpdateRow {
        kind: UpdateKind::Workers,
        tone,
        who: match &fleet.one {
            Some(one) => one.name.clone(),
            None => words().app.settings.updates.workers(count as f64),
        }
        .into(),
        title: fleet.title.into(),
        line: Some(fleet.line.into()),
        end,
        hides,
    })
}

/// A worker's update as the kit draws it.
pub fn update_of(update: UpdateView) -> kit::WorkerUpdateView {
    use kit::{WorkerUpdateStep, WorkerUpdateView as View, WorkerUpdateWait, WorkerUpdateWhy};
    let wait = |wait: Wait| WorkerUpdateWait {
        why: match wait.why.as_str() {
            "commands" => WorkerUpdateWhy::Commands,
            "unsent" => WorkerUpdateWhy::Unsent,
            _ => WorkerUpdateWhy::Work,
        },
        title: wait.title,
    };
    match update {
        UpdateView::Offer { to, from } => View::Offer { to, from },
        UpdateView::ByItself { to } => View::ByItself { to },
        UpdateView::AfterTask {
            to,
            waits_for,
            anyway,
            busy,
        } => View::AfterTask {
            to,
            waits_for: waits_for.into_iter().map(wait).collect(),
            anyway: Some(anyway),
            busy: Some(busy),
        },
        UpdateView::WhenOnline { to } => View::WhenOnline { to },
        UpdateView::Running { to, step, note } => View::Running {
            to,
            step: match step {
                Step::Starting => WorkerUpdateStep::Starting,
                Step::Restarting => WorkerUpdateStep::Restarting,
            },
            note,
        },
        UpdateView::Done { version } => View::Done { version },
        UpdateView::Failed { to, message } => View::Failed { to, message },
    }
}

/// A worker as the kit's fleet takes it.
pub fn updating_worker(worker: UpdatingWorker) -> kit::UpdatingWorker {
    kit::UpdatingWorker {
        id: worker.id,
        name: worker.name,
        tasks: worker
            .tasks
            .into_iter()
            .map(|title| kit::WorkerTask { title })
            .collect(),
        update: worker.update.map(update_of),
    }
}

fn kind_of(kind: UpdateKind) -> Kind {
    match kind {
        UpdateKind::App => Kind::App,
        UpdateKind::Workspace => Kind::Workspace,
        UpdateKind::Workers => Kind::Workers,
    }
}

/// Every update under one glyph, left of CPU and memory.
pub fn bar_updates(model: &Rc<UpdatesModel>, goes: &Goes) -> Option<Updates> {
    let app = model.app();
    let list: Vec<kit::UpdatingWorker> = model.workers().into_iter().map(updating_worker).collect();
    let counted = list.iter().filter(|one| one.update.is_some()).count();
    let restarts = model.clone();
    let (asks, anyway, cancels) = (
        model.updates.clone(),
        model.updates.clone(),
        model.updates.clone(),
    );
    let on = WorkersOn {
        update: Rc::new(move |ids| asks.update(ids, false)),
        anyway: Rc::new(move |ids| anyway.update(ids, true)),
        cancel: Rc::new(move |id| cancels.cancel(id)),
    };
    let rows: Vec<UpdateRow> = [
        app.as_ref()
            .and_then(|glance| app_row(glance, Act::new(move |_, _| restarts.restart()))),
        home_of(model),
        workers_row(fleet_update(&list), counted, &on),
    ]
    .into_iter()
    .flatten()
    .filter(|row| !(row.hides && model.hidden(kind_of(row.kind))))
    .collect();
    let t = &words().app.settings.updates;
    // Where an update put aside still is: Althar's own in About, a workspace's and its workers' in Computers.
    let still = model.still().map(|kind| match kind {
        Kind::App => (t.in_about, "about"),
        Kind::Workspace | Kind::Workers => (t.in_computers, "computers"),
    });
    if rows.is_empty() && still.is_none() {
        return None;
    }
    let kinds: Vec<UpdateKind> = rows.iter().map(|row| row.kind).collect();
    let hides = model.clone();
    let mut updates = Updates::new(
        "updates",
        UpdatesProps {
            rows,
            still: still.map(|(place, _)| Still {
                place: place.into(),
            }),
            checking: model.checking(),
            open: None,
        },
    )
    .on_hide(move |kind, _, _| hides.hide(kind_of(kind), kinds.iter().all(|one| *one == kind)));
    if let Some((_, section)) = still {
        let goes = goes.clone();
        updates = updates.on_show(move |_, cx| {
            goes.tell(Going::OpenSettings(Some(section.to_owned())), cx);
        });
    }
    // Only where the app updates.
    if app.is_some() {
        let checks = model.clone();
        updates = updates.on_check(move |_, _| checks.check());
    }
    Some(updates)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Presses no one hears: what each asks is the model's, tested there.
    fn on() -> WorkersOn {
        WorkersOn {
            update: Rc::new(|_| ()),
            anyway: Rc::new(|_| ()),
            cancel: Rc::new(|_| ()),
        }
    }

    fn worker(id: &str, tasks: &[&str], update: UpdateView) -> kit::UpdatingWorker {
        updating_worker(UpdatingWorker {
            id: id.into(),
            name: id.into(),
            tasks: tasks.iter().map(|task| (*task).to_owned()).collect(),
            update: Some(update),
        })
    }

    fn row(list: &[kit::UpdatingWorker]) -> UpdateRow {
        workers_row(fleet_update(list), list.len(), &on()).unwrap()
    }

    fn ready() -> UpdateGlance {
        UpdateGlance {
            ready: Some("0.10.1".into()),
            ..UpdateGlance::default()
        }
    }

    fn after(busy: bool) -> UpdateView {
        UpdateView::AfterTask {
            to: "0.4.0".into(),
            waits_for: Vec::new(),
            anyway: true,
            busy,
        }
    }

    fn label(row: &UpdateRow) -> Option<&str> {
        match &row.end {
            Some(UpdateEnd::Press { label, .. }) => Some(label),
            _ => None,
        }
    }

    #[test]
    fn say_althar_s_own_update_restart_while_nothing_runs_else_at_quitting_restarting_and_why_it_didn_t()
     {
        let row = |glance: UpdateGlance| app_row(&glance, Act::default());
        assert_eq!(row(UpdateGlance::default()), None);
        let offer = row(ready()).unwrap();
        assert_eq!(
            (offer.kind, offer.tone),
            (UpdateKind::App, UpdateTone::Offer)
        );
        assert_eq!(offer.title.as_ref(), "Althar 0.10.1 is ready");
        assert_eq!(offer.who.as_ref(), "Althar 0.10.1");
        assert_eq!(label(&offer), Some("Restart"));
        assert!(offer.hides);
        let quiet = row(UpdateGlance {
            working: true,
            ..ready()
        })
        .unwrap();
        assert_eq!(quiet.tone, UpdateTone::Quiet);
        assert_eq!(
            quiet.line.as_deref(),
            Some("Installs when you quit, as tasks are running here.")
        );
        let restarting = row(UpdateGlance {
            restarting: true,
            ..ready()
        })
        .unwrap();
        assert_eq!(
            (restarting.tone, restarting.hides),
            (UpdateTone::Running, false)
        );
        let failed = row(UpdateGlance {
            failed: Some("No room".into()),
            ..ready()
        })
        .unwrap();
        assert_eq!(failed.tone, UpdateTone::Failed);
        assert_eq!(failed.title.as_ref(), "Couldn’t restart into Althar 0.10.1");
        assert_eq!(failed.line.as_deref(), Some("No room"));
        assert_eq!(label(&failed), Some("Try again"));
    }

    #[test]
    fn say_the_workspace_s_update_as_settings_runs_it_asking_first_where_its_restart_stops_tasks() {
        use althar_kit_screens::update_workspace::{WorkspaceRelease, WorkspaceUpdateStep};
        let on = HomeOn {
            update: Rc::new(|| ()),
            cancel: Rc::new(|| ()),
            ask: Rc::new(|_| ()),
        };
        let offered = |run| WorkspaceUpdateOffer {
            command: "update-it".into(),
            run,
            ..WorkspaceUpdateOffer::default()
        };
        let row = |run, asking| home_row("runner-1", Some("0.3.0"), &offered(run), asking, &on);
        let idle = |busy, moves| Some(WorkspaceUpdateRun::Idle { busy, moves });
        // Nothing newer, or still being looked for: no row.
        let unreleased = WorkspaceUpdateOffer {
            release: Some(WorkspaceRelease::Unreleased),
            ..offered(None)
        };
        assert_eq!(home_row("a", Some("0.3.0"), &unreleased, false, &on), None);
        let known = offered(idle(0, false));
        assert_eq!(home_row("a", None, &known, false, &on), None);

        let offer = row(idle(0, false), false).unwrap();
        assert_eq!(
            (offer.kind, offer.tone),
            (UpdateKind::Workspace, UpdateTone::Offer)
        );
        assert_eq!(offer.title.as_ref(), "runner-1 can update to 0.3.0");
        assert_eq!(
            offer.line.as_deref(),
            Some("runner-1 restarts once, in a minute or two.")
        );
        assert_eq!(label(&offer), Some("Update"));
        let busy = row(idle(2, false), false).unwrap();
        assert_eq!(
            busy.line.as_deref(),
            Some("2 tasks are running on runner-1. They stop while it restarts.")
        );
        let asking = row(idle(2, false), true).unwrap();
        assert_eq!(
            (asking.tone, asking.hides, asking.title.as_ref()),
            (UpdateTone::Asking, false, "Stop 2 running tasks?")
        );
        assert!(
            matches!(&asking.end, Some(UpdateEnd::Ask { label, .. }) if label.as_ref() == "Update anyway")
        );
        let restarting = WorkspaceUpdateRun::Running(WorkspaceUpdateStep::Restarting);
        let running = row(Some(restarting), false).unwrap();
        assert_eq!((running.tone, running.hides), (UpdateTone::Running, false));
        assert_eq!(running.line.as_deref(), Some("Restarting runner-1"));
        assert!(matches!(running.end, Some(UpdateEnd::Steps { at: 1, .. })));
        let failed = WorkspaceUpdateRun::Failed {
            problem: "It dropped".into(),
            offline: true,
        };
        let failed = row(Some(failed), false).unwrap();
        assert_eq!(
            (failed.tone, failed.line.as_deref()),
            (UpdateTone::Failed, Some("It dropped"))
        );
        // Where the window can't run it: its command, to copy.
        assert_eq!(
            row(None, false).unwrap().end,
            Some(UpdateEnd::Copy {
                command: "update-it".into()
            })
        );
    }

    #[test]
    fn say_the_workers_update_as_computers_does() {
        let offer = |id: &str| {
            worker(
                id,
                &[],
                UpdateView::Offer {
                    to: "0.3.0".into(),
                    from: None,
                },
            )
        };
        let both = row(&[offer("a"), offer("b")]);
        assert_eq!(
            (both.kind, both.tone),
            (UpdateKind::Workers, UpdateTone::Offer)
        );
        assert_eq!(both.title.as_ref(), "2 workers can update to 0.3.0");
        assert_eq!(both.who.as_ref(), "2 workers");
        assert!(both.hides && label(&both).is_some());
        let by_itself = row(&[worker(
            "a",
            &[],
            UpdateView::ByItself { to: "0.3.0".into() },
        )]);
        assert_eq!(
            (by_itself.tone, by_itself.who.as_ref()),
            (UpdateTone::Quiet, "a")
        );
        assert_eq!(
            by_itself.end,
            Some(UpdateEnd::Copy {
                command: WORKER_UPDATE_COMMAND.into()
            })
        );
        let running = row(&[worker(
            "a",
            &[],
            UpdateView::Running {
                to: "0.4.0".into(),
                step: Step::Starting,
                note: None,
            },
        )]);
        assert_eq!((running.tone, running.hides), (UpdateTone::Running, false));
        assert_eq!(
            running.line.as_deref(),
            Some("Starting the update to 0.4.0")
        );
        assert!(matches!(running.end, Some(UpdateEnd::Steps { at: 0, .. })));
        assert_eq!(workers_row(None, 0, &on()), None);
    }

    #[test]
    fn never_say_an_update_asked_and_not_yet_told_is_being_got_it_waits_with_a_way_past_it() {
        let asked = row(&[worker("hermes-box", &[], after(false))]);
        assert_eq!(asked.title.as_ref(), "Asking hermes-box to update");
        assert_eq!(
            asked.line.as_deref(),
            Some("It updates once nothing runs on it.")
        );
        let waited = row(&[worker("hermes-box", &[], after(true))]);
        assert_eq!(waited.title.as_ref(), "hermes-box updates once it’s free");
        assert_eq!(waited.line.as_deref(), Some("Something still runs on it."));
        for one in [asked, waited] {
            assert_eq!(one.tone, UpdateTone::Quiet);
            assert_eq!(label(&one), Some("Update anyway"));
        }
    }

    #[test]
    fn offer_update_anyway_for_workers_waiting_for_their_tasks_and_cancel_for_one_waiting_to_connect()
     {
        let at_work = row(&[worker("a", &["Payout export"], after(false))]);
        assert_eq!(label(&at_work), Some("Update anyway"));
        let away = row(&[worker(
            "b",
            &[],
            UpdateView::WhenOnline { to: "0.3.0".into() },
        )]);
        assert!(matches!(away.end, Some(UpdateEnd::Cancel { .. })));
    }
}
