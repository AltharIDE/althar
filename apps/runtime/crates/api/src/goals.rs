//! A thread's goal, of the `threads` area (`SetThreadGoal`, and `/goal` in `Send`, packages/runtime/src/api/threads.ts):
//! set by a client, the person's own window, a device paired to give their word, or a socket, whose goal drives the lead as
//! its messages do and is never the person's word.

use althar_kit::errors::{ErrorCode, ForbiddenWhy, GoalRefusedWhy};
use althar_record::rusqlite::Connection;
use althar_rt_sessions::goals::command::{GoalCommand, goal_command};
use althar_rt_sessions::goals::{GoalLead, GoalSetter, goal_refused, goal_thread};
use althar_rt_sessions::sessions::pursuing::GoalAsked;
use althar_rt_store::{ActError, Lane};
use althar_wire::generated::{
    ClientRole, GoalControl, SendPayload, SetThreadGoalPayload, ThreadGoal,
};
use althar_wire::server::Answered;

use crate::commanded::Commanded;

impl<P> Commanded<P> {
    /// Who sets a goal over this connection: one of the workspace's own sets none.
    fn goal_setter(&self) -> Result<GoalSetter, ActError> {
        match self.caller.identity.role {
            ClientRole::Window => Ok(GoalSetter::Window),
            ClientRole::PairedDevice => Ok(GoalSetter::PairedDevice),
            ClientRole::Socket => Ok(GoalSetter::Socket),
            ClientRole::Internal => {
                let why = ForbiddenWhy::Goals;
                Err(ErrorCode::Forbidden { why }.into())
            }
        }
    }

    async fn controls_goal(
        &self,
        thread_id: &str,
        control: GoalControl,
        lead: Option<GoalLead>,
    ) -> Result<Option<ThreadGoal>, ActError> {
        let asked = GoalAsked {
            thread_id: thread_id.to_owned(),
            control,
            by: self.goal_setter()?,
            lead,
        };
        let sessions = &self.services.sessions;
        sessions.control_goal(Some(self.cause()), asked).await
    }
}

/// `SetThreadGoal`.
pub async fn set_thread_goal(
    asked: Commanded<SetThreadGoalPayload>,
) -> Answered<Option<ThreadGoal>> {
    let given = &asked.payload;
    let lead = given.lead.as_ref().map(|lead| GoalLead {
        agent_id: lead.agent_id.clone(),
        model: lead.model.clone(),
        effort: lead.effort.clone(),
    });
    let set = asked.controls_goal(&given.thread_id, given.control.clone(), lead);
    set.await.map_err(asked.failed())
}

/// Does what `/goal` asks for in a message to a task's thread: whether that is what the message was.
pub(crate) async fn said_goal(asked: &Commanded<SendPayload>) -> Result<bool, ActError> {
    let given = &asked.payload;
    let Some(command) = goal_command(&given.body) else {
        return Ok(false);
    };
    let thread = given.thread_id.clone();
    let of_task = move |connection: &Connection, _: &_| goal_thread(connection, &thread);
    let reads = &asked.services.queries;
    if (reads.read(Lane::Interactive, of_task).await?).is_none() {
        return Ok(false);
    }
    asked.goal_setter()?;
    let parts = [
        given.images.as_ref().map(Vec::len),
        given.files.as_ref().map(Vec::len),
        given.comments.as_ref().map(Vec::len),
        given.canvas_comments.as_ref().map(Vec::len),
    ];
    if parts.into_iter().flatten().any(|parts| parts > 0) {
        return Err(goal_refused(GoalRefusedWhy::Attachments));
    }
    match command {
        GoalCommand::Show => {
            let sessions = &asked.services.sessions;
            let said = sessions.say_goal(Some(asked.cause()), &given.thread_id);
            said.await?;
        }
        GoalCommand::Control(control) => {
            (asked.controls_goal(&given.thread_id, control, None)).await?;
        }
    }
    Ok(true)
}
