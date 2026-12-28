//! A session as its calls move it: waiting on the person, and back at work once nothing it asked waits.

use althar_domain::moves::refusal_of_move;
use althar_domain::{PROVIDER_SESSION_LIFECYCLE, ProviderSessionState};
use althar_record::{Set, WriteError, Writing};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;

/// Where a session stands; none where Althar has no record of it.
pub(crate) fn state_of(
    writing: &Writing<'_>,
    session_id: &str,
) -> Result<Option<String>, ActError> {
    writing.read(|connection| {
        first(
            connection,
            "SELECT state FROM provider_sessions WHERE id = ?1",
            [session_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })
}

/// Moves a session along its lifecycle, with what else `set` changes of it: its new revision. A move the lifecycle doesn't
/// allow is a bug, and nothing of its transaction is kept.
pub fn move_session(
    writing: &Writing<'_>,
    session_id: &str,
    to: ProviderSessionState,
    set: Set,
    by: &'static str,
) -> Result<i64, ActError> {
    let stood = state_of(writing, session_id)?
        .ok_or_else(|| ActError::not_found("provider_session", session_id))?;
    let refused = refusal_of_move(&PROVIDER_SESSION_LIFECYCLE, &stood, to, by, session_id);
    if let Some(refused) = refused {
        return Err(WriteError::Forbidden(refused).into());
    }
    let set = set.with("state", to.as_str().to_owned());
    Ok(writing.change(session_id, &set)?)
}

/// What of a session's calls still holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// What it asked leave for, and its questions.
    Everything,
    /// Without its questions, where they no longer wait on this session: they wait on the thread.
    ButQuestions,
}

/// A session waiting on the person goes back to work once nothing it asked still waits, permission or question; one
/// already at work stays as it is.
pub fn release_session(
    writing: &Writing<'_>,
    session_id: &str,
    held_by: Release,
) -> Result<(), ActError> {
    if state_of(writing, session_id)?.as_deref() != Some("waiting_approval") {
        return Ok(());
    }
    let questions = held_by == Release::Everything;
    let open: Option<i64> = writing.read(|connection| {
        first(
            connection,
            "SELECT count(*) AS count FROM attention_requests a LEFT JOIN permission_requests r ON r.id = a.permission_request_id
      WHERE a.state = 'open' AND coalesce(json_extract(a.payload, '$.setAside'), 0) != 1 AND (r.provider_session_id = ?1
        OR (?2 = 1 AND a.kind = 'question' AND a.provider_session_id = ?1))",
            (session_id, questions),
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    if open.unwrap_or_default() == 0 {
        let set = althar_record::set!("provider_sessions";);
        let by = "Permissions.release";
        move_session(writing, session_id, ProviderSessionState::Active, set, by)?;
    }
    Ok(())
}
