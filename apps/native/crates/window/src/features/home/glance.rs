//! What waits on the person and what is in progress, across every project, as the home reads them: for the home's own
//! lists, the edge of the screen, and Settings' pictures of it, which show the same. Each task is where its board's
//! lanes put it (`lanes_over`, by `waiting_on`), so the home, the edge and the tabs count what the board's Needs you
//! and Running show: a task that waits on a call has its call, not a line again among what is in progress; one that
//! waits on issues to file and one ready to accept wait too; stopped work without a call is held Up next; an aside, a
//! chat on Scratch, is in neither.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use althar_contract::{BoardCall, BoardTask, ProjectSummary};

use super::needs::{AnsweredCall, EdgeWork, Need, ProjectRef, Saying, Waits, needs_of, work_of};
use crate::data::boards::{HomeAsked, HomeWork};
use crate::features::board::lanes::{Task, lanes_over, yours_of};
use crate::shared::tasks::waiting::standing_calls;

/// A project as the home draws it: its mark, from its id, which outlives its name; its ink; its name.
pub fn ref_of(project: &ProjectSummary) -> ProjectRef {
    ProjectRef {
        seed: project.id.clone(),
        ink: project.ink,
        name: project.name.clone(),
    }
}

/// The home as its lists read it: the projects, and across them the tasks and the calls the store holds (the
/// contract's `HomeSnapshot`, its cards the boards' own).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeCards {
    pub projects: Vec<ProjectSummary>,
    pub tasks: Vec<HomeWork>,
    pub calls: Vec<HomeAsked>,
}

/// Where the board's lanes put the home's tasks and calls, across every project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeWaits {
    /// The calls that stand for what waits, a task's oldest once (`standing_calls`), in the order they came.
    pub calls: Vec<HomeAsked>,
    /// Tasks that wait on issues their lead drafted, or changes to their issue.
    pub issues: Vec<HomeWork>,
    /// Work ready for the person.
    pub ready: Vec<HomeWork>,
    /// Plans that wait for a task that was abandoned (tasks wait for their blockers).
    pub abandoned: Vec<HomeWork>,
    /// What is in progress: Running's and Up next's, and what waits on a call, in the home's order.
    pub working: Vec<HomeWork>,
    /// How many things wait, each once, as the tabs count them.
    pub waiting: usize,
}

pub fn waits_of(home: Option<&HomeCards>, merging: &HashSet<String>) -> HomeWaits {
    let none = HomeCards::default();
    let home = home.unwrap_or(&none);
    let cards: Vec<BoardTask> = home
        .tasks
        .iter()
        .map(|work| BoardTask::clone(&work.task))
        .collect();
    let calls: Vec<BoardCall> = home.calls.iter().map(|asked| asked.call.clone()).collect();
    // One being merged, or in its merge queue, is in progress, not waiting on the person, until it settles.
    let lanes = lanes_over(&cards, &calls, 0., merging, &HashSet::new());
    let project_of: HashMap<&str, &str> = home
        .tasks
        .iter()
        .map(|work| (work.task.task_id.as_str(), work.project_id.as_str()))
        .collect();
    // Each as the lanes placed it, at work where it is being merged, in its project.
    let home_of = |list: &[Task]| -> Vec<HomeWork> {
        list.iter()
            .filter_map(|task| {
                Some(HomeWork {
                    project_id: (*project_of.get(task.task_id.as_str())?).to_owned(),
                    task: Arc::clone(task),
                })
            })
            .collect()
    };
    let placed: HashMap<&str, &Task> = lanes
        .next
        .iter()
        .chain(&lanes.running)
        .chain(lanes.waiting.iter().map(|one| &one.task))
        .map(|task| (task.task_id.as_str(), task))
        .collect();
    let merged = crate::data::merges::as_merging(&cards, merging, &HashSet::new());
    let standing: HashSet<usize> = standing_calls(&merged, &calls).into_iter().collect();
    HomeWaits {
        calls: home
            .calls
            .iter()
            .enumerate()
            .filter(|(index, _)| standing.contains(index))
            .map(|(_, asked)| asked.clone())
            .collect(),
        issues: home_of(&lanes.issues),
        ready: home_of(&lanes.ready),
        abandoned: home_of(&lanes.abandoned),
        working: home
            .tasks
            .iter()
            .zip(merged)
            .filter(|(work, _)| placed.contains_key(work.task.task_id.as_str()))
            .map(|(work, task)| HomeWork {
                project_id: work.project_id.clone(),
                task: Arc::new(task),
            })
            .collect(),
        waiting: yours_of(&lanes),
    }
}

/// The first few that wait, and how much is in progress, for the edge's pictures.
// kit: home/EdgeGlance once the kit is the model's to name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgeGlance {
    pub waiting: usize,
    /// The first few that wait.
    pub needs: Vec<Need>,
    pub work: EdgeWork,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeGlance {
    pub calls: Vec<HomeAsked>,
    pub working: Vec<HomeWork>,
    /// How many things wait on the person, each once, as the tabs count them.
    pub waiting: usize,
    pub needs: Vec<Need>,
    /// The first few that wait, and how much is in progress, for the edge's pictures.
    pub edge: EdgeGlance,
}

/// What the glance is read with, beside the home.
pub struct Glancing<'a> {
    /// Calls answered here, which stay their lines until the person leaves.
    pub answered: &'a [AnsweredCall],
    /// Tasks being merged, which are in progress, not waiting on the person, until they settle.
    pub merging: &'a HashSet<String>,
    /// Tasks merged from their lines here: each stays its line, where it was, while it merges, its Merge answering the
    /// press.
    pub merged_here: &'a HashSet<String>,
    /// Places that aren't projects, by id, as their calls are listed among the projects': where the person's chats with
    /// no project go. A chat's call waits on them as an aside's does; the chat itself never does.
    pub places: &'a HashMap<String, ProjectRef>,
}

pub fn home_glance_of(
    home: Option<&HomeCards>,
    with: &Glancing<'_>,
    saying: &Saying<'_>,
) -> HomeGlance {
    let refs: HashMap<String, ProjectRef> = home
        .map(|home| home.projects.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|project| (project.id.clone(), ref_of(project)))
        .collect();
    let waits = waits_of(home, with.merging);
    // Merged from its line here, a ready change stays that line while its merge is under way, not counted as waiting;
    // its host having it, in its queue or merged, it goes on.
    let stays: HashSet<&String> = with
        .merged_here
        .iter()
        .filter(|id| with.merging.contains(*id))
        .collect();
    let ready = if stays.is_empty() {
        waits.ready.clone()
    } else {
        let still: HashSet<String> = with
            .merging
            .iter()
            .filter(|id| !stays.contains(id))
            .cloned()
            .collect();
        waits_of(home, &still).ready
    };
    let kept: HashSet<&str> = ready
        .iter()
        .map(|work| work.task.task_id.as_str())
        .filter(|id| with.merging.contains(*id))
        .collect();
    let answered = |call: &BoardCall| with.answered.iter().any(|one| one.call.call.id == call.id);
    let calls: Vec<HomeAsked> = waits
        .calls
        .iter()
        .filter(|asked| !answered(&asked.call))
        .cloned()
        .collect();
    // What has a card above isn't listed again under it: a task whose call was answered here is, until it goes on.
    let carded: HashSet<&str> = calls
        .iter()
        .map(|asked| asked.call.thread_id.as_str())
        .collect();
    // A project not known yet has none of its work shown, nor counted as in progress.
    let working: Vec<HomeWork> = waits
        .working
        .iter()
        .filter(|work| {
            refs.contains_key(&work.project_id)
                && !carded.contains(work.task.thread_id.as_str())
                && !kept.contains(work.task.task_id.as_str())
        })
        .cloned()
        .collect();
    let every: HashMap<String, ProjectRef> = refs
        .iter()
        .chain(with.places)
        .map(|(id, project)| (id.clone(), project.clone()))
        .collect();
    let needs = needs_of(
        &Waits {
            calls: &waits.calls,
            answered: with.answered,
            issues: &waits.issues,
            abandoned: &waits.abandoned,
            ready: &ready,
        },
        &Saying {
            refs: &every,
            ..*saying
        },
    );
    let waits_still = |need: &&Need| {
        need.answer.is_none()
            && need
                .ready
                .as_ref()
                .is_none_or(|(work, _)| !kept.contains(work.task.task_id.as_str()))
    };
    HomeGlance {
        edge: EdgeGlance {
            waiting: waits.waiting,
            needs: needs.iter().filter(waits_still).take(3).cloned().collect(),
            work: work_of(&working),
        },
        calls,
        working,
        waiting: waits.waiting,
        needs,
    }
}
