//! The tasks a task's lead started, as the task says them (the renderer's `features/task/thread/Started.tsx`): a chip where
//! its lead started one, and a list in its parts. Both are read from the project's board, which the window keeps current,
//! so they show the task where it stands in the board's own words.

use std::rc::Rc;

use althar_contract::{BoardSnapshot, HeardBoardCall, LinkedTask, TaskPhase, ThreadSnapshot};
use althar_kit::foundations::{IconName, TaskStatus as KitStatus};
use althar_kit_chrome::task_parts::{PartIcon, PartTone, TaskPartModel};
use althar_kit_thread::started_task::{StartedTask, StartedTone as KitTone};
use althar_words::words;
use gpui_kit::{App, IntoElement, ParentElement, Styled, Window, div};
use jiff::Timestamp;

use super::model::TaskModel;
use crate::data::boards::board_snapshot_of;
use crate::features::board::started::{Stands, StartedTone, stands_of, started_text};
use crate::shared::tasks::TaskStatus;
use crate::shared::thread::kit;

/// Opens a task, by its thread.
pub type Opens = Rc<dyn Fn(&str, &mut Window, &mut App)>;

fn kit_tone(tone: &StartedTone) -> KitTone {
    match tone {
        StartedTone::Merged => KitTone::Merged,
        StartedTone::Abandoned => KitTone::Abandoned,
        StartedTone::Status(status) => KitTone::Status(match status {
            TaskStatus::Running => KitStatus::Running,
            TaskStatus::Yours => KitStatus::Yours,
            TaskStatus::Done => KitStatus::Done,
            TaskStatus::Paused => KitStatus::Paused,
            TaskStatus::Queued => KitStatus::Queued,
            TaskStatus::Stopped => KitStatus::Stopped,
        }),
    }
}

/// The project's board as the window has read it, for what shows the tasks a lead started: none until it is read.
pub fn board_of(model: &TaskModel, project_id: &str) -> Option<BoardSnapshot> {
    let synced = model.workspace().synced();
    let board = synced
        .store()
        .screens()
        .board(project_id)
        .read(&synced.snapshot());
    board_snapshot_of(&board)
}

/// Whether a task the lead started counts down to starting on its own: its chip needs the clock to tick.
pub fn counts_down(board: &BoardSnapshot, started: &[LinkedTask]) -> bool {
    board.tasks.iter().any(|task| {
        task.phase == TaskPhase::Planned
            && (task.plan.as_ref()).is_some_and(|plan| plan.starts_at.is_some())
            && started.iter().any(|one| one.thread_id == task.thread_id)
    })
}

/// Where a started task stands as the board has it now; one the board no longer holds, long settled, says only that.
fn stands(model: &TaskModel, board: &BoardSnapshot, thread_id: &str, now: Timestamp) -> Stands {
    let Some(work) = board.tasks.iter().find(|task| task.thread_id == thread_id) else {
        return Stands {
            tone: StartedTone::Status(TaskStatus::Done),
            word: started_text().settled.to_owned(),
            detail: None,
        };
    };
    let call = board.calls.iter().find_map(|call| match call {
        HeardBoardCall::BoardCall(call) => {
            (call.task_id.as_deref() == Some(work.task_id.as_str())).then_some(call)
        }
        _ => None,
    });
    let agents = model.agents().unwrap_or_default();
    stands_of(work, call, &now.to_string(), &|id| {
        agents
            .iter()
            .find(|agent| Some(agent.id.as_str()) == id)
            .map_or_else(
                || id.unwrap_or_default().to_owned(),
                |agent| agent.name.clone(),
            )
    })
}

/// A started task as the board stands: its chip.
pub fn started_chip(
    model: &TaskModel,
    board: &BoardSnapshot,
    thread_id: &str,
    title: &str,
    now: Timestamp,
    opens: &Opens,
) -> StartedTask {
    let work = board.tasks.iter().find(|task| task.thread_id == thread_id);
    let stands = stands(model, board, thread_id, now);
    let (opens, thread) = (opens.clone(), thread_id.to_owned());
    StartedTask::new(
        gpui_kit::SharedString::from(format!("started-{thread_id}")),
        work.map_or_else(|| title.to_owned(), |work| work.title.clone()),
        kit_tone(&stands.tone),
        stands.word,
    )
    .detail(stands.detail)
    .model(work.and_then(|work| {
        let lead = work.lead.as_deref()?;
        let names = model.names();
        Some(kit::model(&names.model(
            Some(lead),
            work.lead_model.as_deref(),
            None,
        )))
    }))
    .on_click(move |window, cx| opens(&thread, window, cx))
}

/// The tasks its lead started, as one of its parts: what they stand at, in a few words, and each as the chip its thread
/// has, which opens it. Waiting on the person, the part is in their colour; else live while one is at work.
pub fn started_part(
    model: &TaskModel,
    head: &ThreadSnapshot,
    now: Timestamp,
    opens: &Opens,
) -> Option<TaskPartModel> {
    let started: &[LinkedTask] = head.started.as_deref().filter(|all| !all.is_empty())?;
    let board = board_of(model, &head.project.id)?;
    let all: Vec<Stands> = started
        .iter()
        .map(|one| stands(model, &board, &one.thread_id, now))
        .collect();
    let mut said: Vec<&str> = Vec::new();
    for one in &all {
        if !said.contains(&one.word.as_str()) {
            said.push(&one.word);
        }
    }
    let any = |status: TaskStatus| {
        all.iter()
            .any(|one| one.tone == StartedTone::Status(status))
    };
    let text = &words().app.task.started;
    let chips = started
        .iter()
        .map(|one| started_chip(model, &board, &one.thread_id, &one.title, now, opens));
    Some(TaskPartModel {
        tone: if any(TaskStatus::Yours) {
            Some(PartTone::You)
        } else {
            any(TaskStatus::Running).then_some(PartTone::Live)
        },
        body: Some(div().flex().flex_col().children(chips).into_any_element()),
        ..TaskPartModel::new(
            "started",
            PartIcon::Icon(IconName::Agents),
            text.name,
            text.stands(&said),
        )
    })
}
