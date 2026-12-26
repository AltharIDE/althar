//! `setup/Computers/workerUpdate`: a worker's update, as the window offers and runs it, and the whole fleet's in a line:
//! what the bar's Updates and Settings › Computers both say. The consumer works out where each worker's update stands
//! (its release against the newest, and what its workspace says of an update asked for); this says it.

use althar_words::{types::WorkerUpdateText, words};
use serde::Deserialize;

/// How far a worker's running update has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerUpdateStep {
    Starting,
    Restarting,
}

/// What of its workspace's a worker's update waits for: a task, by its title, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerUpdateWhy {
    Work,
    Commands,
    Unsent,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WorkerUpdateWait {
    pub title: String,
    pub why: WorkerUpdateWhy,
}

/// Where a worker's update stands, as the window shows it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorkerUpdateView {
    /// A newer release is out, and its workspace can ask it to update now.
    Offer {
        to: String,
        #[serde(default)]
        from: Option<String>,
    },
    /// A newer release is out, and it can't be asked.
    ByItself {
        to: String,
    },
    /// Asked while something runs there: it updates once that ends, before its next task.
    AfterTask {
        to: String,
        #[serde(default)]
        waits_for: Vec<WorkerUpdateWait>,
        /// False where Update anyway can't move it sooner.
        #[serde(default)]
        anyway: Option<bool>,
        /// Told, it said something still runs on it that is none of the tasks its workspace knows there.
        #[serde(default)]
        busy: Option<bool>,
    },
    /// Asked while it's offline: it updates once it connects.
    WhenOnline {
        to: String,
    },
    /// Told to update: starting while it's connected, restarting once it drops.
    Running {
        to: String,
        step: WorkerUpdateStep,
        #[serde(default)]
        note: Option<String>,
    },
    Done {
        version: String,
    },
    Failed {
        to: String,
        message: String,
    },
}

/// A task at work on a worker.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct WorkerTask {
    pub title: String,
}

/// A worker, as its update needs it: its name, the tasks at work there, and where its update stands.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct UpdatingWorker {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tasks: Vec<WorkerTask>,
    #[serde(default)]
    pub update: Option<WorkerUpdateView>,
}

impl UpdatingWorker {
    /// The titles of the tasks at work on a worker.
    fn titles(&self) -> Vec<&str> {
        self.tasks.iter().map(|task| task.title.as_str()).collect()
    }
}

/// The command that runs a worker's update now, on it, as its own login: what its timer starts.
pub const WORKER_UPDATE_COMMAND: &str = "systemctl --user start althar-worker-update.service";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FleetState {
    Offer,
    ByItself,
    Waiting,
    Running,
    Failed,
    Done,
}

impl FleetState {
    /// As the web's `data-state` names it.
    pub fn as_str(self) -> &'static str {
        match self {
            FleetState::Offer => "offer",
            FleetState::ByItself => "byItself",
            FleetState::Waiting => "waiting",
            FleetState::Running => "running",
            FleetState::Failed => "failed",
            FleetState::Done => "done",
        }
    }
}

/// Where one runs: the step it is on, and the names of all.
#[derive(Clone, Debug, PartialEq)]
pub struct FleetStep {
    pub at: usize,
    pub names: Vec<String>,
}

/// The fleet's update, in a line: what leads (what failed, what runs, what can update, what waits, what's done) and the
/// rest.
#[derive(Clone, Debug, PartialEq)]
pub struct FleetUpdate {
    pub state: FleetState,
    pub title: String,
    pub line: String,
    /// Where it's about one worker alone: that one.
    pub one: Option<UpdatingWorker>,
    pub step: Option<FleetStep>,
    /// Where several run: how many are done of all.
    pub done: Option<usize>,
    pub of: Option<usize>,
    /// What the press says, where there is one, and the workers it asks.
    pub press: Option<String>,
    pub ids: Vec<String>,
    /// One asked and not started, that can be taken back.
    pub cancel: Option<String>,
    /// Those waiting for the tasks at work there, which Update anyway updates now, stopping that work.
    pub anyway: Option<Vec<String>>,
    /// The command to run by hand: where it can't be asked, or failed.
    pub by_hand: bool,
}

impl FleetUpdate {
    fn new(state: FleetState, title: String, line: String) -> FleetUpdate {
        FleetUpdate {
            state,
            title,
            line,
            one: None,
            step: None,
            done: None,
            of: None,
            press: None,
            ids: Vec::new(),
            cancel: None,
            anyway: None,
            by_hand: false,
        }
    }
}

type Worker<'a> = &'a UpdatingWorker;

fn of<'a>(all: &[Worker<'a>], is: impl Fn(&WorkerUpdateView) -> bool) -> Vec<Worker<'a>> {
    all.iter()
        .copied()
        .filter(|one| one.update.as_ref().is_some_and(&is))
        .collect()
}

fn first<'a>(some: &[Worker<'a>]) -> Option<Worker<'a>> {
    some.first().copied()
}

fn ids(some: &[Worker]) -> Vec<String> {
    some.iter().map(|one| one.id.clone()).collect()
}

/// The release a worker's update is to.
fn to<'a>(one: Option<Worker<'a>>) -> &'a str {
    match one.and_then(|one| one.update.as_ref()) {
        None => "",
        Some(WorkerUpdateView::Done { version }) => version,
        Some(
            WorkerUpdateView::Offer { to, .. }
            | WorkerUpdateView::ByItself { to }
            | WorkerUpdateView::AfterTask { to, .. }
            | WorkerUpdateView::WhenOnline { to }
            | WorkerUpdateView::Running { to, .. }
            | WorkerUpdateView::Failed { to, .. },
        ) => to,
    }
}

fn wait_titles(update: &[WorkerUpdateWait], why: WorkerUpdateWhy) -> Vec<&str> {
    update
        .iter()
        .filter(|one| one.why == why)
        .map(|one| one.title.as_str())
        .collect()
}

/// The fleet's update, said; none where no worker has one.
pub fn fleet_update(list: &[UpdatingWorker]) -> Option<FleetUpdate> {
    fleet_update_with(list, &words().kit.setup.worker_update)
}

/// [`fleet_update`] in the given words.
pub fn fleet_update_with(list: &[UpdatingWorker], t: &WorkerUpdateText) -> Option<FleetUpdate> {
    let all: Vec<Worker> = list.iter().filter(|one| one.update.is_some()).collect();
    if all.is_empty() {
        return None;
    }
    let offer = of(&all, |u| matches!(u, WorkerUpdateView::Offer { .. }));
    let by_itself = of(&all, |u| matches!(u, WorkerUpdateView::ByItself { .. }));
    let after_task = of(&all, |u| matches!(u, WorkerUpdateView::AfterTask { .. }));
    let when_online = of(&all, |u| matches!(u, WorkerUpdateView::WhenOnline { .. }));
    let running = of(&all, |u| matches!(u, WorkerUpdateView::Running { .. }));
    let done = of(&all, |u| matches!(u, WorkerUpdateView::Done { .. }));
    let failed = of(&all, |u| matches!(u, WorkerUpdateView::Failed { .. }));
    let newest = to(first(&offer)
        .or(first(&by_itself))
        .or(first(&running))
        .or(first(&after_task))
        .or(first(&failed))
        .or(first(&done))
        .or(first(&all)));
    let rest = [
        (!done.is_empty()).then(|| t.rest.on(done.len() as f64, to(first(&done)))),
        (!after_task.is_empty()).then(|| t.rest.after_task(after_task.len() as f64)),
        (!when_online.is_empty()).then(|| t.rest.when_online(when_online.len() as f64)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    let single = (all.len() == 1).then(|| all[0]);
    let steps = |name: &str| vec![t.step.starting(newest), t.step.restarting(name)];

    if let Some(single) = single {
        let (name, titles) = (single.name.as_str(), single.titles());
        let update = single.update.as_ref().expect("filtered to have one");
        let mut fleet = match update {
            WorkerUpdateView::Offer { to, from } => {
                let mut fleet = FleetUpdate::new(
                    FleetState::Offer,
                    t.offer.one(name, to),
                    if titles.is_empty() {
                        t.offer_line.free(from.as_deref())
                    } else {
                        t.offer_line.at_work(&titles)
                    },
                );
                fleet.press = Some(
                    if titles.is_empty() {
                        t.press.one
                    } else {
                        t.press.at_work
                    }
                    .to_string(),
                );
                fleet.ids = vec![single.id.clone()];
                fleet
            }
            WorkerUpdateView::ByItself { to } => {
                let mut fleet = FleetUpdate::new(
                    FleetState::ByItself,
                    t.by_itself.one(name, to),
                    t.by_itself.line.to_string(),
                );
                fleet.by_hand = true;
                fleet
            }
            WorkerUpdateView::AfterTask {
                waits_for,
                anyway,
                busy,
                ..
            } => {
                let unsent = wait_titles(waits_for, WorkerUpdateWhy::Unsent);
                let commands = wait_titles(waits_for, WorkerUpdateWhy::Commands);
                // No task to name: asked and not yet told, or told and something still runs on it; never tasks it hasn't.
                let free = titles.is_empty() && waits_for.is_empty();
                let busy = *busy == Some(true);
                let title = if !free {
                    t.after_task.one(name)
                } else if busy {
                    t.after_task.free(name)
                } else {
                    t.after_task.asking(name)
                };
                // What it truly waits for, and what the person can do about it, before the tasks at work there.
                let line = if !unsent.is_empty() {
                    t.after_task.unsent(&unsent)
                } else if !commands.is_empty() {
                    t.after_task.commands(&commands)
                } else if !free {
                    t.after_task.line(&titles)
                } else if busy {
                    t.after_task.busy.to_string()
                } else {
                    t.after_task.asked.to_string()
                };
                let mut fleet = FleetUpdate::new(FleetState::Waiting, title, line);
                fleet.cancel = Some(single.id.clone());
                if *anyway != Some(false) {
                    fleet.anyway = Some(vec![single.id.clone()]);
                }
                fleet
            }
            WorkerUpdateView::WhenOnline { .. } => {
                let mut fleet = FleetUpdate::new(
                    FleetState::Waiting,
                    t.when_online.one(name),
                    t.when_online.line.to_string(),
                );
                fleet.cancel = Some(single.id.clone());
                fleet
            }
            WorkerUpdateView::Running { to, step, note } => {
                let starting = *step == WorkerUpdateStep::Starting;
                let mut fleet = FleetUpdate::new(
                    FleetState::Running,
                    t.running.one(name),
                    note.clone().unwrap_or_else(|| {
                        if starting {
                            t.step.starting(to)
                        } else {
                            t.step.restarting(name)
                        }
                    }),
                );
                fleet.step = Some(FleetStep {
                    at: usize::from(!starting),
                    names: steps(name),
                });
                fleet
            }
            WorkerUpdateView::Done { version } => FleetUpdate::new(
                FleetState::Done,
                t.done.one(name, version),
                t.done.line.to_string(),
            ),
            WorkerUpdateView::Failed { message, .. } => {
                let mut fleet =
                    FleetUpdate::new(FleetState::Failed, t.failed.one(name), message.clone());
                fleet.press = Some(t.press.try_again.to_string());
                fleet.ids = vec![single.id.clone()];
                fleet.by_hand = true;
                fleet
            }
        };
        fleet.one = Some(single.clone());
        return Some(fleet);
    }

    if !failed.is_empty() && running.is_empty() {
        let lone = (failed.len() == 1).then(|| failed[0]);
        let said = match lone.and_then(|one| one.update.as_ref()) {
            Some(WorkerUpdateView::Failed { message, .. }) => message.clone(),
            _ => t.failed.line.to_string(),
        };
        let line = t.sentences(
            &[said.as_str(), rest.as_str()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>(),
        );
        let mut fleet = FleetUpdate::new(
            FleetState::Failed,
            match lone {
                Some(one) => t.failed.one(&one.name),
                None => t.failed.many(failed.len() as f64),
            },
            line,
        );
        fleet.one = lone.cloned();
        fleet.press = Some(t.press.try_again.to_string());
        fleet.ids = ids(&failed);
        fleet.by_hand = true;
        return Some(fleet);
    }
    if !running.is_empty() {
        let asked =
            running.len() + done.len() + after_task.len() + when_online.len() + failed.len();
        let failed_names = failed
            .iter()
            .map(|one| one.name.as_str())
            .collect::<Vec<_>>();
        let line = [
            Some(rest.clone()),
            (!failed.is_empty()).then(|| t.rest.failed(&failed_names)),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let mut fleet = FleetUpdate::new(FleetState::Running, t.running.many(asked as f64), line);
        fleet.done = Some(done.len());
        fleet.of = Some(asked);
        return Some(fleet);
    }
    if !offer.is_empty() {
        let at_work = offer.iter().filter(|one| !one.titles().is_empty()).count();
        let lead = if offer.len() == 1 {
            let titles = offer[0].titles();
            if titles.is_empty() {
                t.offer_line.free(None)
            } else {
                t.offer_line.at_work(&titles)
            }
        } else {
            t.offer_line.many(at_work as f64)
        };
        let also = (!by_itself.is_empty()).then(|| t.by_itself.also(by_itself.len() as f64));
        let sentences = std::iter::once(lead).chain(also).collect::<Vec<_>>();
        let sentences = sentences.iter().map(String::as_str).collect::<Vec<_>>();
        let mut fleet = FleetUpdate::new(
            FleetState::Offer,
            if offer.len() == 1 {
                t.offer.one(&offer[0].name, newest)
            } else {
                t.offer.many(offer.len() as f64, newest)
            },
            t.sentences(&sentences),
        );
        fleet.one = (offer.len() == 1).then(|| offer[0].clone());
        fleet.press = Some(
            if offer.len() == 1 {
                t.press.one
            } else {
                t.press.all
            }
            .to_string(),
        );
        fleet.ids = ids(&offer);
        return Some(fleet);
    }
    if !by_itself.is_empty() {
        let mut fleet = FleetUpdate::new(
            FleetState::ByItself,
            if by_itself.len() == 1 {
                t.by_itself.one(&by_itself[0].name, newest)
            } else {
                t.offer.many(by_itself.len() as f64, newest)
            },
            t.by_itself.line.to_string(),
        );
        fleet.one = (by_itself.len() == 1).then(|| by_itself[0].clone());
        fleet.by_hand = true;
        return Some(fleet);
    }
    let waiting: Vec<Worker> = after_task
        .iter()
        .chain(when_online.iter())
        .copied()
        .collect();
    let movable: Vec<Worker> = after_task
        .iter()
        .copied()
        .filter(|one| {
            !matches!(
                one.update,
                Some(WorkerUpdateView::AfterTask {
                    anyway: Some(false),
                    ..
                })
            )
        })
        .collect();
    if !waiting.is_empty() {
        let title = if waiting.len() == 1 {
            if after_task.len() == 1 {
                t.after_task.one(&waiting[0].name)
            } else {
                t.when_online.one(&waiting[0].name)
            }
        } else if !after_task.is_empty() {
            t.after_task.many(waiting.len() as f64)
        } else {
            t.when_online.many(waiting.len() as f64)
        };
        let line = if done.is_empty() {
            t.after_task.line(&[])
        } else {
            t.rest.on(done.len() as f64, to(first(&done)))
        };
        let mut fleet = FleetUpdate::new(FleetState::Waiting, title, line);
        fleet.one = (waiting.len() == 1).then(|| waiting[0].clone());
        if waiting.len() == 1 {
            fleet.cancel = Some(waiting[0].id.clone());
        }
        if !movable.is_empty() {
            fleet.anyway = Some(ids(&movable));
        }
        return Some(fleet);
    }
    Some(FleetUpdate::new(
        FleetState::Done,
        t.done.many(to(first(&done))),
        t.done.line.to_string(),
    ))
}

/// A worker's update in a few words, under where it stands; none while it's on the newest.
pub fn short_update(update: Option<&WorkerUpdateView>, name: &str) -> Option<String> {
    short_update_with(update, name, &words().kit.setup.worker_update)
}

/// [`short_update`] in the given words.
pub fn short_update_with(
    update: Option<&WorkerUpdateView>,
    name: &str,
    t: &WorkerUpdateText,
) -> Option<String> {
    Some(match update? {
        WorkerUpdateView::Running { to, step, .. } => match step {
            WorkerUpdateStep::Starting => t.step.starting(to),
            WorkerUpdateStep::Restarting => t.step.restarting(name),
        },
        WorkerUpdateView::Done { version } => t.short.done(version),
        WorkerUpdateView::Failed { to, .. } => t.short.failed(to),
        WorkerUpdateView::Offer { to, .. } => t.short.offer(to),
        WorkerUpdateView::ByItself { to } => t.short.by_itself(to),
        WorkerUpdateView::AfterTask { to, .. } => t.short.after_task(to),
        WorkerUpdateView::WhenOnline { to } => t.short.when_online(to),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker(
        id: &str,
        update: Option<WorkerUpdateView>,
        task: Option<Option<&str>>,
    ) -> UpdatingWorker {
        UpdatingWorker {
            id: id.into(),
            name: id.into(),
            tasks: task
                .flatten()
                .map(|title| {
                    vec![WorkerTask {
                        title: title.into(),
                    }]
                })
                .unwrap_or_default(),
            update,
        }
    }

    fn offer(to: &str, from: Option<&str>) -> WorkerUpdateView {
        WorkerUpdateView::Offer {
            to: to.into(),
            from: from.map(Into::into),
        }
    }
    fn after_task(to: &str) -> WorkerUpdateView {
        WorkerUpdateView::AfterTask {
            to: to.into(),
            waits_for: Vec::new(),
            anyway: None,
            busy: None,
        }
    }
    fn when_online(to: &str) -> WorkerUpdateView {
        WorkerUpdateView::WhenOnline { to: to.into() }
    }
    fn running(to: &str, step: WorkerUpdateStep, note: Option<&str>) -> WorkerUpdateView {
        WorkerUpdateView::Running {
            to: to.into(),
            step,
            note: note.map(Into::into),
        }
    }
    fn done(version: &str) -> WorkerUpdateView {
        WorkerUpdateView::Done {
            version: version.into(),
        }
    }
    fn failed(to: &str, message: &str) -> WorkerUpdateView {
        WorkerUpdateView::Failed {
            to: to.into(),
            message: message.into(),
        }
    }
    fn by_itself(to: &str) -> WorkerUpdateView {
        WorkerUpdateView::ByItself { to: to.into() }
    }
    fn said(workers: &[UpdatingWorker]) -> FleetUpdate {
        fleet_update(workers).expect("an update")
    }

    #[test]
    fn says_nothing_where_no_worker_has_an_update() {
        assert_eq!(fleet_update(&[]), None);
        assert_eq!(fleet_update(&[worker("a", None, None)]), None);
        assert_eq!(short_update(None, "a"), None);
    }

    #[test]
    fn says_one_workers_update_in_that_workers_words() {
        let ada = |update, task| [worker("ada", Some(update), task)];
        let fleet = said(&ada(offer("2", Some("1")), None));
        assert_eq!(fleet.state, FleetState::Offer);
        assert_eq!(fleet.title, "ada can update to 2");
        assert_eq!(fleet.line, "From 1. It restarts once, in about a minute.");
        assert_eq!(fleet.press.as_deref(), Some("Update"));

        let fleet = said(&ada(offer("2", None), Some(Some("the poll"))));
        assert_eq!(
            fleet.line,
            "It’s at work on the poll. It updates once that’s done, before its next task."
        );
        assert_eq!(fleet.press.as_deref(), Some("Update once free"));

        let fleet = said(&ada(by_itself("2"), None));
        assert_eq!((fleet.state, fleet.by_hand), (FleetState::ByItself, true));

        let fleet = said(&ada(after_task("2"), Some(Some("the poll"))));
        assert_eq!(fleet.state, FleetState::Waiting);
        assert_eq!(fleet.line, "Once the poll is done, before its next task.");
        assert_eq!(fleet.cancel.as_deref(), Some("ada"));

        // No task of its workspace's to name: asked and not yet told, or told and something of its own still runs there.
        let fleet = said(&ada(after_task("2"), None));
        assert_eq!(fleet.title, "Asking ada to update");
        assert_eq!(fleet.line, "It updates once nothing runs on it.");
        assert_eq!(fleet.anyway, Some(vec!["ada".to_string()]));
        let busy = WorkerUpdateView::AfterTask {
            to: "2".into(),
            waits_for: Vec::new(),
            anyway: None,
            busy: Some(true),
        };
        let fleet = said(&ada(busy, None));
        assert_eq!(fleet.title, "ada updates once it’s free");
        assert_eq!(fleet.line, "Something still runs on it.");
        assert_eq!(fleet.anyway, Some(vec!["ada".to_string()]));

        let fleet = said(&ada(when_online("2"), None));
        assert_eq!(fleet.state, FleetState::Waiting);
        assert_eq!(fleet.title, "ada updates when it connects");

        let fleet = said(&ada(
            running("2", WorkerUpdateStep::Starting, Some("Cancel was too late")),
            None,
        ));
        assert_eq!(fleet.line, "Cancel was too late");
        assert_eq!(fleet.step.map(|step| step.at), Some(0));
        let fleet = said(&ada(running("2", WorkerUpdateStep::Restarting, None), None));
        assert_eq!(fleet.line, "Restarting ada");
        assert_eq!(fleet.step.map(|step| step.at), Some(1));

        let fleet = said(&ada(done("2"), None));
        assert_eq!(
            (fleet.state, fleet.title.as_str()),
            (FleetState::Done, "ada is on 2")
        );
        let fleet = said(&ada(failed("2", "disk full"), None));
        assert_eq!(fleet.state, FleetState::Failed);
        assert_eq!(fleet.line, "disk full");
        assert_eq!(fleet.press.as_deref(), Some("Try again"));
    }

    #[test]
    fn says_several_together_who_failed_who_is_updating_and_who_can() {
        let ada = worker("ada", Some(failed("2", "disk full")), None);
        let grace = worker("grace", Some(failed("2", "no route")), None);
        let fleet = said(&[ada.clone(), grace]);
        assert_eq!(fleet.state, FleetState::Failed);
        assert_eq!(fleet.title, "Couldn’t update 2 workers");
        assert_eq!(fleet.one, None);

        let fleet = said(&[ada, worker("bea", Some(done("2")), None)]);
        assert_eq!(fleet.state, FleetState::Failed);
        assert_eq!(fleet.one.map(|one| one.id), Some("ada".to_string()));
        assert_eq!(fleet.line, "disk full 1 on 2");

        let fleet = said(&[
            worker(
                "ada",
                Some(running("2", WorkerUpdateStep::Starting, None)),
                None,
            ),
            worker("bea", Some(done("2")), None),
            worker("cy", Some(failed("2", "no")), None),
            worker("dee", Some(after_task("2")), None),
            worker("eve", Some(when_online("2")), None),
        ]);
        assert_eq!(fleet.state, FleetState::Running);
        assert_eq!(fleet.title, "Updating 5 workers");
        assert_eq!((fleet.done, fleet.of), (Some(1), Some(5)));
        assert!(fleet.line.contains("cy couldn’t"));

        let fleet = said(&[
            worker("ada", Some(offer("2", None)), Some(Some("poll"))),
            worker("bea", Some(offer("2", None)), None),
            worker("cy", Some(by_itself("2")), None),
        ]);
        assert_eq!(fleet.state, FleetState::Offer);
        assert_eq!(fleet.title, "2 workers can update to 2");
        assert_eq!(fleet.press.as_deref(), Some("Update all"));
        assert!(fleet.line.contains("1 more can’t be asked to update"));

        let fleet = said(&[
            worker("ada", Some(offer("2", None)), None),
            worker("bea", Some(offer("2", None)), None),
        ]);
        assert_eq!(fleet.line, "Each restarts once, between its tasks.");

        let fleet = said(&[
            worker("ada", Some(offer("2", None)), Some(Some("poll"))),
            worker("bea", Some(by_itself("2")), None),
            worker("cy", Some(by_itself("2")), None),
        ]);
        assert_eq!(fleet.title, "ada can update to 2");
        assert!(fleet.line.contains("2 more can’t be asked to update"));

        let fleet = said(&[
            worker("ada", Some(by_itself("2")), None),
            worker("bea", Some(by_itself("2")), None),
        ]);
        assert_eq!((fleet.state, fleet.one), (FleetState::ByItself, None));

        let fleet = said(&[
            worker("ada", Some(after_task("2")), None),
            worker("bea", Some(done("2")), None),
        ]);
        assert_eq!(fleet.state, FleetState::Waiting);
        assert_eq!(fleet.title, "ada updates once its tasks are done");
        assert_eq!(fleet.cancel.as_deref(), Some("ada"));

        let fleet = said(&[
            worker("ada", Some(when_online("2")), None),
            worker("bea", Some(done("2")), None),
        ]);
        assert_eq!(fleet.title, "ada updates when it connects");

        let fleet = said(&[
            worker("ada", Some(after_task("2")), None),
            worker("bea", Some(when_online("2")), None),
        ]);
        assert_eq!(fleet.title, "2 workers update after their tasks");

        let fleet = said(&[
            worker("ada", Some(when_online("2")), None),
            worker("bea", Some(when_online("2")), None),
        ]);
        assert_eq!(fleet.title, "2 workers update when they connect");

        let fleet = said(&[
            worker("ada", Some(done("2")), None),
            worker("bea", Some(done("2")), None),
        ]);
        assert_eq!(fleet.state, FleetState::Done);
        assert_eq!(fleet.title, "Your workers are on 2");
    }

    #[test]
    fn says_one_workers_update_in_a_few_words_under_where_it_stands() {
        let short = |update| short_update(Some(&update), "ada").unwrap();
        assert_eq!(
            short(running("2", WorkerUpdateStep::Starting, None)),
            "Starting the update to 2"
        );
        assert_eq!(
            short(running("2", WorkerUpdateStep::Restarting, None)),
            "Restarting ada"
        );
        assert_eq!(short(offer("2", None)), "Can update to 2");
        assert_eq!(short(done("2")), "Updated to 2");
        assert_eq!(short(failed("2", "no")), "Couldn’t update");
        assert_eq!(short(by_itself("2")), "Can update to 2 by hand");
        assert_eq!(short(after_task("2")), "Updates once it’s free");
        assert_eq!(short(when_online("2")), "Updates when it connects");
    }

    #[test]
    fn says_a_workers_update_through_each_of_its_states_in_computers() {
        let hermes = |update, task: Option<&str>| [worker("wrk_hermes", Some(update), Some(task))];
        let by_what = WorkerUpdateView::AfterTask {
            to: "0.3.0".into(),
            waits_for: vec![WorkerUpdateWait {
                title: "Repair token refresh".into(),
                why: WorkerUpdateWhy::Commands,
            }],
            anyway: None,
            busy: None,
        };
        let fleet = said(&hermes(by_what, Some("Repair token refresh")));
        assert_eq!(fleet.state, FleetState::Waiting);
        assert_eq!(
            fleet.line,
            "Once what you run in Repair token refresh stops. Stop it to update now."
        );
        let fleet = said(&hermes(
            running("0.3.0", WorkerUpdateStep::Restarting, None),
            None,
        ));
        assert_eq!(fleet.title, "Updating wrk_hermes");
        assert_eq!(
            fleet.step.map(|step| step.names),
            Some(vec![
                "Starting the update to 0.3.0".to_string(),
                "Restarting wrk_hermes".to_string()
            ])
        );
        let fleet = said(&hermes(by_itself("0.3.0"), None));
        assert_eq!(
            fleet.line,
            "It can’t be asked to update. Run its update on it yourself."
        );
        assert!(fleet.ids.is_empty() && fleet.by_hand);
    }

    #[test]
    fn reads_the_stories_json() {
        let view: WorkerUpdateView = serde_json::from_str(
            r#"{"state":"afterTask","to":"1","waitsFor":[{"title":"x","why":"unsent"}],"anyway":false}"#,
        )
        .unwrap();
        assert!(matches!(
            view,
            WorkerUpdateView::AfterTask {
                anyway: Some(false),
                ..
            }
        ));
    }

    #[test]
    fn keeps_self_updating_workers_out_of_the_requested_update_and_names_an_offline_one_that_can_cancel()
     {
        let named = |id: &str, update| worker(id, Some(update), None);
        let hermes = worker("hermes", Some(offer("2", None)), Some(Some("the poll")));
        let automatic = named("auto", by_itself("2"));
        let another = named("another", by_itself("2"));
        let offline = named("offline", when_online("2"));
        let done_one = named("done", done("2"));

        let fleet = said(&[hermes, automatic.clone(), another.clone()]);
        assert_eq!(
            fleet.line,
            "It’s at work on the poll. It updates once that’s done, before its next task. 2 more can’t be asked to update."
        );
        assert_eq!(fleet.press.as_deref(), Some("Update"));
        assert_eq!(fleet.ids, ["hermes"]);

        let fleet = said(&[automatic.clone(), done_one.clone()]);
        assert_eq!(fleet.state, FleetState::ByItself);
        assert_eq!(fleet.one.map(|one| one.id), Some("auto".to_string()));
        assert!(fleet.ids.is_empty() && fleet.by_hand);

        let fleet = said(&[automatic, another]);
        assert_eq!(fleet.title, "2 workers can update to 2");
        assert_eq!(fleet.one, None);
        assert!(fleet.ids.is_empty());

        let fleet = said(&[offline.clone(), done_one]);
        assert_eq!(fleet.title, "offline updates when it connects");
        assert_eq!(fleet.line, "1 on 2");
        assert_eq!(fleet.cancel.as_deref(), Some("offline"));

        let fleet = said(&[offline, named("offline2", when_online("2"))]);
        assert_eq!(fleet.state, FleetState::Waiting);
        assert_eq!(fleet.title, "2 workers update when they connect");
        assert!(fleet.ids.is_empty());
        assert_eq!(fleet.cancel, None);
    }

    #[test]
    fn offers_retry_only_for_failed_workers_and_keeps_the_counters_for_other_updates() {
        let named = |id: &str, update| worker(id, Some(update), None);
        let waiting = named("offline", when_online("2"));
        let fleet = said(&[
            named("hermes", failed("2", "No space left")),
            named("second", failed("2", "No space left")),
            waiting.clone(),
            named("other", when_online("2")),
        ]);
        assert_eq!(fleet.state, FleetState::Failed);
        assert_eq!(fleet.one, None);
        assert_eq!(
            fleet.line,
            "Each takes tasks on its release as before. 2 when they connect"
        );
        assert_eq!(fleet.ids, ["hermes", "second"]);
        assert_eq!(fleet.press.as_deref(), Some("Try again"));

        let update = running(
            "2",
            WorkerUpdateStep::Starting,
            Some("Verifying the bundle"),
        );
        let fleet = said(&[named("hermes", update.clone())]);
        assert_eq!(fleet.line, "Verifying the bundle");
        assert_eq!(fleet.step.map(|step| step.at), Some(0));

        let fleet = said(&[named("hermes", update), waiting]);
        assert_eq!(fleet.state, FleetState::Running);
        assert_eq!(fleet.line, "1 when it connects");
        assert_eq!((fleet.done, fleet.of), (Some(0), Some(2)));
        assert!(fleet.ids.is_empty());
    }
}
