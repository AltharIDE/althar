//! What every part says about an automation, the same wherever it shows (the renderer's `automations/words.ts`): what it
//! can end in, as the card's menus offer it; when it runs next and when each run was, as the person reads a clock; what
//! came of each run; where it stands; and its limits, in words. A run on an event is a task of its own, or, on a pull
//! request's, a review of that one.

use althar_contract::wire::Flag;
use althar_contract::{
    AutomationEnd2, AutomationLate, AutomationRun, AutomationRunState, AutomationState,
    AutomationStep, AutomationWork, AutomationWorkReview, AutomationWorkTask,
    HeardAutomationDefinition, HeardAutomationSummary, HeardAutomationSummaryPausedBy,
};
use althar_words::dates::{self, Day};
use althar_words::types::DayAhead;
use althar_words::words;
use jiff::{Timestamp, ZonedDateTime};

use super::schedule::When;
use crate::shared::words::device;

/* ---- times, as a clock says them ---- */

/// A time on a 24-hour clock, as the schedules say it: 9:00, 22:30.
fn clock_of(at: &ZonedDateTime) -> String {
    at.strftime("%-H:%M").to_string()
}

/// How many days `at` is after `now`'s day: 0 today, 1 tomorrow, -1 yesterday.
fn days_from(now: &ZonedDateTime, at: &ZonedDateTime) -> i32 {
    now.date()
        .until(at.date())
        .map_or(0, |span| span.get_days())
}

/// A time the runtime said, where `now` is.
fn here(iso: &str, now: &ZonedDateTime) -> ZonedDateTime {
    iso.parse::<Timestamp>().map_or_else(
        |_| now.clone(),
        |at| at.to_zoned_datetime(now.time_zone().clone()),
    )
}

/// Says a day ahead with `say`: today, tonight, tomorrow, a day of the week, or the date.
fn day_ahead(
    at: &ZonedDateTime,
    now: &ZonedDateTime,
    say: impl FnOnce(&DayAhead<'_>, &str) -> String,
) -> String {
    let days = days_from(now, at);
    let (weekday, date) = (
        dates::day(at.date(), Day::LongWeekday),
        dates::day(at.date(), Day::Month),
    );
    let kind = match days {
        0 if at.hour() >= 18 => "tonight",
        0 => "today",
        1 if at.hour() < 5 => "tonight",
        1 => "tomorrow",
        2..=6 => "weekday",
        _ => "date",
    };
    say(
        &DayAhead {
            kind,
            day: (kind == "weekday").then_some(weekday.as_str()),
            date: (kind == "date").then_some(date.as_str()),
        },
        &clock_of(at),
    )
}

/// When it runs next, read in a sentence: tomorrow at 9:00, tonight at 2:00, on Friday at 16:00.
pub fn next_words(at: &ZonedDateTime, now: &ZonedDateTime) -> String {
    let t = &words().app.projects.automation_words;
    day_ahead(at, now, |day, clock| t.next_at(day, clock))
}

/// When it runs next, as the runtime said it.
pub fn next_said(iso: &str, now: &ZonedDateTime) -> String {
    next_words(&here(iso, now), now)
}

/// When it runs next, as a card says it at its right: Next tomorrow 9:00.
pub fn next_short(iso: &str, now: &ZonedDateTime) -> String {
    let t = &words().app.projects.automation_words;
    day_ahead(&here(iso, now), now, |day, clock| t.next(day, clock))
}

/// When a run was: Today 9:00, Yesterday 9:00, Mon 2:00, or the date.
pub fn run_at(iso: &str, now: &ZonedDateTime) -> String {
    let t = &words().app.projects.automation_words;
    let at = here(iso, now);
    let clock = clock_of(&at);
    match days_from(now, &at) {
        0 => t.ran_today(&clock),
        -1 => t.ran_yesterday(&clock),
        -6..=-2 => t.ran_on(&dates::day(at.date(), Day::Weekday), &clock),
        _ => t.ran_on(&dates::day(at.date(), Day::Month), &clock),
    }
}

/* ---- what came of a run ---- */

/// A run, as its mark and its line show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunMark {
    pub id: String,
    pub state: RunState,
    pub at: String,
    pub words: String,
}

/// A run's state, as its mark draws it: the runtime's, or needing the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Of(AutomationRunState),
    NeedsYou,
}

fn live(run: &AutomationRun) -> bool {
    matches!(
        run.state,
        AutomationRunState::Running | AutomationRunState::Starting
    )
}

fn waits(run: &AutomationRun) -> bool {
    run.task
        .as_ref()
        .is_some_and(|task| task.needs_you == Some(true))
}

/// What came of a run, in a line: what it made, what it found, why it was skipped, missed or failed.
pub fn run_words(run: &AutomationRun) -> String {
    let t = &words().app.projects.automation_words;
    let what = run
        .subject
        .as_ref()
        .or(run.task.as_ref().map(|task| &task.title));
    let reason = |own: String| run.reason.clone().unwrap_or(own);
    match run.state {
        // A review run's listing has no task of its own: it says what its reviews don't. A run that went to another plan
        // says so after what it made.
        AutomationRunState::Made => match (what, &run.reason) {
            (None, _) => reason(t.made.to_owned()),
            (Some(what), None) => what.clone(),
            (Some(what), Some(reason)) => format!("{what} · {reason}"),
        },
        AutomationRunState::Nothing => reason(t.nothing.to_owned()),
        AutomationRunState::Failed => reason(t.failed.to_owned()),
        AutomationRunState::Missed => reason(t.missed(device().the)),
        AutomationRunState::Skipped => reason(t.skipped.to_owned()),
        AutomationRunState::Running => match (what, waits(run)) {
            (None, true) => t.needs_you.to_owned(),
            (Some(what), true) => t.needs_you_on(what),
            (None, false) => t.running.to_owned(),
            (Some(what), false) => t.running_on(what),
        },
        AutomationRunState::Starting => t.starting.to_owned(),
    }
}

/// A run as its mark shows it.
pub fn mark_of(run: &AutomationRun, now: &ZonedDateTime) -> RunMark {
    RunMark {
        id: run.id.clone(),
        state: if live(run) && waits(run) {
            RunState::NeedsYou
        } else {
            RunState::Of(run.state)
        },
        at: run_at(&run.at, now),
        words: run_words(run),
    }
}

/* ---- where it stands ---- */

/// Where an automation stands, as its colour says it: violet where it waits on the person, cobalt while it runs, quiet
/// once paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Yours,
    Paused,
    Live,
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    On,
    Off,
    Yours,
}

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

/// A run remains under way even after a later scheduled slot was skipped.
pub fn active_run(runs: &[AutomationRun]) -> Option<&AutomationRun> {
    runs.iter().find(|run| live(run))
}

/// What of an automation says where it stands: a summary's, or its page's.
#[derive(Clone, Copy, Debug)]
pub struct Stands<'a> {
    pub state: AutomationState,
    pub paused_by: Option<HeardAutomationSummaryPausedBy>,
    pub all_paused: bool,
    pub runs: &'a [AutomationRun],
    pub next_at: Option<&'a str>,
    pub when: &'a When,
}

/// Whether it paused itself, and waits on the person to say what to do.
pub fn paused_itself(
    state: AutomationState,
    paused_by: Option<HeardAutomationSummaryPausedBy>,
) -> bool {
    state == AutomationState::Paused && paused_by == Some(HeardAutomationSummaryPausedBy::Itself)
}

/// Where an automation stands: proposed, paused by itself or the person, all paused, running, or when it runs next.
pub fn standing_of(one: Stands<'_>, now: &ZonedDateTime) -> Standing {
    let t = &words().app.projects.automation_words;
    let of = |tone, paused, words: &str, status: &str, dot| Standing {
        tone,
        paused,
        words: words.to_owned(),
        status: status.to_owned(),
        dot,
    };
    if one.state == AutomationState::Proposed {
        return of(Tone::Quiet, false, t.proposed, t.proposed, Dot::Off);
    }
    if paused_itself(one.state, one.paused_by) {
        return of(
            Tone::Yours,
            true,
            t.paused_itself,
            t.paused_itself,
            Dot::Yours,
        );
    }
    if one.state != AutomationState::On {
        return of(Tone::Paused, true, t.paused, t.paused, Dot::Off);
    }
    if one.all_paused {
        return of(Tone::Paused, true, t.paused, t.all_paused, Dot::Off);
    }
    if let Some(run) = active_run(one.runs) {
        if waits(run) {
            return of(Tone::Yours, false, t.needs_you, t.needs_you, Dot::Yours);
        }
        // Its time today, or its day.
        let at = here(&run.at, now);
        let since = if days_from(now, &at) == 0 {
            clock_of(&at)
        } else {
            run_at(&run.at, now)
        };
        let words = t.running_since(&since);
        return of(Tone::Live, false, &words, &words, Dot::On);
    }
    if let Some(next) = one.next_at {
        let status = day_ahead(&here(next, now), now, |day, clock| t.runs_next(day, clock));
        return of(Tone::Quiet, false, &next_short(next, now), &status, Dot::On);
    }
    let on = if one.when.comes_in() {
        t.watching
    } else {
        t.on
    };
    of(Tone::Quiet, false, on, on, Dot::On)
}

/// The one that paused itself first; the rest as the runtime lists them; none deleted.
pub fn in_order(all: &[HeardAutomationSummary]) -> Vec<&HeardAutomationSummary> {
    let mut all: Vec<_> = all
        .iter()
        .filter(|one| one.state != AutomationState::Deleted)
        .collect();
    all.sort_by_key(|one| !paused_itself(one.state, one.paused_by));
    all
}

/// Some automation paused itself, or a run of one waits on the person.
pub fn needs_you(all: &[HeardAutomationSummary]) -> bool {
    all.iter().any(|one| {
        paused_itself(one.state, one.paused_by) || active_run(&one.latest).is_some_and(waits)
    })
}

/* ---- what each run does and ends in ---- */

/// What each run of a new automation does: a task of its own, ending on this computer, with no reviewer.
pub fn first_work() -> AutomationWork {
    task(None, None)
}

pub fn task(review: Option<AutomationStep>, end: Option<AutomationEnd2>) -> AutomationWork {
    AutomationWork::Task(AutomationWorkTask {
        review,
        end,
        ..Default::default()
    })
}

/// A review's two choices: only the pull requests that ask for my review, and each again on new pushes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReviewOptions {
    pub requested: bool,
    pub pushes: bool,
}

/// What a run does, as a review's choices read it: neither, for work that isn't a review.
pub fn review_options(work: &AutomationWork) -> ReviewOptions {
    match work {
        AutomationWork::Review(review) => ReviewOptions {
            requested: review.review_requested.is_some(),
            pushes: review.new_pushes.is_some(),
        },
        AutomationWork::Task(_) => ReviewOptions::default(),
    }
}

/// A review's work, with its choices.
pub fn review_work(options: ReviewOptions) -> AutomationWork {
    AutomationWork::Review(AutomationWorkReview {
        review_requested: options.requested.then_some(Flag),
        new_pushes: options.pushes.then_some(Flag),
        ..Default::default()
    })
}

/// What each run does once on a schedule: a review where it can be one, with its choices where they hold; else a new
/// one's task.
pub fn work_on(when: &When, work: &AutomationWork) -> AutomationWork {
    match work {
        AutomationWork::Task(_) => work.clone(),
        AutomationWork::Review(_) if !when.reviews() => first_work(),
        AutomationWork::Review(_) if when.scoped() => work.clone(),
        AutomationWork::Review(_) => review_work(ReviewOptions::default()),
    }
}

/// A review, as the Ends in menu says it: of each new pull request at a time, of the one it happened to as something
/// happens.
fn review_end(when: &When) -> &'static str {
    let t = &words().app.projects.automation_words;
    if when.comes_in() {
        t.end_review_it
    } else {
        t.end_review
    }
}

/// What the Ends in menu offers on a schedule: a review only where a run can be one.
pub fn ends_for(when: &When) -> Vec<(&'static str, String)> {
    let t = &words().app.projects.automation_words;
    let mut ends = vec![
        ("none", t.end_none(device().this)),
        ("draft", t.end_draft.to_owned()),
        ("ready", t.end_ready.to_owned()),
    ];
    if when.reviews() {
        ends.push(("review", review_end(when).to_owned()));
    }
    ends
}

/// The Ends in menu's value for what each run does.
pub fn ends_value_of(work: &AutomationWork) -> &'static str {
    match work {
        AutomationWork::Review(_) => "review",
        AutomationWork::Task(task) => task.end.as_ref().map_or("none", |end| end.as_str()),
    }
}

/// What each run does, from a choice of the menu: a review, or a task ending as chosen, its reviewer kept.
pub fn work_of(value: &str, work: &AutomationWork) -> AutomationWork {
    match (value, work) {
        ("review", AutomationWork::Review(_)) => work.clone(),
        ("review", AutomationWork::Task(_)) => review_work(ReviewOptions::default()),
        _ => task(
            match work {
                AutomationWork::Task(task) => task.review.clone(),
                AutomationWork::Review(_) => None,
            },
            AutomationEnd2::ALL
                .iter()
                .copied()
                .find(|end| end.as_str() == value),
        ),
    }
}

/// What a run ends in, in words, on its schedule.
pub fn ends_words(work: &AutomationWork, when: &When) -> String {
    let value = ends_value_of(work);
    if value == "review" {
        return review_end(when).to_owned();
    }
    ends_for(when)
        .into_iter()
        .find(|(end, _)| *end == value)
        .map(|(_, words)| words)
        .unwrap_or_default()
}

/// The same agent, model and effort.
pub fn same_step(a: Option<&AutomationStep>, b: Option<&AutomationStep>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.agent_id == b.agent_id
                && a.model == b.model
                && a.effort.clone().flatten() == b.effort.clone().flatten()
        }
        _ => false,
    }
}

/// A run that makes a change ends in a pull request: at most five of them open.
pub fn ends_in_pull_request(work: &AutomationWork) -> bool {
    matches!(work, AutomationWork::Task(task) if task.end.is_some())
}

/* ---- its limits ---- */

/// How long a run may work, as Stops after offers it, in minutes, with the one it is on where it is none of them.
pub fn minute_choices(minutes: i64) -> Vec<(String, String)> {
    let t = &words().app.projects.automation_words;
    let mut all = vec![15, 30, 45, 90, 120, minutes];
    all.sort_unstable();
    all.dedup();
    all.into_iter()
        .map(|n| (n.to_string(), t.minutes(n as f64)))
        .collect()
}

/// Its limits, each named, then said, as the card's "Its limits" folds them out.
pub fn limit_words(definition: &HeardAutomationDefinition) -> Vec<(String, String)> {
    let t = &words().app.projects.automation_words;
    let when = When::from(&definition.schedule);
    let mut limits: Vec<(String, String)> = Vec::new();
    let mut limit = |name: &str, said: &str| limits.push((name.to_owned(), said.to_owned()));
    if matches!(definition.work, AutomationWork::Review(_)) && when.scoped() {
        let options = review_options(&definition.work);
        limit(
            t.review_scope,
            if options.requested {
                t.review_requested
            } else {
                t.review_every
            },
        );
        limit(
            t.new_pushes,
            if options.pushes {
                t.new_pushes_on
            } else {
                t.new_pushes_off
            },
        );
    }
    limit(
        t.allow_everything,
        if definition.allow_everything {
            t.allow_everything_on
        } else {
            t.allow_everything_off
        },
    );
    limit(t.stops_after, &t.minutes(definition.minutes as f64));
    // One that runs as something happens finds what happened while the computer slept once it wakes.
    if !when.comes_in() {
        limit(
            &t.asleep(device().the),
            if definition.late == AutomationLate::Once {
                t.late_once
            } else {
                t.late_skip
            },
        );
    }
    limit(t.places, t.places_words);
    limit(t.fails, t.fails_words);
    if ends_in_pull_request(&definition.work) {
        limit(t.pull_requests, t.pull_requests_words);
    }
    limits
}

/// Its limits where the coordinator changed it, each with what it was where that moved: one its work or its start didn't
/// have then is what it would have been with neither set.
pub fn changed_limit_words(
    definition: &HeardAutomationDefinition,
    was: &HeardAutomationDefinition,
) -> Vec<(String, String, Option<String>)> {
    let mut then = was.clone();
    then.schedule = definition.schedule.clone();
    let is_review = |work: &AutomationWork| matches!(work, AutomationWork::Review(_));
    if is_review(&was.work) != is_review(&definition.work) {
        then.work = match &definition.work {
            AutomationWork::Review(_) => review_work(ReviewOptions::default()),
            work => work.clone(),
        };
    }
    let then = limit_words(&then);
    let limits = limit_words(definition).into_iter();
    limits
        .map(|(name, said)| {
            let was = then.iter().find(|(named, _)| *named == name);
            let was = was.map(|(_, was)| was.clone());
            (name, said.clone(), was.filter(|was| *was != said))
        })
        .collect()
}

/* ---- to start from ---- */

/// One the tab offers while there are none: a new automation, filled in, for the person to change or keep.
#[derive(Clone, Debug, PartialEq)]
pub struct Starter {
    pub id: &'static str,
    pub name: &'static str,
    pub prompt: &'static str,
    pub when: When,
    pub work: AutomationWork,
}

pub fn starters() -> Vec<Starter> {
    let t = &words().app.projects.automation_words.starters;
    let draft = || task(None, Some(AutomationEnd2::Draft));
    vec![
        Starter {
            id: "dependencies",
            name: t.dependencies.name,
            prompt: t.dependencies.prompt,
            when: When::weekly(&[1, 2, 3, 4, 5, 6, 7], "02:00"),
            work: draft(),
        },
        Starter {
            id: "reviews",
            name: t.reviews.name,
            prompt: t.reviews.prompt,
            when: When::on("pullRequestOpened"),
            work: review_work(ReviewOptions {
                requested: true,
                pushes: false,
            }),
        },
        Starter {
            id: "checks",
            name: t.checks.name,
            prompt: t.checks.prompt,
            when: When::on("branchChecksFailed"),
            work: draft(),
        },
        Starter {
            id: "bugs",
            name: t.bugs.name,
            prompt: t.bugs.prompt,
            when: When::labelled("is", t.bugs.label),
            work: draft(),
        },
        Starter {
            id: "issues",
            name: t.issues.name,
            prompt: t.issues.prompt,
            when: super::schedule::first_schedule(),
            work: first_work(),
        },
    ]
}
