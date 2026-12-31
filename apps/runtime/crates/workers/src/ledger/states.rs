//! The worker ledger's states (packages/runtime/src/api/workerWorkspace/ledgerStates.ts): a diagnostic's or a project command's
//! attempt and an agent's run on a worker are drawn here, and every statement that moves one is written here. The ledger is a file
//! of its own, apart from the store, so its states are none of the store's. Each statement moves a row only from the states it
//! names, fenced as its caller says, so of two moves from one state one is made; and its edges are checked as the ledger opens, so
//! one its lifecycle doesn't draw fails before any row moves.

/// The edges a state may move along, and where a row starts.
pub(super) struct Lifecycle {
    name: &'static str,
    starts: &'static [&'static str],
    edges: &'static [(&'static str, &'static [&'static str])],
}

/// A diagnostic or a project's command: queued for its worker, offered as it asks for work, and claimed on a lease. Claimed, it
/// ends as its worker says; one queued or offered is cancelled at once; one its worker was removed under ends unknown.
pub(super) const ATTEMPT: Lifecycle = Lifecycle {
    name: "A worker attempt",
    starts: &["queued"],
    edges: &[
        ("queued", &["offered", "cancelled", "unknown"]),
        ("offered", &["claimed", "cancelled", "unknown"]),
        ("claimed", &["succeeded", "failed", "cancelled", "unknown"]),
    ],
};

/// An agent's run on a worker: active until its worker says it exited, was stopped, or never started.
pub(super) const RUN: Lifecycle = Lifecycle {
    name: "A worker run",
    starts: &["active"],
    edges: &[("active", &["exited", "stopped", "start_failed"])],
};

/// A move of a ledger row's state.
pub(super) struct Move<'a> {
    /// Where it may move from: a row that stands anywhere else is left as it is.
    pub from: &'a [&'a str],
    pub to: &'a str,
    /// What else changes with its state: its values come before `row`'s.
    pub set: Option<&'a str>,
    /// Which row, with the fence it moves under.
    pub row: &'a str,
    /// What the statement returns of the row it moved.
    pub returning: Option<&'a str>,
    /// Whose move it is, said where its lifecycle doesn't draw it.
    pub by: &'a str,
}

/// A move or a start its lifecycle doesn't draw.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct NotDrawn(String);

/// The statement that moves a row's state so, its edges checked.
pub(super) fn moving(
    lifecycle: &Lifecycle,
    table: &str,
    to: &Move<'_>,
) -> Result<String, NotDrawn> {
    for from in to.from {
        let edges = lifecycle.edges.iter().find(|(state, _)| state == from);
        let is_drawn = edges.is_some_and(|(_, edges)| edges.contains(&to.to));
        if *from != to.to && !is_drawn {
            return Err(NotDrawn(format!(
                "{} may not move from {from} to {}, which its lifecycle doesn't draw: by {}",
                lifecycle.name, to.to, to.by
            )));
        }
    }
    let set = to.set.map(|set| format!(", {set}")).unwrap_or_default();
    let from: Vec<String> = to.from.iter().map(|state| format!("'{state}'")).collect();
    let returning = to.returning.map(|columns| format!(" RETURNING {columns}"));
    Ok(format!(
        "UPDATE {table} SET state = '{}'{set} WHERE ({}) AND state IN ({}){}",
        to.to,
        to.row,
        from.join(", "),
        returning.unwrap_or_default()
    ))
}

/// A state a row is made in, as SQL, checked to be one its lifecycle starts in.
pub(super) fn made_in(lifecycle: &Lifecycle, state: &str, by: &str) -> Result<String, NotDrawn> {
    if lifecycle.starts.contains(&state) {
        return Ok(format!("'{state}'"));
    }
    Err(NotDrawn(format!(
        "{} may not be made {state}, where its lifecycle doesn't start: by {by}",
        lifecycle.name
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to<'a>(from: &'a [&'a str], to: &'a str) -> Move<'a> {
        Move {
            from,
            to,
            set: Some("output = ?"),
            row: "id = ? OR id = ?",
            returning: Some("id"),
            by: "a test",
        }
    }

    #[test]
    fn a_move_goes_only_from_where_it_says_and_only_where_it_is_drawn() {
        let moved = moving(
            &ATTEMPT,
            "diagnostic",
            &to(&["claimed", "offered"], "unknown"),
        );
        let written = "UPDATE diagnostic SET state = 'unknown', output = ? WHERE (id = ? OR id = ?) AND state IN ('claimed', 'offered') RETURNING id";
        assert_eq!(moved.as_deref(), Ok(written));
        let not = moving(&ATTEMPT, "diagnostic", &to(&["queued"], "claimed")).unwrap_err();
        let said = "A worker attempt may not move from queued to claimed, which its lifecycle doesn't draw: by a test";
        assert_eq!(not.to_string(), said);
        // An end is the end, and nothing is made in one.
        assert!(moving(&RUN, "agent_worker_run", &to(&["exited"], "active")).is_err());
        assert_eq!(made_in(&RUN, "active", "a test").as_deref(), Ok("'active'"));
        assert!(made_in(&RUN, "exited", "a test").is_err());
    }
}
