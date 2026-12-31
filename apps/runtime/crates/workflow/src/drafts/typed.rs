//! Which words of a draft the person typed themselves (packages/runtime/src/store/records/typedWords.ts). What an agent wrote
//! is cleaned as it goes outside, and the person's own words go as they wrote them, so each change of a draft says in its fact
//! which of its parts are the person's by then: its latest change has them all. A draft drafted again is its agent's, and one
//! changed before facts said so is cleaned.

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use serde::Deserialize;

#[derive(Default, Deserialize)]
struct Said {
    #[serde(default)]
    typed: Vec<String>,
}

/// The parts of a draft that are the person's own, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Typed(Vec<String>);

impl Typed {
    pub fn of(
        connection: &Connection,
        aggregate: AggregateType,
        draft_id: &str,
    ) -> Result<Self, ReadError> {
        let last: Option<String> = first(
            connection,
            "SELECT payload FROM record_events WHERE aggregate_type = ?1 AND aggregate_id = ?2
              AND type IN ('review_draft.changed', 'review_draft.redrafted', 'issue_draft.changed')
              ORDER BY sequence DESC LIMIT 1",
            [aggregate.as_str(), draft_id],
            |row| row.get(0),
        )?;
        let said = last.and_then(|last| serde_json::from_str::<Said>(&last).ok());
        Ok(Self(said.unwrap_or_default().typed))
    }

    pub fn has(&self, part: &str) -> bool {
        self.0.iter().any(|one| one == part)
    }

    /// With each part whose words a change made others.
    pub fn and<'a>(mut self, changed: impl IntoIterator<Item = (&'a str, bool)>) -> Self {
        for (part, _) in changed.into_iter().filter(|(_, changed)| *changed) {
            if !self.has(part) {
                self.0.push(part.to_owned());
            }
        }
        self
    }

    /// What a change of a draft says of them; nothing where there are none.
    pub fn said(self) -> Option<Json> {
        (!self.0.is_empty()).then(|| Json::from(self.0))
    }
}
