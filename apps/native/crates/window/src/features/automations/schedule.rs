//! When an automation runs, as the window works with it (the contract's `automations/schedules.ts` and the schedules' part
//! of the renderer's `automations/words.ts`): at a time, or as something happens to a pull request, the default branch or
//! an issue. A schedule of a kind a newer workspace has, which this window doesn't know, is said as a newer kind, and
//! never sent back.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_contract::{
    AutomationDefinition, AutomationWork, HeardAutomationDefinition, HeardSchedule, Schedule,
};
use althar_words::words;
use jiff::{ToSpan, ZonedDateTime, civil};
use serde_json::{Value, json};

const WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];
const EVERY_DAY: [u8; 7] = [1, 2, 3, 4, 5, 6, 7];

/// What an event happens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    PullRequest,
    Branch,
    Issue,
}

/// Each event, by its name on the wire, under what it happens to, and what it can be narrowed by (the contract's
/// `EVENT_FIELDS`). Labelled needs its label, asked for beside it.
const EVENTS: [(&str, Subject, &[&str]); 16] = {
    use Subject::{Branch, Issue, PullRequest};
    const PULL: &[&str] = &["title", "author", "source", "target"];
    const SAID: &[&str] = &[
        "comment",
        "commenter",
        "title",
        "author",
        "source",
        "target",
    ];
    [
        ("pullRequestOpened", PullRequest, PULL),
        ("reviewRequested", PullRequest, PULL),
        ("pullRequestPushed", PullRequest, PULL),
        (
            "checksFailed",
            PullRequest,
            &["title", "author", "source", "target", "check"],
        ),
        ("pullRequestConflicted", PullRequest, PULL),
        ("pullRequestApproved", PullRequest, PULL),
        ("changesRequested", PullRequest, PULL),
        ("pullRequestCommented", PullRequest, SAID),
        ("mentioned", PullRequest, SAID),
        ("pullRequestMerged", PullRequest, PULL),
        ("pullRequestClosed", PullRequest, PULL),
        ("branchPushed", Branch, &[]),
        ("branchChecksFailed", Branch, &["check"]),
        ("issueOpened", Issue, &["title", "label"]),
        ("issueAssigned", Issue, &["title", "label"]),
        (LABELED, Issue, &["title"]),
    ]
};

const LABELED: &str = "issueLabeled";

/// How a filter compares, and how the label an issue comes to have can be.
pub const FILTER_MATCHES: [&str; 5] = ["contains", "excludes", "is", "isNot", "matches"];
pub const LABEL_MATCHES: [&str; 3] = ["is", "contains", "matches"];

/// How many filters an event takes.
pub const FILTERS_MOST: usize = 10;

/// What narrows an event: a field of what it happens to, how it is compared, and what with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub field: &'static str,
    pub compare: &'static str,
    pub value: String,
}

/// A label, and how it is compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub compare: &'static str,
    pub value: String,
}

/// Whether a pattern reads as one, as the runtime reads it: JavaScript's, in any case.
pub fn reads_as_pattern(value: &str) -> bool {
    regress::Regex::with_flags(value, "i").is_ok()
}

fn known(among: &[&'static str], value: &str) -> Option<&'static str> {
    among.iter().copied().find(|one| *one == value)
}

fn fields_of(event: &str) -> &'static [&'static str] {
    (EVENTS.iter().find(|(one, ..)| *one == event)).map_or(&[], |(_, _, fields)| fields)
}

impl Filter {
    /// One as the card or the wire says it; none by a field or a match this window doesn't know, or that says nothing.
    pub fn read(field: &str, compare: &str, value: &str) -> Option<Filter> {
        let field = (EVENTS.iter()).find_map(|(_, _, fields)| known(fields, field))?;
        let compare = known(&FILTER_MATCHES, compare)?;
        let value = value.to_owned();
        let says = !value.trim().is_empty() && (compare != "matches" || reads_as_pattern(&value));
        says.then_some(Filter {
            field,
            compare,
            value,
        })
    }

    fn json(&self) -> Value {
        json!({ "field": self.field, "match": self.compare, "value": self.value })
    }

    /// In words, inside a sentence: its title contains “fix”.
    fn said(&self) -> String {
        let t = &words().errors.work.schedule;
        let (f, m) = (&t.fields, &t.matches);
        let field = match self.field {
            "author" => f.author,
            "source" => f.source,
            "target" => f.target,
            "check" => f.check,
            "comment" => f.comment,
            "commenter" => f.commenter,
            "label" => f.label,
            _ => f.title,
        };
        let value = self.value.trim();
        let compared = match self.compare {
            "excludes" => m.excludes(value),
            "is" => m.is(value),
            "isNot" => m.is_not(value),
            "matches" => m.matches(value),
            _ => m.contains(value),
        };
        t.filter(field, &compared)
    }
}

/// When it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    /// On the days named, 1 for Monday, at a time on a 24-hour clock: 09:00.
    Week { days: Vec<u8>, at: String },
    /// Every hour, at the minute past.
    Hour { minute: u8 },
    /// As something happens, by the event's name on the wire, where every one of its filters holds.
    On {
        event: &'static str,
        only: Vec<Filter>,
    },
    /// As an issue comes to have a label: the one named, or as it is compared.
    Labelled { label: Label, only: Vec<Filter> },
    /// Of a kind a newer workspace has, or narrowed in a way it does.
    Unknown,
}

fn week(days: &[u8], at: &str) -> When {
    When::Week {
        days: days.to_vec(),
        at: at.to_owned(),
    }
}

/// A schedule a new automation starts on: every weekday at 9:00.
pub fn first_schedule() -> When {
    week(&WEEKDAYS, "09:00")
}

impl From<&HeardSchedule> for When {
    fn from(schedule: &HeardSchedule) -> When {
        When::read(&serde_json::to_value(schedule).unwrap_or_default())
    }
}

impl From<&Schedule> for When {
    fn from(schedule: &Schedule) -> When {
        When::read(&serde_json::to_value(schedule).unwrap_or_default())
    }
}

impl When {
    fn read(json: &Value) -> When {
        let every = json["every"].as_str().unwrap_or_default();
        match every {
            "week" => When::Week {
                days: json["days"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|day| day.as_f64().map(|day| day as u8))
                    .collect(),
                at: json["at"].as_str().unwrap_or_default().to_owned(),
            },
            "hour" => When::Hour {
                minute: json["minute"].as_f64().unwrap_or_default() as u8,
            },
            _ => When::event(every, json).unwrap_or(When::Unknown),
        }
    }

    /// An event this window knows, narrowed only in ways it knows: said without a filter, it would seem to run on more than
    /// it does.
    fn event(every: &str, json: &Value) -> Option<When> {
        let (event, _, fields) = EVENTS.iter().find(|(event, ..)| *event == every)?;
        let mut only = Vec::new();
        for filter in json["only"].as_array().into_iter().flatten() {
            let said = |key: &str| filter[key].as_str().unwrap_or_default();
            let filter = Filter::read(said("field"), said("match"), said("value"))?;
            known(fields, filter.field)?;
            only.push(filter);
        }
        if *event != LABELED {
            return Some(When::On { event, only });
        }
        let label = Label {
            compare: match json["match"].as_str() {
                None => LABEL_MATCHES[0],
                Some(compare) => known(&LABEL_MATCHES, compare)?,
            },
            value: json["label"].as_str()?.to_owned(),
        };
        Some(When::Labelled { label, only })
    }

    /// An event with nothing to narrow it.
    pub fn on(event: &'static str) -> When {
        When::On {
            event,
            only: Vec::new(),
        }
    }

    /// As it is sent; none of a kind this window doesn't know.
    pub fn schedule(&self) -> Option<Schedule> {
        let json = match self {
            When::Week { days, at } => json!({ "every": "week", "days": days, "at": at }),
            When::Hour { minute } => json!({ "every": "hour", "minute": minute }),
            When::On { event, .. } => json!({ "every": event }),
            When::Labelled { label, .. } => match label.compare {
                "is" => json!({ "every": LABELED, "label": label.value }),
                compare => json!({ "every": LABELED, "label": label.value, "match": compare }),
            },
            When::Unknown => return None,
        };
        let mut json = json;
        if !self.only().is_empty() {
            json["only"] = self.only().iter().map(Filter::json).collect();
        }
        serde_json::from_value(json).ok()
    }

    /// The event it runs on, by its name on the wire.
    fn event_name(&self) -> Option<&'static str> {
        match self {
            When::On { event, .. } => Some(event),
            When::Labelled { .. } => Some(LABELED),
            _ => None,
        }
    }

    fn subject(&self) -> Option<Subject> {
        let on = self.event_name()?;
        (EVENTS.iter().find(|(event, ..)| *event == on)).map(|(_, subject, _)| *subject)
    }

    /// What narrows the event it runs on: nothing, for one at a time.
    pub fn only(&self) -> &[Filter] {
        match self {
            When::On { only, .. } | When::Labelled { only, .. } => only,
            _ => &[],
        }
    }

    /// What the event it runs on can be narrowed by.
    pub fn fields(&self) -> &'static [&'static str] {
        self.event_name().map_or(&[], fields_of)
    }

    /// The event narrowed by those of the filters it can be narrowed by, in place of its own; any other as it is.
    pub fn narrowed(mut self, filters: &[Filter]) -> When {
        let fields = self.fields();
        if let When::On { only, .. } | When::Labelled { only, .. } = &mut self {
            *only = (filters.iter())
                .filter(|filter| fields.contains(&filter.field))
                .cloned()
                .collect();
        }
        self
    }

    /// It runs as something happens, not at a time.
    pub fn comes_in(&self) -> bool {
        self.subject().is_some()
    }

    /// What starts it: what an event happens to; none for a time, as one it doesn't know is taken.
    pub fn trigger(&self) -> Option<Subject> {
        self.subject()
    }

    /// Its runs can be reviews: at a time, of each new pull request; as something happens to a pull request, of that one.
    /// On the default branch or an issue, only a task.
    pub fn reviews(&self) -> bool {
        self.subject()
            .is_none_or(|subject| subject == Subject::PullRequest)
    }

    /// A review's choices hold, of which pull requests it reviews and whether again on new pushes: at a time, or as each
    /// opens.
    pub fn scoped(&self) -> bool {
        !self.comes_in() || self.event_name() == Some("pullRequestOpened")
    }

    /// The label an issue comes to have, and how it is compared, on one that runs as one does.
    pub fn label(&self) -> Option<&Label> {
        match self {
            When::Labelled { label, .. } => Some(label),
            _ => None,
        }
    }

    /// One schedule is the other: the same days, in any order, at the same time, the same minute of every hour, or the
    /// same event, with the same label and filters. Two this window doesn't know it can't tell apart, so it takes them as the same.
    pub fn same(&self, other: &When) -> bool {
        match (self, other) {
            (When::Week { days: a, at: x }, When::Week { days: b, at: y }) => {
                x == y && days_of(a) == days_of(b)
            }
            _ => self == other,
        }
    }

    /// The value of the choice it is: a preset's, an event's, or its own time.
    pub fn value(&self) -> &'static str {
        self.event_name().unwrap_or_else(|| {
            (presets().into_iter())
                .find(|choice| choice.when.same(self))
                .map_or("own", |choice| choice.value)
        })
    }

    /// In words: as the menu says a preset (Every night at 2:00), or else as the coordinator says it; one it doesn't
    /// know, as a newer kind.
    pub fn words(&self) -> String {
        (presets().into_iter())
            .find(|choice| choice.when.same(self))
            .map_or_else(|| self.said(), |choice| choice.label.to_owned())
    }

    /// As the coordinator says it (`scheduleWords`).
    fn said(&self) -> String {
        let t = &words().errors.work.schedule;
        match self {
            When::Unknown => words()
                .app
                .projects
                .automation_words
                .unknown_schedule
                .to_owned(),
            When::On { .. } | When::Labelled { .. } => {
                let event = match self {
                    When::On { event, .. } => event_words(event).to_owned(),
                    _ => (self.label())
                        .map(|label| t.issue_labeled(label.value.trim(), label.compare))
                        .unwrap_or_default(),
                };
                let only: Vec<String> = self.only().iter().map(Filter::said).collect();
                match only.is_empty() {
                    true => event,
                    false => t.only(&event, &only.iter().map(String::as_str).collect::<Vec<_>>()),
                }
            }
            When::Hour { minute: 0 } => t.every_hour.to_owned(),
            When::Hour { minute } => t.every_hour_at(&format!("{minute:02}")),
            When::Week { days, at } => {
                // Every day in the small hours is every night.
                let night = days_of(days).len() == 7 && at.as_str() < "06:00";
                let days = if night {
                    t.every_night.to_owned()
                } else {
                    days_words(days)
                };
                t.at(&days, at.strip_prefix('0').unwrap_or(at))
            }
        }
    }

    /// Days and a time to start "Another time…" from: its own, or every weekday at 9:00 for one every hour or on an event.
    pub fn time(&self) -> (Vec<u8>, String) {
        match self {
            When::Week { days, at } => (days.clone(), at.clone()),
            _ => (WEEKDAYS.to_vec(), "09:00".to_owned()),
        }
    }

    /// A schedule from days and a time of the person's own.
    pub fn weekly(days: &[u8], at: &str) -> When {
        let days: Vec<u8> = days
            .iter()
            .copied()
            .filter(|day| (1..=7).contains(day))
            .collect();
        week(&days, at)
    }

    /// On an issue as it comes to have a label: the one named, or as it is compared.
    pub fn labelled(compare: &str, label: &str) -> When {
        When::Labelled {
            label: Label {
                compare: known(&LABEL_MATCHES, compare).unwrap_or(LABEL_MATCHES[0]),
                value: label.trim().to_owned(),
            },
            only: Vec::new(),
        }
    }

    /// The schedule a choice is: a preset's; an event's, narrowed as the one it is on where it can be; or the one it is on.
    pub fn chosen(value: &str, current: &When) -> When {
        if let Some((event, ..)) =
            (EVENTS.iter()).find(|(event, ..)| *event == value && *event != LABELED)
        {
            return When::on(event).narrowed(current.only());
        }
        (presets().into_iter())
            .find(|choice| choice.value == value)
            .map_or_else(|| current.clone(), |choice| choice.when)
    }

    /// The schedule a start begins on: a new automation's time, or the first of its events.
    pub fn first_of(start: &str) -> When {
        (EVENTS.iter())
            .find(|(_, subject, _)| subject.name() == start)
            .map_or_else(first_schedule, |(event, ..)| When::on(event))
    }

    /// What starts it, as When picks it first. One it doesn't know, a time.
    pub fn start(&self) -> &'static str {
        self.subject().map_or(TIME, Subject::name)
    }

    /// When it comes next after `now`, in this computer's zone, as the window works it out where the runtime hasn't said:
    /// for a card not turned on yet. The runtime staggers a run a few minutes after it; this is the time its rule says.
    pub fn next(&self, now: &ZonedDateTime) -> Option<ZonedDateTime> {
        match self {
            When::Hour { minute } => {
                let at = now
                    .with()
                    .minute(i8::try_from(*minute).ok()?)
                    .second(0)
                    .subsec_nanosecond(0)
                    .build()
                    .ok()?;
                if at > *now {
                    Some(at)
                } else {
                    at.checked_add(1.hour()).ok()
                }
            }
            When::Week { days, at } => {
                let (hours, minutes) = at.split_once(':')?;
                let time = civil::time(hours.parse().ok()?, minutes.parse().ok()?, 0, 0);
                for ahead in 0..=7 {
                    let day = now.date().checked_add(ahead.days()).ok()?;
                    let at = day
                        .to_datetime(time)
                        .to_zoned_datetime(now.time_zone().clone())
                        .ok()?;
                    let iso = day.weekday().to_monday_one_offset() as u8;
                    if at > *now && days.contains(&iso) {
                        return Some(at);
                    }
                }
                Some(now.clone())
            }
            _ => None,
        }
    }
}

/// The days in order, each once.
fn days_of(days: &[u8]) -> Vec<u8> {
    let mut days = days.to_vec();
    days.sort_unstable();
    days.dedup();
    days
}

/// The days in a few words: every day, every weekday, every Friday, Monday and Thursday.
fn days_words(days: &[u8]) -> String {
    let t = &words().errors.work.schedule;
    let days = days_of(days);
    match days.as_slice() {
        [_, _, _, _, _, _, _] => t.every_day.to_owned(),
        [1, 2, 3, 4, 5] => t.every_weekday.to_owned(),
        [6, 7] => t.every_weekend.to_owned(),
        _ => {
            let names = [
                t.days._1, t.days._2, t.days._3, t.days._4, t.days._5, t.days._6, t.days._7,
            ];
            let said: Vec<&str> = days
                .iter()
                .filter_map(|day| names.get(usize::from(*day).checked_sub(1)?).copied())
                .collect();
            t.every(&said)
        }
    }
}

fn event_words(event: &str) -> &'static str {
    let t = &words().errors.work.schedule.on;
    match event {
        "reviewRequested" => t.review_requested,
        "pullRequestPushed" => t.pull_request_pushed,
        "checksFailed" => t.checks_failed,
        "pullRequestConflicted" => t.pull_request_conflicted,
        "pullRequestApproved" => t.pull_request_approved,
        "changesRequested" => t.changes_requested,
        "pullRequestCommented" => t.pull_request_commented,
        "mentioned" => t.mentioned,
        "pullRequestMerged" => t.pull_request_merged,
        "pullRequestClosed" => t.pull_request_closed,
        "branchPushed" => t.branch_pushed,
        "branchChecksFailed" => t.branch_checks_failed,
        "issueOpened" => t.issue_opened,
        "issueAssigned" => t.issue_assigned,
        _ => t.pull_request_opened,
    }
}

/// What starts one on a schedule, among the starts.
pub const TIME: &str = "time";

impl Subject {
    /// Its name, as a start.
    fn name(self) -> &'static str {
        match self {
            Subject::PullRequest => "pullRequest",
            Subject::Branch => "branch",
            Subject::Issue => "issue",
        }
    }
}

/// A time When offers by name.
struct Preset {
    value: &'static str,
    label: &'static str,
    when: When,
}

fn presets() -> [Preset; 6] {
    let t = &words().app.projects.automation_words.presets;
    let preset = |value, label, when| Preset { value, label, when };
    [
        preset("weekdays", t.weekdays, first_schedule()),
        preset("daily", t.daily, week(&EVERY_DAY, "09:00")),
        preset("monday", t.monday, week(&[1], "09:00")),
        preset("friday", t.friday, week(&[5], "16:00")),
        preset("nightly", t.nightly, week(&EVERY_DAY, "02:00")),
        preset("hourly", t.hourly, When::Hour { minute: 0 }),
    ]
}

/// A choice as the card's menu offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub value: &'static str,
    pub label: String,
    /// It asks for a label beside it.
    pub asks: bool,
}

/// What can start one, with its choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub value: &'static str,
    pub label: &'static str,
    pub choices: Vec<Offered>,
    pub timed: bool,
}

/// What each start was on when the person picked another, to go back to: kept with the card, as long as it is open.
pub type Left = Rc<RefCell<HashMap<&'static str, (When, AutomationWork)>>>;

/// What can start it, each with its choices: the times, with the one it is on where it is none of them; and each event,
/// under what it happens to.
pub fn when_starts(when: &When) -> Vec<Start> {
    let t = &words().app.projects.automation_words;
    let events = |subject: Subject, label| Start {
        value: subject.name(),
        label,
        choices: (EVENTS.iter())
            .filter(|(_, one, _)| *one == subject)
            .map(|(event, ..)| Offered {
                value: event,
                label: happens(event).to_owned(),
                asks: *event == LABELED,
            })
            .collect(),
        timed: false,
    };
    let mut times: Vec<Offered> = (presets().into_iter())
        .map(|one| Offered {
            value: one.value,
            label: one.label.to_owned(),
            asks: false,
        })
        .collect();
    if when.value() == "own" {
        times.push(Offered {
            value: "own",
            label: when.words(),
            asks: false,
        });
    }
    vec![
        Start {
            value: TIME,
            label: t.starts.time,
            choices: times,
            timed: true,
        },
        events(Subject::PullRequest, t.starts.pull_request),
        events(Subject::Branch, t.starts.branch),
        events(Subject::Issue, t.starts.issue),
    ]
}

/// What happens to it, read after what it happens to: A pull request · opens.
fn happens(event: &str) -> &'static str {
    let t = &words().app.projects.automation_words.events;
    match event {
        "reviewRequested" => t.review_requested,
        "pullRequestPushed" => t.pull_request_pushed,
        "checksFailed" => t.checks_failed,
        "pullRequestConflicted" => t.pull_request_conflicted,
        "pullRequestApproved" => t.pull_request_approved,
        "changesRequested" => t.changes_requested,
        "pullRequestCommented" => t.pull_request_commented,
        "mentioned" => t.mentioned,
        "pullRequestMerged" => t.pull_request_merged,
        "pullRequestClosed" => t.pull_request_closed,
        "branchPushed" => t.branch_pushed,
        "branchChecksFailed" => t.branch_checks_failed,
        "issueOpened" => t.issue_opened,
        "issueAssigned" => t.issue_assigned,
        LABELED => t.issue_labeled,
        _ => t.pull_request_opened,
    }
}

/// What a filter's field is called, in its menu.
pub fn field_name(field: &str) -> &'static str {
    let t = &words().app.projects.automation_words.fields;
    match field {
        "author" => t.author,
        "source" => t.source,
        "target" => t.target,
        "check" => t.check,
        "comment" => t.comment,
        "commenter" => t.commenter,
        "label" => t.label,
        _ => t.title,
    }
}

/// How something is compared, in its menu.
pub fn match_name(compare: &str) -> &'static str {
    let t = &words().app.projects.automation_words.matches;
    match compare {
        "excludes" => t.excludes,
        "is" => t.is,
        "isNot" => t.is_not,
        "matches" => t.matches,
        _ => t.contains,
    }
}

/// A definition as the window sends it back, whole: none on a schedule it doesn't know, which a change would put another
/// in place of.
pub fn known_definition(definition: &HeardAutomationDefinition) -> Option<AutomationDefinition> {
    Some(AutomationDefinition {
        allow_everything: definition.allow_everything,
        late: definition.late,
        lead: definition.lead.clone(),
        minutes: definition.minutes,
        name: definition.name.clone(),
        prompt: definition.prompt.clone(),
        schedule: When::from(&definition.schedule).schedule()?,
        work: definition.work.clone(),
        zone: definition.zone.clone(),
        extra: definition.extra.clone(),
    })
}

/// A definition as it is read: what the window shows of one it sends.
pub fn heard(definition: &AutomationDefinition) -> Option<HeardAutomationDefinition> {
    serde_json::from_value(serde_json::to_value(definition).ok()?).ok()
}
