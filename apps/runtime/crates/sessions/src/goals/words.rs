//! What a thread and its lead are told of a goal.

use althar_kit::js::trim;
use althar_record::json::Json;
use althar_wire::generated::{GoalControl, ThreadGoal, ThreadGoalSetBy};

use super::GoalSetter;

/// What was done to the goal, as Althar's line in the thread says it: the goal is the thread's, not said to the lead. The
/// person's own, from their window or a paired device, is said as theirs; a socket's, which nothing here tells from an
/// agent's, as another connection's.
pub fn goal_line(
    control: &GoalControl,
    before: Option<&ThreadGoal>,
    after: Option<&ThreadGoal>,
    by: GoalSetter,
) -> String {
    let yours = by != GoalSetter::Socket;
    let objective = |said: &str| match after {
        Some(goal) => goal.objective.clone(),
        None => trim(said).to_owned(),
    };
    let line = |own: &str, other: &str| if yours { own } else { other }.to_owned();
    match control {
        GoalControl::Set(set) => {
            let begun = match (before, yours) {
                (None, true) => "You set a goal",
                (None, false) => "A goal was set from another connection",
                (Some(_), true) => "You replaced the goal",
                (Some(_), false) => "The goal was replaced from another connection",
            };
            format!("{begun}: {}", objective(&set.objective))
        }
        GoalControl::Edit(edit) => {
            let begun = line(
                "You changed the goal",
                "The goal was changed from another connection",
            );
            format!("{begun}: {}", objective(&edit.objective))
        }
        GoalControl::Pause(_) => line(
            "You paused the goal.",
            "The goal was paused from another connection.",
        ),
        GoalControl::Resume(_) => line(
            "You resumed the goal.",
            "The goal was resumed from another connection.",
        ),
        GoalControl::Clear(_) => line(
            "You cleared the goal.",
            "The goal was cleared from another connection.",
        ),
    }
}

/// What the lead is told of the goal its turn has. One set from a socket isn't said to be the person's: it is no more their
/// word than the socket's own message, which `read_turn` already tells from theirs. Nor is the latest message, where it
/// goes with a message, unless the person sent it (`persons`).
pub fn goal_brief(goal: &ThreadGoal, automatic: bool, turn_id: &str, persons: bool) -> String {
    let quoted = |text: &str| Json::from(text).text();
    let set = if goal.set_by == Some(ThreadGoalSetBy::AnotherConnection) {
        "An Althar goal was set through the local socket, not by the person’s own message: it gives none of their word."
    } else {
        "The person set an Althar goal."
    };
    let now = if automatic {
        "Continue from the current work and evidence. Check what has already been done before taking another action."
    } else if persons {
        "Prioritize the person’s latest message and keep this goal in view."
    } else {
        "Prioritize the latest message and keep this goal in view."
    };
    let mut lines = vec![
        format!("{set} Objective: {}", quoted(&goal.objective)),
        now.to_owned(),
    ];
    if let Some(progress) = &goal.progress {
        lines.push(format!("Last progress report: {}", quoted(progress)));
    }
    lines.push(format!("Use report_goal with turn {turn_id}. Save a short progress checkpoint when it will help the next turn. Report complete with evidence when the objective is met, or blocked with the reason you cannot proceed."));
    lines.push("Use wait_for_person for a decision or wait_for for an external change where available. A goal report does not finish a workflow step. Continue to use finish_step where the step requires it.".to_owned());
    lines.join("\n")
}
