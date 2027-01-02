//! What the coordinator's tools do, which a task's lead has too (ADR-097; the `pool` of packages/runtime/src/coordinator/
//! coordinator.ts), beside those that only read the record ([`althar_rt_read::tools`]): the project and its notes, what can
//! lead a task, drafting, planning and starting one, and the window's buttons on a task's lead.

mod accepting;
mod acting;
pub mod app;
mod artifacts;
mod automations;
mod buttons;
mod canvases;
mod changing;
pub mod computer;
mod drafting;
mod fetching;
mod goals;
mod helpers;
mod in_place;
mod issues;
mod leads;
mod models;
mod notes;
mod offering;
mod pages;
mod parts;
pub mod planner;
mod proposing;
mod pull_requests;
mod releading;
mod reviewing;
mod running;
mod settings;
mod setups;
mod shipping;
mod starting;
mod task_reviews;
mod tuning;
mod whereabouts;
pub mod words;

use althar_domain::kinds;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Ledger, WriteError, Writing};
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::accounts::usage::PlanUsage;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_sessions::briefs::record::overview::{notes_section, project_overview};
use althar_rt_store::notes::notes_of;
use althar_rt_store::{Instance, Lane, ReadError, Reads};
use althar_tools::failure::{Failure, Says};
use althar_tools::registry::{Answer, Call, Handlers};

use planner::Planning;

/// What they stand on. Cloning it shares it.
#[derive(Clone)]
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub policies: Policies,
    /// Which agents can run here, and how much room each has.
    pub limits: Limits,
    pub plan_usage: PlanUsage,
    /// The runtime's words for what fails under one.
    pub says: Says,
}

/// The tools done here, with what each answers: those that make and plan tasks through `planning`, once the runtime has all they
/// stand on.
pub fn handlers<A>(parts: &Parts, planning: &Planning) -> Handlers<A> {
    let [overview, keep, drop, presets, usable] = std::array::from_fn(|_| parts.clone());
    let [drafts, proposes, starts, draws, renames, sets] =
        std::array::from_fn(|_| planning.clone());
    let [parts_of, adds] = std::array::from_fn(|_| planning.clone());
    let [changes, passes, retries, compacts, tunes, releads] =
        std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("draft_task", move |call| {
            drafting::draft_task(drafts.clone(), call)
        })
        .with("propose_plan", move |call| {
            proposing::propose_plan(proposes.clone(), call)
        })
        .with("start_task", move |call| {
            starting::start_task(starts.clone(), call)
        })
        .with("start_artifact", move |call| {
            artifacts::start_artifact(draws.clone(), call)
        })
        .with("rename_task", move |call| {
            leads::rename_task(renames.clone(), call)
        })
        .with("make_it_a_change", move |call| {
            changing::make_it_a_change(changes.clone(), call)
        })
        .with("set_goal", move |call| goals::set_goal(sets.clone(), call))
        .with("message_lead", move |call| {
            leads::message_lead(passes.clone(), call)
        })
        .with("try_again", move |call| {
            leads::try_again(retries.clone(), call)
        })
        .with("compact_lead", move |call| {
            leads::compact_lead(compacts.clone(), call)
        })
        .with("set_part_of_issue", move |call| {
            issues::set_part_of_issue(parts_of.clone(), call)
        })
        .with("add_issue", move |call| {
            issues::add_issue(adds.clone(), call)
        })
        .with("change_lead", move |call| {
            releading::change_lead(releads.clone(), call)
        })
        .with("tune_preset", move |call| {
            tuning::tune_preset(tunes.clone(), call)
        })
        .with("project_overview", move |call| {
            overview.clone().overview(call)
        })
        .with("keep_note", move |call| notes::keep(keep.clone(), call))
        .with("drop_note", move |call| notes::drop(drop.clone(), call))
        .with("list_presets", move |call| {
            models::list_presets(presets.clone(), call)
        })
        .with("list_models", move |call| {
            models::list_models(usable.clone(), call)
        })
        .and(steering(planning))
        .and(reviews(planning))
        .and(parts_and_work(planning))
        .and(folders(planning))
        .and(of_the_app(planning))
        .and(settings(planning))
        .and(automations(planning))
        .and(helping(planning))
        .and(canvases::handlers(planning))
}

/// The folders work is done in, and what runs in them.
fn folders<A>(planning: &Planning) -> Handlers<A> {
    let [installs, records, fetches] = std::array::from_fn(|_| planning.clone());
    let [runs, stops, ways, keeps] = std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("install_dependencies", move |call| {
            setups::install_dependencies(installs.clone(), call)
        })
        .with("record_setup", move |call| {
            setups::record_setup(records.clone(), call)
        })
        .with("fetch_from_remote", move |call| {
            fetching::fetch_from_remote(fetches.clone(), call)
        })
        .with("run_project", move |call| {
            running::run_project(runs.clone(), call)
        })
        .with("stop_project", move |call| {
            running::stop_project(stops.clone(), call)
        })
        .with("set_run_command", move |call| {
            running::set_run_command(ways.clone(), call)
        })
        .with("keep_run", move |call| {
            running::keep_run(keeps.clone(), call)
        })
}

/// What the app does for agents: pages, and this computer's apps.
fn of_the_app<A>(planning: &Planning) -> Handlers<A> {
    let [shots, drives] = std::array::from_fn(|_| planning.clone());
    let others = Handlers::default()
        .with("screenshot", move |call| {
            pages::screenshot(shots.clone(), call)
        })
        .with("computer", move |call| {
            computer::computer(drives.clone(), call)
        });
    pages::PAGE_TOOLS.into_iter().fold(others, |tools, name| {
        let planning = planning.clone();
        tools.with(name, move |call| pages::page(planning.clone(), call))
    })
}

/// What the Settings screens show, read and changed.
fn settings<A>(planning: &Planning) -> Handlers<A> {
    let [reads, changes] = std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("read_settings", move |call| {
            settings::read_settings(reads.clone(), call)
        })
        .with("change_settings", move |call| {
            settings::change_settings(changes.clone(), call)
        })
}

/// The reviews of others' pull requests, and those a task is offered.
fn reviews<A>(planning: &Planning) -> Handlers<A> {
    let [starts, adds, offers, runs] = std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("review_pull_request", move |call| {
            reviewing::review_pull_request(starts.clone(), call)
        })
        .with("add_review", move |call| {
            reviewing::add_review(adds.clone(), call)
        })
        .with("offer_review", move |call| {
            offering::offer_review(offers.clone(), call)
        })
        .with("run_it", move |call| reviewing::run_it(runs.clone(), call))
}

/// The agents a lead starts beside it.
fn helping<A>(planning: &Planning) -> Handlers<A> {
    let [starts, asks, stops] = std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("start_helper", move |call| {
            helpers::start_helper(starts.clone(), call)
        })
        .with("ask_helper", move |call| {
            helpers::ask_helper(asks.clone(), call)
        })
        .with("stop_helper", move |call| {
            helpers::stop_helper(stops.clone(), call)
        })
}

/// What starts work by itself.
fn automations<A>(planning: &Planning) -> Handlers<A> {
    let [proposes, changes, pauses, resumes, runs] = std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("propose_automation", move |call| {
            automations::propose(proposes.clone(), call)
        })
        .with("change_automation", move |call| {
            automations::change(changes.clone(), call)
        })
        .with("pause_automation", move |call| {
            automations::pause(pauses.clone(), call)
        })
        .with("resume_automation", move |call| {
            automations::resume(resumes.clone(), call)
        })
        .with("run_automation_now", move |call| {
            automations::run(runs.clone(), call)
        })
}

/// What is done to a task as a whole, and the window's other buttons on it.
fn steering<A>(planning: &Planning) -> Handlers<A> {
    let [stops, holds, restarts, settles] = std::array::from_fn(|_| planning.clone());
    let [accepts, pushes] = std::array::from_fn(|_| planning.clone());
    let [waits, answers, fronts, anyway, unfollows, attaches] =
        std::array::from_fn(|_| planning.clone());
    let [skips, after_merge, found] = std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("stop_task", move |call| {
            acting::stop_task(stops.clone(), call)
        })
        .with("hold_task", move |call| {
            acting::hold_task(holds.clone(), call)
        })
        .with("restart_task", move |call| {
            acting::restart_task(restarts.clone(), call)
        })
        .with("settle_task", move |call| {
            acting::settle_task(settles.clone(), call)
        })
        .with("accept_task", move |call| {
            accepting::accept_task(accepts.clone(), call)
        })
        .with("push_accepted_task", move |call| {
            accepting::push_accepted_task(pushes.clone(), call)
        })
        .with("wait_for_tasks", move |call| {
            buttons::wait_for_tasks(waits.clone(), call)
        })
        .with("answer_stuck_step", move |call| {
            buttons::answer_stuck_step(answers.clone(), call)
        })
        .with("skip_review", move |call| {
            task_reviews::skip_review(skips.clone(), call)
        })
        .with("review_after_merge", move |call| {
            task_reviews::review_after_merge(after_merge.clone(), call)
        })
        .with("answer_review_after_merge", move |call| {
            task_reviews::answer_review_after_merge(found.clone(), call)
        })
        .with("move_to_front", move |call| {
            buttons::move_to_front(fronts.clone(), call)
        })
        .with("start_anyway", move |call| {
            buttons::start_anyway(anyway.clone(), call)
        })
        .with("attach_pull_request", move |call| {
            pull_requests::attach_pull_request(attaches.clone(), call)
        })
        .with("stop_following", move |call| {
            buttons::stop_following(unfollows.clone(), call)
        })
}

/// A task's parts, and its work on its way out.
fn parts_and_work<A>(planning: &Planning) -> Handlers<A> {
    let [starts, joins, adds, changes, removes, points] = std::array::from_fn(|_| planning.clone());
    let [pushes, ships, finds, opens, sends, resolves] = std::array::from_fn(|_| planning.clone());
    Handlers::default()
        .with("start_change", move |call| {
            parts::start_change(starts.clone(), call)
        })
        .with("join_changes", move |call| {
            shipping::join_changes(joins.clone(), call)
        })
        .with("add_part", move |call| parts::add_part(adds.clone(), call))
        .with("change_part", move |call| {
            parts::change_part(changes.clone(), call)
        })
        .with("remove_part", move |call| {
            parts::remove_part(removes.clone(), call)
        })
        .with("work_toward", move |call| {
            shipping::work_toward(points.clone(), call)
        })
        .with("push_task", move |call| {
            shipping::push_task(pushes.clone(), call)
        })
        .with("ship_task", move |call| {
            shipping::ship_task(ships.clone(), call)
        })
        .with("find_base_again", move |call| {
            shipping::find_base_again(finds.clone(), call)
        })
        .with("open_task_pull_request", move |call| {
            shipping::open_task_pull_request(opens.clone(), call)
        })
        .with("push_task_branch", move |call| {
            shipping::push_task_branch(sends.clone(), call)
        })
        .with("resolve_conflicts", move |call| {
            shipping::resolve_conflicts(resolves.clone(), call)
        })
}

impl Parts {
    /// Reads the record: nobody waits on its screen for it.
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, Failure> {
        let read = self.reads.run(Lane::Background, read).await;
        read.map_err(|error| self.says.failed(error))
    }

    /// A command of the coordinator's own, a new one each call: what it does twice it means twice.
    fn envelope(
        &self,
        writing: &Writing<'_>,
        command_type: &'static str,
        payload: Json,
    ) -> Result<Envelope, WriteError> {
        Ok(Envelope {
            command_id: writing.id::<kinds::Command>()?,
            command_type,
            actor_id: self.instance.coordinator_id.clone(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload,
        })
    }

    /// `project_overview`: its repositories, its tasks, its rules, and its notes.
    async fn overview(self, call: Call) -> Result<Answer, Failure> {
        let project_id = call.access.project_id;
        let rules = self.policies.current(&project_id).await;
        let rules = rules.map_err(|error| self.says.failed(error))?.rules;
        let instance = self.instance.clone();
        let read = self.read(move |connection| {
            let project = project_overview(connection, &instance, &project_id, &rules)?;
            let notes = notes_section(&notes_of(connection, &project_id)?);
            Ok(format!("{project}\n\n{notes}"))
        });
        read.await.map(Answer::Text)
    }
}
