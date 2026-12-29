//! What a connection's predecessors held: the issues, drafts and reviews of one removed on this computer, of the same
//! product on the same server, as the same account, or in the same workspace where both know theirs. Removed and made
//! again, as signing in anew does, a connection is a new one, and they go on through it rather than through one that is
//! gone. Another account or workspace takes none.

use althar_domain::AggregateType;
use althar_record::{Fact, WriteError, Writing, fields, set};

use super::rows::State;
use super::{ConnectionError, Connections};

/// The connection that takes what others left.
pub(super) struct Adopting<'a> {
    pub id: &'a str,
    pub product: &'a str,
    pub web_url: &'a str,
    pub account_id: &'a str,
    pub workspace_key: Option<&'a str>,
}

/// What a connection holds, by its table.
macro_rules! holds {
    ($($table:literal is $kind:ident says $moved:literal;)*) => {
        [$(Held {
            sql: concat!(
                "SELECT id, project_id, connection_id FROM ", $table, " WHERE connection_id IN (
            SELECT was.id FROM connections was
            WHERE was.device_id = ?1 AND was.product = ?2 AND was.web_url = ?3
              AND was.state = 'removed' AND was.id <> ?4
              AND CASE WHEN was.workspace_key IS NULL OR ?5 IS NULL THEN was.account_id = ?6
                ELSE was.workspace_key = ?5 END)"
            ),
            aggregate_type: AggregateType::$kind,
            moved: $moved,
            to: |id| set!($table; "connection_id" => id.to_owned()),
        }),*]
    };
}

struct Held {
    sql: &'static str,
    aggregate_type: AggregateType,
    moved: &'static str,
    to: fn(&str) -> althar_record::ledger::Set,
}

const HOLDS: [Held; 3] = holds! {
    "external_links" is ExternalLink says "external_link.connection_moved";
    "issue_drafts" is IssueDraft says "issue_draft.connection_moved";
    "review_drafts" is ReviewDraft says "review_draft.connection_moved";
};

/// Takes them over.
pub(super) fn adopt(
    writing: &Writing<'_>,
    made: &Adopting<'_>,
    device_id: &str,
    system_id: &str,
) -> Result<(), WriteError> {
    let given = (
        device_id,
        made.product,
        made.web_url,
        made.id,
        made.workspace_key,
        made.account_id,
    );
    for held in &HOLDS {
        let left = writing.read(|connection| {
            let mut statement = connection.prepare_cached(held.sql)?;
            let rows = statement.query_map(given, |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok::<_, WriteError>(rows)
        })?;
        for (id, project_id, was) in left {
            let revision = writing.change(&id, &(held.to)(made.id))?;
            writing.record(&Fact {
                project_id: project_id.as_deref(),
                aggregate_type: held.aggregate_type,
                aggregate_id: &id,
                revision,
                kind: held.moved,
                payload: fields! { "from" => was, "to" => made.id },
                actor_id: system_id,
                command_id: None,
            })?;
        }
    }
    Ok(())
}

impl Connections {
    /// Each connection takes what its predecessors left, as one made again by an Althar before this one didn't: once a
    /// launch.
    pub(super) async fn adopt_all(&self) -> Result<(), ConnectionError> {
        let instance = &self.0.parts.instance;
        for row in self.rows().await?.into_iter().rev() {
            let (device_id, system_id) = (instance.device_id.clone(), instance.system_id.clone());
            let adopting = self.0.parts.ledger.write(None, move |writing| {
                let made = Adopting {
                    id: &row.id,
                    product: &row.product,
                    web_url: &row.web_url,
                    account_id: &row.account_id,
                    workspace_key: row.workspace.as_ref().map(|one| one.key.as_str()),
                };
                Ok::<_, ConnectionError>(adopt(writing, &made, &device_id, &system_id)?)
            });
            adopting.await?;
        }
        Ok(())
    }

    /// Each ready connection whose product reaches one workspace a sign-in, and that doesn't know its own yet, asks it: once
    /// a launch.
    pub(super) async fn learn_workspaces(&self) {
        let rows = match self.rows().await {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "The connections couldn’t be read to learn their workspaces");
                return;
            }
        };
        for row in rows {
            let info = row
                .known()
                .and_then(|product| self.connectors().of(product));
            let reaches_one = info.is_some_and(|one| one.info.workspaces);
            if row.state != State::Ready || row.workspace.is_some() || !reaches_one {
                continue;
            }
            let Some(tracker) = self.adapters_of(&row).tracker else {
                continue;
            };
            let learnt = async {
                match tracker.account().await?.workspace {
                    Some(workspace) => self.learn_workspace(&row, &workspace, None).await,
                    None => Ok(()),
                }
            };
            if let Err(error) = learnt.await {
                tracing::debug!(%error, "A connection didn’t say its workspace");
            }
        }
    }
}
