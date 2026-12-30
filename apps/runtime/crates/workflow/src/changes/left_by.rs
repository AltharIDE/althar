//! Whether a pull request's branch is where Althar left it (`leftByAlthar`, packages/runtime/src/workflow/conflicts/
//! branchUpdates.ts): its last push, or a merge one of its own updates made from there on the host, one after another.

use std::collections::HashSet;

use althar_connectors::model::ChangeRequest;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError};

use super::heard::{Heard, hear};
use super::reaching::Pushing;
use super::turns::Listening;
use crate::failed::Failed;

/// An update Althar made of a pull request's branch, and what it made, where that was read back.
struct Update {
    id: String,
    from: String,
    base: Option<String>,
    head: Option<String>,
    read_back: bool,
    made: Option<String>,
}

fn updates_of(connection: &Connection, link_id: &str) -> Result<Vec<Update>, ReadError> {
    rows(
        connection,
        "SELECT json_extract(u.payload, '$.id'), json_extract(u.payload, '$.from'), json_extract(u.payload, '$.base'),
              json_extract(u.payload, '$.head'), r.id IS NOT NULL, json_extract(r.payload, '$.made')
            FROM observations u
            LEFT JOIN observations r ON r.subject_type = 'external_link' AND r.subject_id = u.subject_id AND r.kind = 'branch_update_read'
              AND json_extract(r.payload, '$.update') = json_extract(u.payload, '$.id')
            WHERE u.subject_type = 'external_link' AND u.subject_id = ?1 AND u.kind = 'branch_updated'
            ORDER BY u.observed_at, u.rowid",
        [link_id],
        |row| {
            Ok(Update {
                id: row.get(0)?,
                from: row.get(1)?,
                base: row.get(2)?,
                head: row.get(3)?,
                read_back: row.get(4)?,
                made: row.get(5)?,
            })
        },
    )
}

impl Listening {
    /// Whether the branch of a pull request, at `there` on its host, is where Althar left it; `now`, as its host has it. An update not read back yet is
    /// read once and kept: the head it made is the head its host said, else the head the next update started from, else
    /// `there`; where the host can tell, it is Althar's only where it is the merge of its base into the head it started from.
    pub(super) async fn left_by_althar(
        &self,
        of: &Pushing,
        now: &ChangeRequest,
        there: &str,
    ) -> Result<bool, Failed> {
        let Some(sent) = &of.sent else {
            return Ok(false);
        };
        if there == sent {
            return Ok(true);
        }
        let link = of.on.link.id.clone();
        let updates = self.read(move |connection| updates_of(connection, &link));
        let updates = updates.await?;
        let mut ours = HashSet::from([sent.clone()]);
        for (at, update) in updates.iter().enumerate() {
            if ours.contains(there) {
                return Ok(true);
            }
            if !ours.contains(&update.from) {
                continue;
            }
            if update.read_back {
                ours.extend(update.made.clone());
                continue;
            }
            let next = updates.get(at + 1).map(|next| next.from.as_str());
            let candidate = update.head.as_deref().or(next).unwrap_or(there);
            // Still where it was asked from: it hasn't landed yet, and is read once it has.
            if ours.contains(candidate) {
                continue;
            }
            // Not answered now: asked again on the next look.
            let Some(made) = made_by_update(of, now, update, candidate).await else {
                continue;
            };
            let (link, system) = (of.on.link.clone(), self.instance.system_id.clone());
            let read = Heard::new(
                "branch_update_read",
                format!("read:{}", update.id),
                fields! { "update" => update.id.as_str(), "made" => made.clone() },
            );
            let keeping = move |writing: &Writing<'_>| hear(writing, &system, &link, &read, None);
            self.ledger.write::<_, ActError>(None, keeping).await?;
            ours.extend(made);
        }
        Ok(ours.contains(there))
    }
}

/// The head an update of Althar's made, or that it made none there; nothing where its host didn't answer. One its host can't
/// tell of is as it said when it was asked.
async fn made_by_update(
    of: &Pushing,
    now: &ChangeRequest,
    update: &Update,
    candidate: &str,
) -> Option<Option<String>> {
    let host = of.on.host.as_ref();
    let change = ChangeRequest {
        head_sha: Some(candidate.to_owned()),
        ..now.clone()
    };
    let (from, base) = (&update.from, update.base.as_deref());
    match host.made_from(&of.on.repository, &change, from, base) {
        None => Some(update.head.clone()),
        Some(asked) => asked.await.ok().map(|is| is.then(|| candidate.to_owned())),
    }
}
