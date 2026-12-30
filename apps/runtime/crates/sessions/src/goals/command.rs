//! A goal set from the composer (`goalCommand`, packages/contracts/src/messages/goals.ts): `/goal` and what follows it.

use althar_kit::js::trim;
use althar_wire::generated::{
    GoalControl, GoalControlClear, GoalControlEdit, GoalControlPause, GoalControlResume,
    GoalControlSet,
};

/// What `/goal` asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum GoalCommand {
    /// How the goal stands, said in the thread.
    Show,
    Control(GoalControl),
}

/// What follows a command, which is a word of its own.
fn argument<'a>(text: &'a str, command: &str) -> Option<&'a str> {
    let (said, rest) = text.split_at_checked(command.len())?;
    let ends = rest.chars().next().is_none_or(|next| {
        let mut buffer = [0; 4];
        trim(next.encode_utf8(&mut buffer)).is_empty()
    });
    (said.eq_ignore_ascii_case(command) && ends).then(|| trim(rest))
}

/// The goal a message asks for: a command is the whole of it, and a slash inside other text means nothing.
pub fn goal_command(body: &str) -> Option<GoalCommand> {
    let asked = argument(trim(body), "/goal")?;
    let control = match asked.to_lowercase().as_str() {
        "" => return Some(GoalCommand::Show),
        "pause" => GoalControl::Pause(GoalControlPause::default()),
        "resume" => GoalControl::Resume(GoalControlResume::default()),
        "clear" => GoalControl::Clear(GoalControlClear::default()),
        _ => match argument(asked, "edit").filter(|objective| !objective.is_empty()) {
            Some(objective) => GoalControl::Edit(GoalControlEdit {
                objective: objective.to_owned(),
                ..Default::default()
            }),
            None => GoalControl::Set(GoalControlSet {
                objective: asked.to_owned(),
                ..Default::default()
            }),
        },
    };
    Some(GoalCommand::Control(control))
}
