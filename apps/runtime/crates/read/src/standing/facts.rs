//! What a card is worked out from: the store as one read sees it, the time, what git answered, and whether git is asked at
//! all. A card shown before anything of it was looked at says what the record says alone.

use std::cell::Cell;

use althar_kit::js::date_parse;
use althar_rt_place::workers::back::NotBack;
use althar_rt_store::reads::first;
use althar_rt_store::{Instance, ReadError};
use rusqlite::Connection;
use serde_json::Value;

use super::asked::Asked;
use super::line::minding::Minding;
use super::looked_for::LookedFor;
use crate::json::parse;
use crate::{Reading, TakesPictures};

pub struct Facts<'a> {
    pub connection: &'a Connection,
    pub instance: &'a Instance,
    /// Who is at work here.
    pub minding: &'a Minding,
    /// What looking for conflicts found that the record doesn't say.
    pub looked_for: &'a LookedFor,
    pub takes_pictures: TakesPictures,
    /// Which tasks' work on their workers didn't come back.
    pub not_back: &'a NotBack,
    pub now: i64,
    pub asked: &'a Asked,
    /// Whether git says its part (`WorktreeDetails`).
    pub details: bool,
    /// When what was worked out so far would first come out otherwise as time passes alone.
    until: Cell<Option<i64>>,
}

impl<'a> Facts<'a> {
    pub fn new(
        connection: &'a Connection,
        reading: &'a Reading,
        now: i64,
        asked: &'a Asked,
        details: bool,
    ) -> Self {
        Self {
            connection,
            instance: &reading.instance,
            minding: &reading.minding,
            looked_for: &reading.looked_for,
            takes_pictures: reading.takes_pictures,
            not_back: &reading.not_back,
            now,
            asked,
            details,
            until: Cell::new(None),
        }
    }

    /// Whether less than `within` milliseconds went by since a time on record; never where there is none.
    pub fn is_within(&self, since: Option<&str>, within: i64) -> bool {
        let Some(ends) = since.and_then(date_parse).map(|since| since + within) else {
            return false;
        };
        self.is_before(ends)
    }

    /// Whether a time is still to come.
    pub fn is_before(&self, ends: i64) -> bool {
        let still = self.now < ends;
        if still && self.until.get().is_none_or(|until| ends < until) {
            self.until.set(Some(ends));
        }
        still
    }

    /// When this is to be worked out again though nothing moves; none where time changes nothing of it.
    pub fn until(&self) -> Option<i64> {
        self.until.get()
    }

    /// A project's rules as its latest revision has them: what none says stands at its default.
    pub fn rules(&self, project_id: &str) -> Result<Value, ReadError> {
        let rules: Option<String> = first(
            self.connection,
            "SELECT rules FROM policies WHERE project_id = ?1 ORDER BY revision DESC LIMIT 1",
            [project_id],
            |row| row.get(0),
        )?;
        Ok(rules.map_or(Value::Null, |rules| parse(&rules)))
    }
}

/// Whether a rule of a project's is on, one that is unless the person turned it off.
pub fn unless_off(rules: &Value, rule: &str) -> bool {
    rules.get(rule) != Some(&Value::Bool(false))
}
