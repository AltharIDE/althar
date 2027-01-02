//! The person's word for what an agent does as they asked (`stands`, packages/runtime/src/connections/errands/errands.ts):
//! their own message in the turn at hand, which the call names, taken only while no errand of it was paused or called off.

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_read::tools::session;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};
use althar_tools::access::Access;
use althar_tools::catalog::Role;

use super::Errands;
use super::kept::{Row, errand_of};
use super::stable;
use crate::failed::Failed;

/// Where no turn of an agent's is live, nobody asked for anything.
pub(super) const NO_TURN: &str = "An asked-for tool runs only during a live turn.";

/// What it is taken for, as an errand's step names the same.
#[derive(Clone, Debug)]
pub struct Asks {
    /// The tool it is done with.
    pub tool: &'static str,
    /// Their message that asks it.
    pub message: String,
    pub target: String,
    pub request: Json,
    /// The task it is done to: a paused step of its with the same tool holds it, whatever it was to do.
    pub task_id: Option<String>,
}

/// Their words in it where it stands now, else why it doesn't.
pub fn stands(
    connection: &Connection,
    access: &Access,
    asks: &Asks,
) -> Result<Result<String, &'static str>, ReadError> {
    if session::turn(connection, access)?.id.is_none() {
        return Ok(Err(NO_TURN));
    }
    let message = &asks.message;
    let said = match said_in(connection, access, message)? {
        Ok(said) => said,
        Err(why) => return Ok(Err(why)),
    };
    let held = "SELECT e.id FROM errands e JOIN errand_steps s ON s.errand_id = e.id
      WHERE e.project_id = ?1 AND e.thread_id = ?2 AND e.message_id = ?3
        AND e.state IN ('paused', 'cancelled') AND s.tool = ?4
        AND ((s.target = ?5 AND s.request = ?6) OR (?7 IS NOT NULL AND s.task_id = ?7))
      LIMIT 1";
    let named = (
        &access.project_id,
        &access.thread_id,
        message,
        asks.tool,
        &asks.target,
        stable(&asks.request),
        &asks.task_id,
    );
    if first(connection, held, named, |_| Ok(()))?.is_some() {
        return Ok(Err(
            "This word’s errand was paused or called off. The person needs to say so again.",
        ));
    }
    Ok(Ok(said))
}

/// The words of a message of the person's in the turn at hand, else why they give none.
pub(super) fn said_in(
    connection: &Connection,
    access: &Access,
    message: &str,
) -> Result<Result<String, &'static str>, ReadError> {
    let turn = session::turn(connection, access)?;
    let theirs = turn.by_person && turn.messages.iter().any(|one| one == message);
    if access.role == Role::Reviewer || !theirs {
        return Ok(Err(
            "This needs the person's message in this turn, from the window or a paired device. News and socket messages cannot give their word.",
        ));
    }
    let said = "SELECT body FROM user_inputs WHERE id = ?1";
    let said: Option<String> = first(connection, said, [message], |row| row.get(0))?;
    Ok(Ok(said.unwrap_or_default()))
}

impl Errands {
    /// The person's words in the message named, of the turn at hand; refused where it gives none.
    pub(crate) async fn word(&self, access: &Access, message: &str) -> Result<String, Failed> {
        let (access, message) = (access.clone(), message.to_owned());
        let read = self.reads.run(Lane::Background, move |connection| {
            said_in(connection, &access, &message)
        });
        read.await?.map_err(|why| Failed::Refused(why.into()))
    }
}

/// An errand of the thread that calls, else why it isn't one.
pub(super) fn owned(
    connection: &Connection,
    access: &Access,
    id: &str,
) -> Result<Result<Row, &'static str>, ReadError> {
    let its = |row: &Row| row.project_id == access.project_id && row.thread_id == access.thread_id;
    let row = errand_of(connection, id)?;
    let row = row.filter(|row| its(row) && access.role != Role::Reviewer);
    Ok(row.ok_or("This errand does not belong to this thread."))
}
