//! What an automation is, everything a change to it changes, as the store and its cards keep it: its schema's fields in their
//! order, and no other (`AutomationDefinition`, packages/contracts/src/automations; `partsOf`, packages/runtime/src/
//! workspace/tasks/automated.ts).

use althar_kit::time::TimedSchedule;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_read::automations::{definition, in_line};
use serde_json::Value;

use super::events::{Event, Every};

/// How long a run may work, where its automation can't be read.
pub(super) const MINUTES: f64 = 45.0;

/// What each part of a definition is, in a sentence that says it changed (`PARTS`).
const PARTS: [(&str, &str); 9] = [
    ("name", "its name"),
    ("prompt", "what each run is asked"),
    ("schedule", "when it runs"),
    ("zone", "its time zone"),
    ("lead", "its lead"),
    ("work", "what each run ends in"),
    ("allowEverything", "what it may do without asking"),
    ("minutes", "how long a run may work"),
    ("late", "what a missed time does"),
];

/// An automation's definition, which keeps every rule of its schema.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition(Json);

impl Definition {
    /// As it is given; none where it breaks a rule of its schema.
    pub fn of(given: &Value) -> Option<Self> {
        definition(given.clone())?;
        let mut whole = picked(given, &["name", "prompt"]);
        whole.push(("schedule".to_owned(), schedule(&given["schedule"])));
        whole.extend(picked(given, &["zone"]));
        whole.push(("lead".to_owned(), step(&given["lead"])));
        whole.push(("work".to_owned(), work(&given["work"])));
        whole.extend(picked(given, &["allowEverything", "minutes", "late"]));
        Some(Self(Json::Fields(whole)))
    }

    /// One a card kept.
    pub(super) fn kept(kept: &Json) -> Option<Self> {
        serde_json::from_str(&kept.text())
            .ok()
            .and_then(|given| Self::of(&given))
    }

    /// One the store keeps, from its columns.
    pub(super) fn stored(name: &str, prompt: &str, parts: &str) -> Option<Self> {
        let mut whole: Value = serde_json::from_str(parts).ok()?;
        let fields = whole.as_object_mut()?;
        fields.insert("name".to_owned(), name.into());
        fields.insert("prompt".to_owned(), prompt.into());
        Self::of(&whole)
    }

    /// Whole, as a card keeps it.
    pub fn json(&self) -> &Json {
        &self.0
    }

    fn text(&self, name: &str) -> &str {
        self.0.text_of(name).unwrap_or_default()
    }

    pub fn name(&self) -> &str {
        self.text("name")
    }

    pub(super) fn prompt(&self) -> &str {
        self.text("prompt")
    }

    /// All of it but its name and its prompt, which are columns.
    pub fn parts(&self) -> String {
        let mut parts = self.0.clone();
        parts.remove("name");
        parts.remove("prompt");
        parts.text()
    }

    fn every(&self) -> &str {
        let schedule = self.0.get("schedule");
        schedule
            .and_then(|schedule| schedule.text_of("every"))
            .unwrap_or_default()
    }

    /// Whether it runs at a time, rather than as something happens.
    pub(super) fn is_timed(&self) -> bool {
        matches!(self.every(), "week" | "hour")
    }

    /// Its times, where it runs at one.
    pub(super) fn timed(&self) -> Option<TimedSchedule> {
        let schedule = self.0.get("schedule").filter(|_| self.is_timed())?;
        serde_json::from_str(&schedule.text()).ok()
    }

    /// What it runs on, where that is something that happens.
    pub(super) fn event(&self) -> Option<Event> {
        let schedule = self.0.get("schedule").filter(|_| !self.is_timed())?;
        Event::of(&serde_json::from_str(&schedule.text()).ok()?)
    }

    /// Whether it runs on an event through what its looks sight, rather than listing pull requests to review as they open.
    pub(super) fn hears(&self) -> bool {
        !self.is_timed() && (self.every() != "pullRequestOpened" || self.is_task())
    }

    fn work(&self) -> Option<&Json> {
        self.0.get("work")
    }

    /// Whether each run is a task from its prompt, rather than reviews of pull requests.
    pub(super) fn is_task(&self) -> bool {
        self.work().and_then(|work| work.text_of("kind")) == Some("task")
    }

    fn says(&self, name: &str) -> bool {
        self.work().and_then(|work| work.get(name)) == Some(&Json::Bool(true))
    }

    /// Whether its reviews are those alone that ask for the person's.
    pub(super) fn is_review_requested(&self) -> bool {
        self.says("reviewRequested")
    }

    /// Whether it reviews what is pushed to those it reviewed, too.
    pub(super) fn reviews_pushes(&self) -> bool {
        self.says("newPushes")
    }

    /// Who does each run's work.
    pub(super) fn lead(&self) -> Step {
        Step::of(self.0.get("lead").unwrap_or(&Json::Null))
    }

    /// Who reviews it; none where nobody does.
    pub(super) fn review(&self) -> Option<Step> {
        let review = self.work()?.get("review")?;
        (*review != Json::Null).then(|| Step::of(review))
    }

    /// What each run ends in: none where nothing of it leaves this computer.
    pub(super) fn end(&self) -> Option<&str> {
        self.work()?.text_of("end")
    }

    pub(super) fn allows_everything(&self) -> bool {
        self.0.get("allowEverything") == Some(&Json::Bool(true))
    }

    /// Whether a time it missed, as the computer slept, is let go rather than run once it can.
    pub(super) fn skips_late(&self) -> bool {
        self.0.text_of("late") == Some("skip")
    }

    /// How long a run may work.
    pub(super) fn minutes(&self) -> f64 {
        match self.0.get("minutes") {
            Some(Json::Number(minutes)) => *minutes,
            _ => MINUTES,
        }
    }

    /// The same with others at its work, as a run goes to another plan.
    pub(super) fn on(&self, lead: &Step, review: Option<&Step>) -> Self {
        let mut one = self.0.clone();
        if let Some(kept) = one.get_mut("lead") {
            *kept = lead.json();
        }
        let reviews = one.get_mut("work").and_then(|work| work.get_mut("review"));
        if let (Some(kept), Some(review)) = (reviews, review) {
            *kept = review.json();
        }
        Self(one)
    }

    /// Whether a run of it can be a review, where it is to be one: a time finds pull requests, and an event gives it one only
    /// where it happens to one.
    pub(super) fn fits(&self) -> bool {
        let work = self.0.get("work").and_then(|work| work.text_of("kind"));
        work != Some("review")
            || self.is_timed()
            || Every::of(self.every()).is_some_and(Every::is_of_pull_request)
    }

    /// Whether this reaches further than `before`, so it needs the person to turn it on again: anything but a shorter time.
    pub fn widens(&self, before: &Self) -> bool {
        let minutes = |of: &Self| match of.0.get("minutes") {
            Some(Json::Number(minutes)) => *minutes,
            _ => f64::INFINITY,
        };
        let rest = |of: &Self| {
            let mut rest = of.0.clone();
            rest.remove("minutes");
            rest
        };
        // One whose time can't be told is one that may work longer.
        let is_shorter = minutes(self) <= minutes(before) && minutes(self).is_finite();
        !is_shorter || rest(self) != rest(before)
    }

    /// What differs from `other`, each part in words.
    pub(super) fn differing(&self, other: &Self) -> Vec<String> {
        let differs = |(part, _): &&(&str, &str)| self.0.get(part) != other.0.get(part);
        let parts = PARTS.iter().filter(differs);
        parts.map(|(_, words)| (*words).to_owned()).collect()
    }

    /// Whether it runs at another time, or listens for something else, than `before`: what came before that doesn't run it.
    pub(super) fn starts_anew(&self, before: Option<&Self>) -> bool {
        before.and_then(|before| before.0.get("schedule")) != self.0.get("schedule")
    }

    /// When it runs, inside a sentence: every weekday at 9:00.
    pub fn schedule_in_line(&self) -> String {
        let schedule = self.0.get("schedule").map(Json::text);
        let schedule = schedule.and_then(|text| serde_json::from_str(&text).ok());
        in_line(&schedule.unwrap_or_default())
    }
}

/// Those of an object's fields it has, in the order named.
fn picked(given: &Value, names: &[&str]) -> Vec<(String, Json)> {
    let has = |name: &&str| {
        let value = given.get(*name)?.clone();
        Some(((*name).to_owned(), value.into()))
    };
    names.iter().filter_map(has).collect()
}

fn schedule(given: &Value) -> Json {
    let mut fields = match given["every"].as_str() {
        Some("week") => return Json::Fields(picked(given, &["every", "days", "at"])),
        Some("hour") => return Json::Fields(picked(given, &["every", "minute"])),
        Some("issueLabeled") => picked(given, &["every", "label", "match"]),
        _ => picked(given, &["every"]),
    };
    if let Some(only) = given.get("only").and_then(Value::as_array) {
        let filter = |one| Json::Fields(picked(one, &["field", "match", "value"]));
        fields.push((
            "only".to_owned(),
            Json::List(only.iter().map(filter).collect()),
        ));
    }
    Json::Fields(fields)
}

/// Who does a run's work, or reviews it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Step {
    pub(super) agent_id: String,
    pub(super) model: Option<String>,
    pub(super) effort: Option<String>,
}

impl Step {
    fn of(kept: &Json) -> Self {
        let said = |name| kept.text_of(name).map(str::to_owned);
        Self {
            agent_id: said("agentId").unwrap_or_default(),
            model: said("model"),
            effort: said("effort"),
        }
    }

    fn json(&self) -> Json {
        fields! {
            "agentId" => self.agent_id.as_str(),
            "model" => self.model.clone(),
            "effort" => self.effort.clone(),
        }
    }
}

/// Who does a run's work, as a definition keeps it.
fn step(given: &Value) -> Json {
    Json::Fields(picked(given, &["agentId", "model", "effort"]))
}

fn work(given: &Value) -> Json {
    if given["kind"] == "review" {
        return Json::Fields(picked(given, &["kind", "reviewRequested", "newPushes"]));
    }
    let mut fields = picked(given, &["kind"]);
    let review = &given["review"];
    let review = if review.is_null() {
        Json::Null
    } else {
        step(review)
    };
    fields.push(("review".to_owned(), review));
    fields.extend(picked(given, &["end"]));
    Json::Fields(fields)
}
