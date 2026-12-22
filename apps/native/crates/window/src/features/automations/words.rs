//! What every part says about an automation, the same wherever it shows (`features/automations/words.ts`): when it can
//! run and what it can end in, as the card's menus offer them; when it runs next and when each run was, as the person
//! reads a clock, or that it runs as something happens to a pull request, the default branch or an issue; what came of
//! each run; where it stands; and its limits, in words. A run on an event is a task of its own, or, on a pull request's,
//! a review of that one. A schedule of a kind a newer workspace has, which this window doesn't know, is said as a newer
//! kind, and nothing of its automation is changed here.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use althar_contract::{
    AutomationDefinition, AutomationEnd2, AutomationLate, AutomationRun, AutomationRunState,
    AutomationState, AutomationStep, AutomationWork, AutomationWorkReview, AutomationWorkTask,
    HeardAutomationDefinition, HeardAutomationSummary, HeardAutomationSummaryPausedBy,
    HeardSchedule, Weekday,
};
use althar_words::{args::DayAhead, words};
use jiff::civil::{Time, Weekday as Day};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Unit, ZonedDateTime};
use serde_json::{Value, json};

use crate::shared::words::device;

fn text() -> &'static althar_words::types::AppProjectsAutomationWords {
    &words().app.projects.automation_words
}

/* ---- when it runs ---- */

/// The events the When menu offers, as the contract names them, in its order: a pull request's, the default branch's
/// and an issue's. Labelled needs its label, asked for apart.
const EVENTS: [&str; 15] = [
    "pullRequestOpened",
    "reviewRequested",
    "pullRequestPushed",
    "checksFailed",
    "pullRequestConflicted",
    "pullRequestApproved",
    "changesRequested",
    "pullRequestCommented",
    "mentioned",
    "pullRequestMerged",
    "pullRequestClosed",
    "branchPushed",
    "branchChecksFailed",
    "issueOpened",
    "issueAssigned",
];

/// The When menu's choice that asks for an issue's label before it is a schedule.
pub const LABELLED: &str = "labelled";
/// The schedule that runs as an issue comes to have a label.
const ISSUE_LABELED: &str = "issueLabeled";

const WEEKDAYS: [Weekday; 5] = [1, 2, 3, 4, 5];
const EVERY_DAY: [Weekday; 7] = [1, 2, 3, 4, 5, 6, 7];

/// A schedule as the wire has it.
fn schedule(wire: Value) -> HeardSchedule {
    serde_json::from_value(wire).expect("a schedule of the contract")
}

fn weekly(days: &[Weekday], at: &str) -> HeardSchedule {
    schedule(json!({ "every": "week", "days": days, "at": at }))
}

/// On something happening, by the event's name in the contract.
pub fn on_event(every: &str) -> HeardSchedule {
    schedule(json!({ "every": every }))
}

/// On an issue as it comes to have the label named.
pub fn labelled_of(label: &str) -> HeardSchedule {
    schedule(json!({ "every": ISSUE_LABELED, "label": label.trim() }))
}

/// A schedule from days and a time of the person's own.
pub fn weekly_of(days: &[i64], at: &str) -> HeardSchedule {
    let days: Vec<Weekday> = days
        .iter()
        .filter(|day| (1..=7).contains(*day))
        .copied()
        .collect();
    weekly(&days, at)
}

/// The label an issue comes to have, on one that runs as one does: none on any other.
pub fn label_of(schedule: &HeardSchedule) -> &str {
    match schedule {
        HeardSchedule::IssueLabeled(on) => &on.label,
        _ => "",
    }
}

/// What a schedule goes by, as the wire says it; none for one this window doesn't know.
fn every(schedule: &HeardSchedule) -> Option<String> {
    if matches!(schedule, HeardSchedule::Unknown(_)) {
        return None;
    }
    let wire = serde_json::to_value(schedule).ok()?;
    wire.get("every")?.as_str().map(str::to_owned)
}

fn is_timed(schedule: &HeardSchedule) -> bool {
    matches!(schedule, HeardSchedule::Week(_) | HeardSchedule::Hour(_))
}

/// What starts an automation, as the kit's marks show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Time,
    PullRequests,
    Branch,
    Issues,
}

/// What an event happens to.
fn trigger_of_event(event: &str) -> Trigger {
    match event {
        "branchPushed" | "branchChecksFailed" => Trigger::Branch,
        "issueOpened" | "issueAssigned" | ISSUE_LABELED => Trigger::Issues,
        _ => Trigger::PullRequests,
    }
}

/// It runs as something happens, not at a time.
pub fn comes_in(schedule: &HeardSchedule) -> bool {
    !is_timed(schedule) && !matches!(schedule, HeardSchedule::Unknown(_))
}

/// What starts it: a time, or what an event happens to. One this window doesn't know, a time.
pub fn trigger_of(schedule: &HeardSchedule) -> Trigger {
    match every(schedule) {
        Some(event) if comes_in(schedule) => trigger_of_event(&event),
        _ => Trigger::Time,
    }
}

/// Its runs can be reviews: at a time, of each new pull request; as something happens to a pull request, of that one. On
/// the default branch or an issue, only a task.
pub fn reviews_on(schedule: &HeardSchedule) -> bool {
    !comes_in(schedule) || trigger_of(schedule) == Trigger::PullRequests
}

/// A review's choices hold, of which pull requests it reviews and whether again on new pushes: at a time, or as each
/// opens.
pub fn scoped_on(schedule: &HeardSchedule) -> bool {
    !comes_in(schedule) || matches!(schedule, HeardSchedule::PullRequestOpened(_))
}

/// What the coordinator says of a schedule (the contract's `scheduleWords`).
fn schedule_words(schedule: &HeardSchedule) -> String {
    let said = &words().errors.work.schedule;
    let on = &said.on;
    match schedule {
        HeardSchedule::Week(week) => {
            let days: BTreeSet<Weekday> = week.days.iter().copied().collect();
            let days: Vec<Weekday> = days.into_iter().collect();
            let names = &said.days;
            // Every day in the small hours is every night.
            let when = if days == EVERY_DAY {
                match week.at.as_str() < "06:00" {
                    true => said.every_night.to_owned(),
                    false => said.every_day.to_owned(),
                }
            } else if days == WEEKDAYS {
                said.every_weekday.to_owned()
            } else if days == [6, 7] {
                said.every_weekend.to_owned()
            } else {
                let named = |day: &Weekday| match day {
                    1 => names._1,
                    2 => names._2,
                    3 => names._3,
                    4 => names._4,
                    5 => names._5,
                    6 => names._6,
                    _ => names._7,
                };
                said.every(&days.iter().map(named).collect::<Vec<_>>())
            };
            let at = week.at.as_str();
            said.at(&when, at.strip_prefix('0').unwrap_or(at))
        }
        HeardSchedule::Hour(hour) if hour.minute == 0 => said.every_hour.to_owned(),
        HeardSchedule::Hour(hour) => said.every_hour_at(&format!("{:02}", hour.minute)),
        HeardSchedule::IssueLabeled(on) => said.issue_labeled(on.label.trim()),
        HeardSchedule::PullRequestOpened(_) => on.pull_request_opened.to_owned(),
        HeardSchedule::ReviewRequested(_) => on.review_requested.to_owned(),
        HeardSchedule::PullRequestPushed(_) => on.pull_request_pushed.to_owned(),
        HeardSchedule::ChecksFailed(_) => on.checks_failed.to_owned(),
        HeardSchedule::PullRequestConflicted(_) => on.pull_request_conflicted.to_owned(),
        HeardSchedule::PullRequestApproved(_) => on.pull_request_approved.to_owned(),
        HeardSchedule::ChangesRequested(_) => on.changes_requested.to_owned(),
        HeardSchedule::PullRequestCommented(_) => on.pull_request_commented.to_owned(),
        HeardSchedule::Mentioned(_) => on.mentioned.to_owned(),
        HeardSchedule::PullRequestMerged(_) => on.pull_request_merged.to_owned(),
        HeardSchedule::PullRequestClosed(_) => on.pull_request_closed.to_owned(),
        HeardSchedule::BranchPushed(_) => on.branch_pushed.to_owned(),
        HeardSchedule::BranchChecksFailed(_) => on.branch_checks_failed.to_owned(),
        HeardSchedule::IssueOpened(_) => on.issue_opened.to_owned(),
        HeardSchedule::IssueAssigned(_) => on.issue_assigned.to_owned(),
        HeardSchedule::Unknown(_) => text().unknown_schedule.to_owned(),
    }
}

/// The times the When menu offers, each by a word of its own.
static PRESETS: LazyLock<Vec<(&'static str, HeardSchedule)>> = LazyLock::new(|| {
    vec![
        ("weekdays", weekly(&WEEKDAYS, "09:00")),
        ("daily", weekly(&EVERY_DAY, "09:00")),
        ("monday", weekly(&[1], "09:00")),
        ("friday", weekly(&[5], "16:00")),
        ("nightly", weekly(&EVERY_DAY, "02:00")),
        ("hourly", schedule(json!({ "every": "hour", "minute": 0 }))),
    ]
});

fn preset_name(value: &str) -> &'static str {
    let t = &text().presets;
    match value {
        "weekdays" => t.weekdays,
        "daily" => t.daily,
        "monday" => t.monday,
        "friday" => t.friday,
        "nightly" => t.nightly,
        _ => t.hourly,
    }
}

/// A schedule a new automation starts on: every weekday at 9:00.
pub fn first_schedule() -> HeardSchedule {
    weekly(&WEEKDAYS, "09:00")
}

/// One schedule is the other: the same days, in any order, at the same time, the same minute of every hour, or the same
/// event, with the same label. Two this window doesn't know it can't tell apart, so it takes them as the same.
pub fn same_schedule(a: &HeardSchedule, b: &HeardSchedule) -> bool {
    match (a, b) {
        (HeardSchedule::Week(a), HeardSchedule::Week(b)) => {
            let days = |days: &[Weekday]| days.iter().copied().collect::<BTreeSet<_>>();
            a.at == b.at && days(&a.days) == days(&b.days)
        }
        (HeardSchedule::Hour(a), HeardSchedule::Hour(b)) => a.minute == b.minute,
        _ => every(a) == every(b) && label_of(a) == label_of(b),
    }
}

/// The value of the menu's choice a schedule is: a preset's or an event's, labelled, or its own.
pub fn when_value_of(schedule: &HeardSchedule) -> String {
    let preset = PRESETS
        .iter()
        .find(|(_, preset)| same_schedule(preset, schedule));
    match preset {
        Some((value, _)) => (*value).to_owned(),
        None if comes_in(schedule) => every(schedule).unwrap_or_default(),
        None => "own".to_owned(),
    }
}

/// When it runs, in words: as the menu says a preset (Every night at 2:00), or else as the coordinator says it; one it
/// doesn't know, as a newer kind.
pub fn when_words(schedule: &HeardSchedule) -> String {
    PRESETS
        .iter()
        .find(|(_, preset)| same_schedule(preset, schedule))
        .map_or_else(
            || schedule_words(schedule),
            |(value, _)| preset_name(value).to_owned(),
        )
}

/// A choice of a card's menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    /// What it is listed under.
    pub group: Option<&'static str>,
    /// It asks for an issue's label before it is chosen.
    pub asks_label: bool,
}

impl Choice {
    fn new(value: &str, label: impl Into<String>) -> Choice {
        Choice {
            value: value.to_owned(),
            label: label.into(),
            group: None,
            asks_label: false,
        }
    }

    fn under(mut self, group: &'static str) -> Choice {
        self.group = Some(group);
        self
    }
}

fn group_of(trigger: Trigger) -> &'static str {
    let groups = &text().event_groups;
    match trigger {
        Trigger::Branch => groups.branch,
        Trigger::Issues => groups.issue,
        Trigger::PullRequests | Trigger::Time => groups.pull_request,
    }
}

/// The When menu's choices: the presets, and the one it is on where it is none of them; then each event, under what it
/// happens to, ending with labelled, which asks for its label, after the labelled one it is on.
pub fn when_choices(schedule: &HeardSchedule) -> Vec<Choice> {
    let issues = text().event_groups.issue;
    let mut choices: Vec<Choice> = PRESETS
        .iter()
        .map(|(value, _)| Choice::new(value, preset_name(value)))
        .collect();
    if when_value_of(schedule) == "own" {
        choices.push(Choice::new("own", when_words(schedule)));
    }
    choices.extend(EVENTS.iter().map(|event| {
        Choice::new(event, schedule_words(&on_event(event)))
            .under(group_of(trigger_of_event(event)))
    }));
    if matches!(schedule, HeardSchedule::IssueLabeled(_)) {
        choices.push(Choice::new(ISSUE_LABELED, when_words(schedule)).under(issues));
    }
    choices.push(Choice {
        asks_label: true,
        ..Choice::new(LABELLED, text().labelled).under(issues)
    });
    choices
}

/// Its definition as the window sends it back, whole: none on a schedule it doesn't know, which a change would put
/// another in place of.
pub fn known_definition(definition: &HeardAutomationDefinition) -> Option<AutomationDefinition> {
    let wire = serde_json::to_value(definition).ok()?;
    serde_json::from_value(wire).ok()
}

/// The schedule a choice of the menu is: a preset's or an event's, or the one it is on.
pub fn schedule_of(value: &str, current: &HeardSchedule) -> HeardSchedule {
    if EVENTS.contains(&value) {
        return on_event(value);
    }
    PRESETS
        .iter()
        .find(|(preset, _)| *preset == value)
        .map_or_else(|| current.clone(), |(_, preset)| preset.clone())
}

/// Days and a time to start "Another time…" from: the schedule's own, or every weekday at 9:00 for one every hour or on
/// an event.
pub fn time_of(schedule: &HeardSchedule) -> (Vec<i64>, String) {
    match schedule {
        HeardSchedule::Week(week) => (week.days.clone(), week.at.clone()),
        _ => (WEEKDAYS.to_vec(), "09:00".to_owned()),
    }
}

/// The time now, where the computer is.
#[derive(Clone, Debug)]
pub struct Now(pub ZonedDateTime);

impl Now {
    pub fn here(now: Timestamp) -> Now {
        Now(now.to_zoned_datetime(TimeZone::system()))
    }

    /// An instant as this clock has it; none for what isn't one.
    fn at(&self, iso: &str) -> Option<ZonedDateTime> {
        let at: Timestamp = iso.parse().ok()?;
        Some(at.to_zoned_datetime(self.0.time_zone().clone()))
    }

    /// How many days `at` is after today: 0 today, 1 tomorrow, -1 yesterday.
    fn days_to(&self, at: &ZonedDateTime) -> i32 {
        self.0
            .date()
            .until((Unit::Day, at.date()))
            .map_or(0, |span| span.get_days())
    }
}

/// When a schedule comes next after `now`, in this computer's zone, as the window works it out where the runtime hasn't
/// said: for a card not turned on yet. The runtime staggers a run a few minutes after it; this is the time its rule
/// says. None for one that isn't at a time.
pub fn next_slot(schedule: &HeardSchedule, now: &Now) -> Option<ZonedDateTime> {
    let Now(now) = now;
    match schedule {
        HeardSchedule::Hour(hour) => {
            let minute = i8::try_from(hour.minute).ok()?;
            let past = now.with().minute(minute).second(0).subsec_nanosecond(0);
            let at = past.build().ok()?;
            match at > *now {
                true => Some(at),
                false => at.checked_add(jiff::Span::new().hours(1)).ok(),
            }
        }
        HeardSchedule::Week(week) => {
            let time: Time = week.at.parse().ok()?;
            let coming = (0..=7).find_map(|ahead| {
                let day = now.date().checked_add(jiff::Span::new().days(ahead)).ok()?;
                let at = day
                    .to_datetime(time)
                    .to_zoned_datetime(now.time_zone().clone())
                    .ok()?;
                let iso = i64::from(at.weekday().to_monday_one_offset());
                (at > *now && week.days.contains(&iso)).then_some(at)
            });
            Some(coming.unwrap_or_else(|| now.clone()))
        }
        _ => None,
    }
}

/* ---- times, as a clock says them ---- */

/// A time on a 24-hour clock, as the schedules say it: 9:00, 22:30.
fn clock_of(at: &ZonedDateTime) -> String {
    format!("{}:{:02}", at.hour(), at.minute())
}

/// A day's name, whole or cut short, as English says it.
fn day_name(day: Day, short: bool) -> &'static str {
    let whole = match day {
        Day::Monday => "Monday",
        Day::Tuesday => "Tuesday",
        Day::Wednesday => "Wednesday",
        Day::Thursday => "Thursday",
        Day::Friday => "Friday",
        Day::Saturday => "Saturday",
        Day::Sunday => "Sunday",
    };
    if short { &whole[..3] } else { whole }
}

fn date_of(at: &ZonedDateTime) -> String {
    at.strftime("%-d %b").to_string()
}

/// Says a day ahead by `say`: today, tonight, tomorrow, a day of the week, or the date.
fn day_ahead(
    at: &ZonedDateTime,
    now: &Now,
    say: impl FnOnce(&DayAhead<'_>, &str) -> String,
) -> String {
    let days = now.days_to(at);
    let date = date_of(at);
    let ahead = match days {
        0 if at.hour() >= 18 => DayAhead {
            kind: "tonight",
            ..Default::default()
        },
        0 => DayAhead {
            kind: "today",
            ..Default::default()
        },
        1 if at.hour() < 5 => DayAhead {
            kind: "tonight",
            ..Default::default()
        },
        1 => DayAhead {
            kind: "tomorrow",
            ..Default::default()
        },
        2..=6 => DayAhead {
            kind: "weekday",
            day: Some(day_name(at.weekday(), false)),
            ..Default::default()
        },
        _ => DayAhead {
            kind: "date",
            date: Some(&date),
            ..Default::default()
        },
    };
    say(&ahead, &clock_of(at))
}

/// When it runs next, read in a sentence: tomorrow at 9:00, tonight at 2:00, on Friday at 16:00.
pub fn next_words(at: &ZonedDateTime, now: &Now) -> String {
    day_ahead(at, now, |when, time| text().next_at(when, time))
}

/// The same, of an instant as the runtime says it.
pub fn next_words_of(iso: &str, now: &Now) -> Option<String> {
    now.at(iso).map(|at| next_words(&at, now))
}

/// When it runs next, as a card says it at its right: Next tomorrow 9:00.
pub fn next_short(iso: &str, now: &Now) -> String {
    now.at(iso)
        .map(|at| day_ahead(&at, now, |when, time| text().next(when, time)))
        .unwrap_or_default()
}

/// When a run was: Today 9:00, Yesterday 9:00, Mon 2:00, or the date.
pub fn run_at(iso: &str, now: &Now) -> String {
    let Some(at) = now.at(iso) else {
        return String::new();
    };
    let time = clock_of(&at);
    match now.days_to(&at) {
        0 => text().ran_today(&time),
        -1 => text().ran_yesterday(&time),
        -6..=-2 => text().ran_on(day_name(at.weekday(), true), &time),
        _ => text().ran_on(&date_of(&at), &time),
    }
}

/* ---- what came of a run ---- */

/// How a run's mark shows it: as it stands, or waiting on the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Starting,
    Running,
    NeedsYou,
    Made,
    Nothing,
    Failed,
    Missed,
    Skipped,
}

fn live(run: &AutomationRun) -> bool {
    matches!(
        run.state,
        AutomationRunState::Running | AutomationRunState::Starting
    )
}

/// Its task waits on the person.
fn waits(run: &AutomationRun) -> bool {
    run.task
        .as_ref()
        .is_some_and(|task| task.needs_you == Some(true))
}

/// What came of a run, in a line: what it made, what it found, why it was skipped, missed or failed.
pub fn run_words(run: &AutomationRun) -> String {
    let t = text();
    let what = run
        .subject
        .as_deref()
        .or_else(|| run.task.as_ref().map(|task| task.title.as_str()));
    let why = |own: &str| run.reason.clone().unwrap_or_else(|| own.to_owned());
    match run.state {
        // A review run's listing has no task of its own: it says what its reviews don't. A run that went to another plan
        // says so after what it made.
        AutomationRunState::Made => match (what, &run.reason) {
            (None, _) => why(t.made),
            (Some(what), None) => what.to_owned(),
            (Some(what), Some(reason)) => format!("{what} · {reason}"),
        },
        AutomationRunState::Nothing => why(t.nothing),
        AutomationRunState::Failed => why(t.failed),
        AutomationRunState::Missed => why(&t.missed(device().the)),
        AutomationRunState::Skipped => why(t.skipped),
        AutomationRunState::Running if waits(run) => {
            what.map_or_else(|| t.needs_you.to_owned(), |what| t.needs_you_on(what))
        }
        AutomationRunState::Running => {
            what.map_or_else(|| t.running.to_owned(), |what| t.running_on(what))
        }
        AutomationRunState::Starting => t.starting.to_owned(),
    }
}

/// A run as the kit's marks show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunMark {
    pub id: String,
    pub state: RunState,
    pub at: String,
    pub words: String,
}

pub fn mark_of(run: &AutomationRun, now: &Now) -> RunMark {
    let state = match run.state {
        _ if live(run) && waits(run) => RunState::NeedsYou,
        AutomationRunState::Starting => RunState::Starting,
        AutomationRunState::Running => RunState::Running,
        AutomationRunState::Made => RunState::Made,
        AutomationRunState::Nothing => RunState::Nothing,
        AutomationRunState::Failed => RunState::Failed,
        AutomationRunState::Missed => RunState::Missed,
        AutomationRunState::Skipped => RunState::Skipped,
    };
    RunMark {
        id: run.id.clone(),
        state,
        at: run_at(&run.at, now),
        words: run_words(run),
    }
}

/* ---- where it stands ---- */

/// A run remains under way even after a later scheduled slot was skipped.
pub fn active_run(runs: &[AutomationRun]) -> Option<&AutomationRun> {
    runs.iter().find(|run| live(run))
}

/// How an automation's card is toned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Live,
    Paused,
    /// It waits on the person.
    Yours,
}

/// The dot by where it stands, on its page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    On,
    Off,
    Yours,
}

/// Where an automation stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub tone: Tone,
    /// Its chip shows the pause.
    pub paused: bool,
    /// In a few words, at a card's right.
    pub words: String,
    /// In a line, under its name on its page, with a dot.
    pub status: String,
    pub dot: Dot,
}

/// What of an automation says where it stands, of its card on the tab or its page alike.
pub struct Stands<'a> {
    pub state: AutomationState,
    pub paused_by: Option<HeardAutomationSummaryPausedBy>,
    pub latest: &'a [AutomationRun],
    pub next_at: Option<&'a str>,
    pub schedule: &'a HeardSchedule,
}

impl<'a> From<&'a HeardAutomationSummary> for Stands<'a> {
    fn from(one: &'a HeardAutomationSummary) -> Stands<'a> {
        Stands {
            state: one.state,
            paused_by: one.paused_by,
            latest: &one.latest,
            next_at: one.next_at.as_deref(),
            schedule: &one.schedule,
        }
    }
}

/// It paused itself, and waits on the person to say what to do.
fn paused_itself(state: AutomationState, by: Option<HeardAutomationSummaryPausedBy>) -> bool {
    state == AutomationState::Paused && by == Some(HeardAutomationSummaryPausedBy::Itself)
}

/// Where an automation stands: proposed, paused by itself or the person, all paused, running, or when it runs next.
pub fn standing_of<'a>(one: impl Into<Stands<'a>>, all_paused: bool, now: &Now) -> Standing {
    let one = one.into();
    let t = text();
    let stands = |tone, words: String, dot| Standing {
        tone,
        paused: false,
        status: words.clone(),
        words,
        dot,
    };
    if one.state == AutomationState::Proposed {
        return stands(Tone::Quiet, t.proposed.to_owned(), Dot::Off);
    }
    if paused_itself(one.state, one.paused_by) {
        return Standing {
            paused: true,
            ..stands(Tone::Yours, t.paused_itself.to_owned(), Dot::Yours)
        };
    }
    if one.state != AutomationState::On || all_paused {
        let paused = Standing {
            paused: true,
            ..stands(Tone::Paused, t.paused.to_owned(), Dot::Off)
        };
        return match one.state {
            AutomationState::On => Standing {
                status: t.all_paused.to_owned(),
                ..paused
            },
            _ => paused,
        };
    }
    if let Some(run) = active_run(one.latest) {
        if waits(run) {
            return stands(Tone::Yours, t.needs_you.to_owned(), Dot::Yours);
        }
        // When it started: its time today, or its day.
        let since = match now.at(&run.at) {
            Some(at) if now.days_to(&at) == 0 => clock_of(&at),
            _ => run_at(&run.at, now),
        };
        return stands(Tone::Live, t.running_since(&since), Dot::On);
    }
    if let Some(next) = one.next_at {
        let status = now
            .at(next)
            .map(|at| day_ahead(&at, now, |when, time| t.runs_next(when, time)));
        return Standing {
            status: status.unwrap_or_default(),
            ..stands(Tone::Quiet, next_short(next, now), Dot::On)
        };
    }
    let words = match comes_in(one.schedule) {
        true => t.watching,
        false => t.on,
    };
    stands(Tone::Quiet, words.to_owned(), Dot::On)
}

/// The one that paused itself first; the rest as the runtime lists them.
pub fn in_order(all: &[HeardAutomationSummary]) -> Vec<HeardAutomationSummary> {
    let (mut first, rest): (Vec<_>, Vec<_>) = all
        .iter()
        .filter(|one| one.state != AutomationState::Deleted)
        .cloned()
        .partition(|one| paused_itself(one.state, one.paused_by));
    first.extend(rest);
    first
}

/// Some automation paused itself, or its run waits on the person.
pub fn needs_you(all: &[HeardAutomationSummary]) -> bool {
    all.iter().any(|one| {
        paused_itself(one.state, one.paused_by) || active_run(&one.latest).is_some_and(waits)
    })
}

/* ---- what each run does and ends in ---- */

/// A run that is a task of its own.
pub fn task_work(review: Option<AutomationStep>, end: Option<AutomationEnd2>) -> AutomationWork {
    AutomationWork::Task(AutomationWorkTask {
        end,
        review,
        ..Default::default()
    })
}

/// What each run of a new automation does: a task of its own, ending on this computer, with no reviewer.
pub fn first_work() -> AutomationWork {
    task_work(None, None)
}

/// What each run does once on a schedule: a review where it can be one, with its choices where they hold; else a new
/// one's task.
pub fn work_on(schedule: &HeardSchedule, work: &AutomationWork) -> AutomationWork {
    match work {
        AutomationWork::Task(_) => work.clone(),
        AutomationWork::Review(_) if !reviews_on(schedule) => first_work(),
        AutomationWork::Review(_) if scoped_on(schedule) => work.clone(),
        AutomationWork::Review(_) => AutomationWork::Review(AutomationWorkReview::default()),
    }
}

/// What a task of its own can end in, and a review, as the Ends in menu says them: a review of each new pull request at
/// a time, of the one it happened to as something happens.
fn ends_name(value: &str, schedule: &HeardSchedule) -> String {
    let t = text();
    match value {
        "draft" => t.end_draft.to_owned(),
        "ready" => t.end_ready.to_owned(),
        "review" if comes_in(schedule) => t.end_review_it.to_owned(),
        "review" => t.end_review.to_owned(),
        _ => t.end_none(device().this),
    }
}

/// What the Ends in menu offers on a schedule: a review only where a run can be one.
pub fn ends_for(schedule: &HeardSchedule) -> Vec<Choice> {
    ["none", "draft", "ready", "review"]
        .into_iter()
        .filter(|value| *value != "review" || reviews_on(schedule))
        .map(|value| Choice::new(value, ends_name(value, schedule)))
        .collect()
}

/// The Ends in menu's value for what each run does.
pub fn ends_value_of(work: &AutomationWork) -> &'static str {
    match work {
        AutomationWork::Review(_) => "review",
        AutomationWork::Task(task) => task.end.map_or("none", AutomationEnd2::as_str),
    }
}

/// What each run does, from a choice of the menu: a review, or a task ending as chosen, its reviewer kept.
pub fn work_of(value: &str, work: &AutomationWork) -> AutomationWork {
    match (value, work) {
        ("review", AutomationWork::Review(_)) => work.clone(),
        ("review", _) => AutomationWork::Review(AutomationWorkReview::default()),
        _ => {
            let review = match work {
                AutomationWork::Task(task) => task.review.clone(),
                AutomationWork::Review(_) => None,
            };
            let end = AutomationEnd2::ALL.iter().find(|end| end.as_str() == value);
            task_work(review, end.copied())
        }
    }
}

/// What a run ends in, in words, on its schedule.
pub fn ends_words(work: &AutomationWork, schedule: &HeardSchedule) -> String {
    ends_name(ends_value_of(work), schedule)
}

/// The same agent, model and effort.
pub fn same_step(a: Option<&AutomationStep>, b: Option<&AutomationStep>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let effort = |step: &AutomationStep| step.effort.clone().flatten();
            a.agent_id == b.agent_id && a.model == b.model && effort(a) == effort(b)
        }
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Its reviews post themselves, or could.
pub fn is_review(work: &AutomationWork) -> bool {
    matches!(work, AutomationWork::Review(_))
}

/// A run that makes a change ends in a pull request: at most five of them open.
pub fn ends_in_pull_request(work: &AutomationWork) -> bool {
    matches!(work, AutomationWork::Task(task) if task.end.is_some())
}

/* ---- its limits ---- */

/// How long a run may work, as Stops after offers it, in minutes.
const MINUTES: [i64; 5] = [15, 30, 45, 90, 120];

/// Stops after's choices, with the one it is on where it is none of them.
pub fn minute_choices(minutes: i64) -> Vec<Choice> {
    let all: BTreeSet<i64> = MINUTES.into_iter().chain([minutes]).collect();
    all.into_iter()
        .map(|n| Choice::new(&n.to_string(), text().minutes(n as f64)))
        .collect()
}

/// If the computer is asleep's choices.
pub fn late_choices() -> Vec<Choice> {
    vec![
        Choice::new("once", text().late_once),
        Choice::new("skip", text().late_skip),
    ]
}

/// Which pull requests a review takes: every one, or those that ask for the person's review.
pub fn scope_choices() -> Vec<Choice> {
    vec![
        Choice::new("all", text().review_every),
        Choice::new("requested", text().review_requested),
    ]
}

/// "If the Mac is asleep", by this computer's name.
pub fn asleep() -> String {
    text().asleep(device().the)
}

/// Its limits, each named, then said, as the card's "Its limits" folds them out.
pub fn limit_words(definition: &HeardAutomationDefinition) -> Vec<(String, String)> {
    let t = text();
    let mut limits: Vec<(String, String)> = Vec::new();
    let mut say = |name: &str, words: &str| limits.push((name.to_owned(), words.to_owned()));
    if let AutomationWork::Review(review) = &definition.work
        && scoped_on(&definition.schedule)
    {
        say(
            t.review_scope,
            match review.review_requested {
                Some(_) => t.review_requested,
                None => t.review_every,
            },
        );
        say(
            t.new_pushes,
            match review.new_pushes {
                Some(_) => t.new_pushes_on,
                None => t.new_pushes_off,
            },
        );
    }
    say(
        t.allow_everything,
        match definition.allow_everything {
            true => t.allow_everything_on,
            false => t.allow_everything_off,
        },
    );
    say(t.stops_after, &t.minutes(definition.minutes as f64));
    // One that runs as something happens finds what happened while the computer slept once it wakes.
    if !comes_in(&definition.schedule) {
        say(
            &asleep(),
            match definition.late {
                AutomationLate::Once => t.late_once,
                AutomationLate::Skip => t.late_skip,
            },
        );
    }
    say(t.places, t.places_words);
    say(t.fails, t.fails_words);
    if ends_in_pull_request(&definition.work) {
        say(t.pull_requests, t.pull_requests_words);
    }
    limits
}

/* ---- to start from ---- */

/// One the tab offers while there are none: a new automation, filled in, for the person to change or keep.
#[derive(Clone, Debug, PartialEq)]
pub struct Starter {
    pub id: &'static str,
    pub name: &'static str,
    pub prompt: &'static str,
    pub schedule: HeardSchedule,
    pub work: AutomationWork,
}

pub fn starters() -> Vec<Starter> {
    let t = &text().starters;
    let draft = || task_work(None, Some(AutomationEnd2::Draft));
    let requested = AutomationWorkReview {
        review_requested: Some(Default::default()),
        ..Default::default()
    };
    vec![
        Starter {
            id: "dependencies",
            name: t.dependencies.name,
            prompt: t.dependencies.prompt,
            schedule: weekly(&EVERY_DAY, "02:00"),
            work: draft(),
        },
        Starter {
            id: "reviews",
            name: t.reviews.name,
            prompt: t.reviews.prompt,
            schedule: on_event("pullRequestOpened"),
            work: AutomationWork::Review(requested),
        },
        Starter {
            id: "checks",
            name: t.checks.name,
            prompt: t.checks.prompt,
            schedule: on_event("branchChecksFailed"),
            work: draft(),
        },
        Starter {
            id: "bugs",
            name: t.bugs.name,
            prompt: t.bugs.prompt,
            schedule: labelled_of(t.bugs.label),
            work: draft(),
        },
        Starter {
            id: "issues",
            name: t.issues.name,
            prompt: t.issues.prompt,
            schedule: weekly(&WEEKDAYS, "09:00"),
            work: first_work(),
        },
    ]
}
