//! What an automation's own runs did where its looks read: it never runs on that, or it would start itself again without end.

use std::collections::HashMap;

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::json::Num;
use althar_connectors::model::{ChangeState, CodeHost, Repository};
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use serde_json::Value;

/// The newest pull requests of an automation's own whose merge may be what moved the default branch.
const OWN_MERGES: usize = 5;

/// An issue one of its runs filed: the labels it filed it with, and whether it did for someone.
pub(super) struct Filed {
    pub(super) labels: Vec<String>,
    pub(super) is_assigned: bool,
}

/// What an automation's runs did.
pub(super) struct Own {
    /// The pull requests they opened, the newest first: each its link, in small letters, and its number.
    changes: Vec<(String, Option<f64>)>,
    /// The issues they filed, by the key a look gives one.
    pub(super) issues: HashMap<String, Filed>,
}

impl Own {
    pub(super) fn of(connection: &Connection, automation_id: &str) -> Result<Self, ReadError> {
        let changes = "SELECT lower(url), json_extract(snapshot, '$.number') FROM external_links
            WHERE kind = 'change' AND task_id IN (SELECT task_id FROM automation_occurrences WHERE automation_id = ?1)
            ORDER BY created_at DESC, rowid DESC";
        let changes = rows(connection, changes, [automation_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        let filed = "SELECT product, issue_ref, labels, fields FROM issue_drafts
            WHERE state = 'filed' AND thread_id IN (
              SELECT t.id FROM threads t JOIN automation_occurrences o ON o.task_id = t.task_id WHERE o.automation_id = ?1)";
        let filed = rows(connection, filed, [automation_id], |row| {
            let (product, reference): (String, String) = (row.get(0)?, row.get(1)?);
            let (labels, fields): (String, String) = (row.get(2)?, row.get(3)?);
            let fields: Value = serde_json::from_str(&fields).unwrap_or_default();
            let added = fields["assignee"]["add"].as_array();
            let filed = Filed {
                labels: serde_json::from_str(&labels).unwrap_or_default(),
                is_assigned: added.is_some_and(|added| !added.is_empty()),
            };
            Ok((format!("{product}:{reference}"), filed))
        })?;
        Ok(Self {
            changes,
            issues: filed.into_iter().collect(),
        })
    }

    /// Whether one of them opened a pull request.
    pub(super) fn opened(&self, url: &str) -> bool {
        let url = url.to_lowercase();
        self.changes.iter().any(|(one, _)| *one == url)
    }

    /// Whether a commit is there as one of their pull requests merged: as its host says now, before Althar heard it did.
    pub(super) async fn landed(
        &self,
        host: &dyn CodeHost,
        repository: &Repository,
        sha: &str,
    ) -> Result<bool, ConnectorFailed> {
        let here = format!("{}/", repository.web_url.to_lowercase());
        let theirs = self
            .changes
            .iter()
            .filter(|(url, _)| url.starts_with(&here));
        for number in theirs.take(OWN_MERGES).filter_map(|(_, number)| *number) {
            let change = host.change(repository, Num(number), false).await?;
            let merged = change.merge_commit.flatten();
            let is_there =
                merged.as_deref() == Some(sha) || change.head_sha.as_deref() == Some(sha);
            if change.state == ChangeState::Merged && is_there {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
