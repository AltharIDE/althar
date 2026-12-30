//! What a stuck step's call says (`StuckInfo`, packages/runtime/src/workflow/runs/runRecords.ts): the step, why, what went
//! wrong in words, who was on it, its round and the findings still open; and more where its why has more to say. It is kept
//! as it is read, its fields in the order they were given, as the call's payload and a step that waits both hold it.

use althar_record::fields;
use althar_record::json::Json;

use super::carrying::Picked;

/// A step of a run, by its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    Implement,
    Review,
    Settle,
    Publish,
}

impl StepKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Implement => "implement",
            Self::Review => "review",
            Self::Settle => "settle",
            Self::Publish => "publish",
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        [Self::Implement, Self::Review, Self::Settle, Self::Publish]
            .into_iter()
            .find(|step| step.as_str() == word)
    }

    /// Whether the task's lead is on it, in its own thread; a review has one of its own.
    pub fn is_the_leads(self) -> bool {
        !matches!(self, Self::Review)
    }
}

/// Why a step needs the person, or waits for one of another task that does.
#[derive(Clone, Debug, PartialEq)]
pub struct StuckInfo(Json);

/// Which step it is, at which of its rounds, and who was on it.
#[derive(Clone, Copy, Debug)]
pub struct On<'a> {
    pub step: StepKind,
    pub round: i64,
    pub agent_id: Option<&'a str>,
}

impl StuckInfo {
    pub fn new(on: On<'_>, why: &str, detail: Option<&str>) -> Self {
        Self(fields! {
            "step" => on.step.as_str(),
            "why" => why,
            "detail" => detail.filter(|detail| !detail.is_empty()),
            "agentId" => on.agent_id,
            "round" => on.round,
            "open" => 0,
        })
    }

    /// As it was kept.
    pub fn read(kept: Json) -> Self {
        Self(kept)
    }

    /// With a field more, or another value for one it has, where it stands.
    pub fn with(mut self, name: &str, value: impl Into<Json>) -> Self {
        self.0.set_before(name, value, &[]);
        self
    }

    /// The same, where there is a value.
    pub fn with_some(self, name: &str, value: Option<impl Into<Json>>) -> Self {
        match value {
            None => self,
            Some(value) => self.with(name, value),
        }
    }

    /// With a field it hasn't yet, where there is a value, before the one named.
    pub fn with_before(mut self, name: &str, value: Option<String>, before: &str) -> Self {
        if let Some(value) = value {
            self.0.set_before(name, value, &[before]);
        }
        self
    }

    pub fn json(&self) -> &Json {
        &self.0
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.get(name).is_some()
    }

    /// The lead's work, where it names no step this knows.
    pub fn step(&self) -> StepKind {
        let step = self.0.text_of("step").and_then(StepKind::of);
        step.unwrap_or(StepKind::Implement)
    }

    pub fn why(&self) -> &str {
        self.0.text_of("why").unwrap_or_default()
    }

    pub fn detail(&self) -> Option<&str> {
        self.0.text_of("detail")
    }

    /// Whether its lead waits only for its aside to be made a task, which answers it.
    pub fn is_to_be_task(&self) -> bool {
        self.0.get("toBeTask") == Some(&Json::Bool(true))
    }

    pub fn agent_id(&self) -> Option<&str> {
        self.0.text_of("agentId")
    }

    pub fn model(&self) -> Option<&str> {
        self.0.text_of("model")
    }

    pub fn effort(&self) -> Option<&str> {
        self.0.text_of("effort")
    }

    /// What a usage limit's says: whose account, when it resets where that is known, and who could take the step over.
    pub fn limit(&self) -> Option<&Json> {
        self.0.get("limit")
    }

    #[expect(dead_code, reason = "for a review carried on, with the reviews")]
    pub fn round(&self) -> i64 {
        match self.0.get("round") {
            Some(Json::Number(round)) => *round as i64,
            _ => 0,
        }
    }

    /// Who was picked for it, and on what, where that agent couldn't start: tried again, it starts on the same.
    pub fn picked(&self) -> Option<Picked> {
        let picked = self.0.get("picked")?;
        let text = |name: &str| picked.text_of(name).map(str::to_owned);
        Some(Picked {
            agent_id: text("agentId")?,
            account_id: text("accountId"),
            model: text("model"),
            effort: text("effort"),
        })
    }

    /// Without the account picked before, its agent picked still.
    pub fn without_account(mut self) -> Self {
        if let Some(mut picked) = self.0.get("picked").cloned() {
            picked.remove("accountId");
            self.0.set_before("picked", picked, &[]);
        }
        self
    }

    /// The step alone, without who was on it and what stopped them.
    pub fn without_who(&self) -> Self {
        let of = |name: &str| self.0.get(name).cloned();
        Self(fields! { "step" if of("step"), "round" if of("round"), "open" if of("open") })
    }

    /// What its call says a cause on this computer is known by, and the path in the way.
    pub fn cause(&self) -> Option<(&str, Option<&str>)> {
        let cause = self.0.get("cause")?;
        Some((cause.text_of("key")?, cause.text_of("path")))
    }
}
