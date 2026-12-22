//! The bar's Updates as the kit draws them, a row an update (`features/updates/rows.ts`, `BarUpdates.tsx`), in the words
//! the rest of the window says each with.

use std::rc::Rc;

use althar_kit_chrome::updates::{
    Act, Still, UpdateEnd, UpdateKind, UpdateRow, UpdateTone, Updates, UpdatesProps,
};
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
