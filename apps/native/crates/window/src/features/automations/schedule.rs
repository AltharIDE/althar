//! When an automation runs, as the window works with it (the contract's `automations/schedules.ts` and the schedules' part
//! of the renderer's `automations/words.ts`): at a time, or as something happens to a pull request, the default branch or
//! an issue. A schedule of a kind a newer workspace has, which this window doesn't know, is said as a newer kind, and
//! never sent back.

use althar_contract::{AutomationDefinition, HeardAutomationDefinition, HeardSchedule, Schedule};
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

/// Each event the When menu offers, by its name on the wire, under what it happens to. Labelled needs its label, asked
/// for apart.
const EVENTS: [(&str, Subject); 15] = [
    ("pullRequestOpened", Subject::PullRequest),
    ("reviewRequested", Subject::PullRequest),
    ("pullRequestPushed", Subject::PullRequest),
    ("checksFailed", Subject::PullRequest),
    ("pullRequestConflicted", Subject::PullRequest),
    ("pullRequestApproved", Subject::PullRequest),
    ("changesRequested", Subject::PullRequest),
    ("pullRequestCommented", Subject::PullRequest),
    ("mentioned", Subject::PullRequest),
    ("pullRequestMerged", Subject::PullRequest),
    ("pullRequestClosed", Subject::PullRequest),
    ("branchPushed", Subject::Branch),
    ("branchChecksFailed", Subject::Branch),
    ("issueOpened", Subject::Issue),
    ("issueAssigned", Subject::Issue),
];

const LABELED: &str = "issueLabeled";
/// The When menu's choice that asks for an issue's label before it is a schedule.
pub const LABELLED: &str = "labelled";

/// When it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    /// On the days named, 1 for Monday, at a time on a 24-hour clock: 09:00.
    Week { days: Vec<u8>, at: String },
    /// Every hour, at the minute past.
    Hour { minute: u8 },
    /// As something happens, by the event's name on the wire.
    On(&'static str),
    /// As an issue comes to have the label named.
    Labelled(String),
    /// Of a kind a newer workspace has.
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
            LABELED => When::Labelled(json["label"].as_str().unwrap_or_default().to_owned()),
            _ => EVENTS
                .iter()
                .find(|(event, _)| *event == every)
                .map_or(When::Unknown, |(event, _)| When::On(event)),
        }
    }

    /// As it is sent; none of a kind this window doesn't know.
    pub fn schedule(&self) -> Option<Schedule> {
        let json = match self {
            When::Week { days, at } => json!({ "every": "week", "days": days, "at": at }),
            When::Hour { minute } => json!({ "every": "hour", "minute": minute }),
            When::On(event) => json!({ "every": event }),
            When::Labelled(label) => json!({ "every": LABELED, "label": label }),
            When::Unknown => return None,
        };
        serde_json::from_value(json).ok()
    }

    fn subject(&self) -> Option<Subject> {
        match self {
            When::On(event) => EVENTS
                .iter()
                .find(|(one, _)| one == event)
                .map(|(_, subject)| *subject),
            When::Labelled(_) => Some(Subject::Issue),
            _ => None,
        }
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
        !self.comes_in() || *self == When::On("pullRequestOpened")
    }

    /// The label an issue comes to have, on one that runs as one does.
    pub fn label(&self) -> &str {
        match self {
            When::Labelled(label) => label,
            _ => "",
        }
    }

    /// One schedule is the other: the same days, in any order, at the same time, the same minute of every hour, or the
    /// same event, with the same label. Two this window doesn't know it can't tell apart, so it takes them as the same.
    pub fn same(&self, other: &When) -> bool {
        match (self, other) {
            (When::Week { days: a, at: x }, When::Week { days: b, at: y }) => {
                x == y && days_of(a) == days_of(b)
            }
            _ => self == other,
        }
    }

    /// The value of the menu's choice it is: a preset's or an event's, labelled, or its own.
    pub fn value(&self) -> &'static str {
        if matches!(self, When::Labelled(_)) {
            return LABELED;
        }
        choices()
            .into_iter()
            .find(|choice| choice.when.same(self))
            .map_or("own", |choice| choice.value)
    }

    /// In words: as the menu says a preset (Every night at 2:00), or else as the coordinator says it; one it doesn't
    /// know, as a newer kind.
    pub fn words(&self) -> String {
        choices()
            .into_iter()
            .find(|choice| choice.when.same(self))
            .map_or_else(|| self.said(), |choice| choice.label)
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
            When::Labelled(label) => t.issue_labeled(label.trim()),
            When::On(event) => event_words(event).to_owned(),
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

    /// On an issue as it comes to have the label named.
    pub fn labelled(label: &str) -> When {
        When::Labelled(label.trim().to_owned())
    }

    /// The schedule a choice of the menu is: a preset's or an event's, or the one it is on.
    pub fn chosen(value: &str, current: &When) -> When {
        choices()
            .into_iter()
            .find(|choice| choice.value == value)
            .map_or_else(|| current.clone(), |choice| choice.when)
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

/// A choice of the When menu that is a schedule of its own.
struct Choice {
    value: &'static str,
    label: String,
    when: When,
    subject: Option<Subject>,
}

/// Every one the When menu offers: the times, then the events.
fn choices() -> Vec<Choice> {
    let t = &words().app.projects.automation_words.presets;
    let preset = |value, label: &str, when| Choice {
        value,
        label: label.to_owned(),
        when,
        subject: None,
    };
    let mut choices = vec![
        preset("weekdays", t.weekdays, first_schedule()),
        preset("daily", t.daily, week(&EVERY_DAY, "09:00")),
        preset("monday", t.monday, week(&[1], "09:00")),
        preset("friday", t.friday, week(&[5], "16:00")),
        preset("nightly", t.nightly, week(&EVERY_DAY, "02:00")),
        preset("hourly", t.hourly, When::Hour { minute: 0 }),
    ];
    choices.extend(EVENTS.iter().map(|(event, subject)| Choice {
        value: event,
        label: event_words(event).to_owned(),
        when: When::On(event),
        subject: Some(*subject),
    }));
    choices
}

/// A choice as the card's menu offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub value: &'static str,
    pub label: String,
    /// The group it is drawn in, under a small heading of this name.
    pub group: Option<&'static str>,
    /// Picking it asks for a label first.
    pub asks: bool,
}

/// The When menu's choices: the presets, and the one it is on where it is none of them; then each event, under what it
/// happens to, ending with labelled, which asks for its label, after the labelled one it is on.
pub fn when_choices(when: &When) -> Vec<Offered> {
    let t = &words().app.projects.automation_words;
    let group = |subject| match subject {
        Subject::PullRequest => t.event_groups.pull_request,
        Subject::Branch => t.event_groups.branch,
        Subject::Issue => t.event_groups.issue,
    };
    let issues = Some(t.event_groups.issue);
    let (events, times): (Vec<Choice>, Vec<Choice>) = choices()
        .into_iter()
        .partition(|choice| choice.subject.is_some());
    let offered = |choice: Choice| Offered {
        value: choice.value,
        label: choice.label,
        group: choice.subject.map(group),
        asks: false,
    };
    let own = |value, group| Offered {
        value,
        label: when.words(),
        group,
        asks: false,
    };
    let mut all: Vec<Offered> = times.into_iter().map(offered).collect();
    if when.value() == "own" {
        all.push(own("own", None));
    }
    all.extend(events.into_iter().map(offered));
    if matches!(when, When::Labelled(_)) {
        all.push(own(LABELED, issues));
    }
    all.push(Offered {
        value: LABELLED,
        label: t.labelled.to_owned(),
        group: issues,
        asks: true,
    });
    all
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
