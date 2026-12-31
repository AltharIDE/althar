//! An automation's words and view models (`tests/renderer/features/automations`): when it runs, what came of its runs,
//! where it stands, its limits, and what the person does to it, shown at once.

mod support;

use althar_contract::{
    AgentStatus, AutomationEnd2, AutomationRun, AutomationStep, AutomationWork, ErrorCode,
    ErrorCodeNotFound, HeardAutomationDefinition, HeardAutomationSummary, HeardSchedule,
};
use althar_window::features::automations::model::{
    AutomationModel, AutomationsModel, NewAutomationModel, new_definition, usual_lead,
};
use althar_window::features::automations::schedule::{
    FILTER_MATCHES, Filter, Subject, When, field_name, first_schedule, known_definition,
    match_name, reads_as_pattern, when_starts,
};
use althar_window::features::automations::words::{
    Dot, ReviewOptions, RunState, Stands, Tone, changed_limit_words, ends_for,
    ends_in_pull_request, ends_value_of, ends_words, first_work, in_order, limit_words, mark_of,
    minute_choices, needs_you, next_short, next_words, review_options, review_work, run_at,
    run_words, same_step, standing_of, starters, task, work_of, work_on,
};
use jiff::{ZonedDateTime, civil, tz::TimeZone};
use serde_json::{Value, json};

use support::opened;

/// Tuesday 29 September 2026, at noon, in Budapest; a day past its end is the next month's.
fn at(day: i32, hour: i8, minute: i8) -> ZonedDateTime {
    let zone = TimeZone::get("Europe/Budapest").expect("a zone");
    let (month, day) = if day > 30 { (10, day - 30) } else { (9, day) };
    civil::date(2026, month, day as i8)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(zone)
        .expect("a time")
}

fn iso(at: &ZonedDateTime) -> String {
    at.timestamp().to_string()
}

fn noon() -> ZonedDateTime {
    at(29, 12, 0)
}

fn with(mut base: Value, over: Value) -> Value {
    if let (Some(base), Value::Object(over)) = (base.as_object_mut(), over) {
        base.extend(over);
    }
    base
}

fn run(over: Value) -> AutomationRun {
    let base = json!({
        "id": "occ1", "at": "2026-09-29T07:02:00.000Z", "dueAt": "2026-09-29T07:00:00.000Z", "cause": "schedule",
        "state": "made", "subject": "Review #264", "reason": null,
        "task": { "id": "t1", "threadId": "th1", "title": "Review #264" },
    });
    serde_json::from_value(with(base, over)).expect("a run")
}

fn summary_json(over: Value) -> Value {
    let base = json!({
        "id": "auto1", "projectId": "p1", "name": "Morning review", "prompt": "Review them.", "state": "on",
        "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" }, "work": "review",
        "pausedBy": null, "pauseReason": null, "nextAt": null, "revision": 3, "latest": [],
    });
    with(base, over)
}

fn summary(over: Value) -> HeardAutomationSummary {
    serde_json::from_value(summary_json(over)).expect("an automation")
}

fn definition_json(over: Value) -> Value {
    let base = json!({
        "name": "Morning review", "prompt": "Review them.", "zone": "Europe/Budapest",
        "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" },
        "lead": { "agentId": "codex", "model": null, "effort": null },
        "work": { "kind": "review" }, "allowEverything": true, "minutes": 45, "late": "once",
    });
    with(base, over)
}

fn definition(over: Value) -> HeardAutomationDefinition {
    serde_json::from_value(definition_json(over)).expect("a definition")
}

fn heard(schedule: Value) -> When {
    When::from(&serde_json::from_value::<HeardSchedule>(schedule).expect("a schedule"))
}

fn stands<'a>(one: &'a HeardAutomationSummary, when: &'a When, all_paused: bool) -> Stands<'a> {
    Stands {
        state: one.state,
        paused_by: one.paused_by,
        all_paused,
        runs: &one.latest,
        next_at: one.next_at.as_deref(),
        when,
    }
}

/* ---- when it runs ---- */

#[test]
fn names_a_preset_as_the_menu_does_and_any_other_as_the_coordinator_says_it() {
    let words = |days: &[u8], at: &str| When::weekly(days, at).words();
    assert_eq!(
        words(&[7, 1, 2, 3, 4, 5, 6], "02:00"),
        "Every night at 2:00"
    );
    assert_eq!(words(&[5, 1, 2, 3, 4], "09:00"), "Every weekday at 9:00");
    assert_eq!(When::Hour { minute: 0 }.words(), "Every hour");
    assert_eq!(When::Hour { minute: 15 }.words(), "Every hour at :15");
    assert_eq!(
        words(&[2, 4], "22:30"),
        "Every Tuesday and Thursday at 22:30"
    );
}

/// What a start offers, on a schedule.
fn choices_of(when: &When, start: &str) -> Vec<(&'static str, String, bool)> {
    (when_starts(when).into_iter())
        .find(|one| one.value == start)
        .map(|one| one.choices)
        .unwrap_or_default()
        .into_iter()
        .map(|one| (one.value, one.label, one.asks))
        .collect()
}

#[test]
fn offers_the_times_and_its_own_where_it_is_none_of_them() {
    let own = When::weekly(&[6, 7], "10:00");
    assert_eq!(own.value(), "own");
    let values: Vec<_> = (choices_of(&first_schedule(), "time").iter())
        .map(|one| one.0)
        .collect();
    assert_eq!(
        values,
        ["weekdays", "daily", "monday", "friday", "nightly", "hourly"]
    );
    assert_eq!(
        choices_of(&own, "time")[6],
        ("own", "Every weekend at 10:00".to_owned(), false)
    );
    assert_eq!(
        choices_of(&When::Unknown, "time")[6].1,
        "A newer kind of schedule"
    );
    assert!(When::chosen("own", &own).same(&own));
    assert_eq!(When::chosen("friday", &own), When::weekly(&[5], "16:00"));
}

#[test]
fn offers_what_starts_it_first_each_with_only_its_own() {
    let starts = when_starts(&first_schedule());
    let said: Vec<_> = (starts.iter())
        .map(|one| (one.value, one.label, one.timed, one.choices.len()))
        .collect();
    assert_eq!(
        said,
        [
            ("time", "On a schedule", true, 6),
            ("pullRequest", "A pull request", false, 11),
            ("branch", "The default branch", false, 2),
            ("issue", "An issue", false, 3),
        ]
    );
    let of = |start| choices_of(&first_schedule(), start);
    assert_eq!(
        of("pullRequest")[3],
        ("checksFailed", "has failing checks".to_owned(), false)
    );
    assert_eq!(
        of("issue")[2],
        ("issueLabeled", "gets a label".to_owned(), true)
    );
    // Which it is on, and what each begins on once picked.
    assert_eq!(first_schedule().start(), "time");
    assert_eq!(When::Unknown.start(), "time");
    assert_eq!(When::on("mentioned").start(), "pullRequest");
    assert_eq!(When::labelled("is", "bug").start(), "issue");
    assert_eq!(
        ["time", "pullRequest", "branch", "issue"].map(When::first_of),
        [
            first_schedule(),
            When::on("pullRequestOpened"),
            When::on("branchPushed"),
            When::on("issueOpened"),
        ]
    );
}

#[test]
fn runs_on_an_issue_labelled_as_it_says() {
    let sent = |when: &When| serde_json::to_value(when.schedule().expect("sent")).expect("json");
    let bug = When::labelled("is", " bug ");
    assert_eq!(
        sent(&bug),
        json!({ "every": "issueLabeled", "label": "bug" })
    );
    assert_eq!(bug.words(), "When an issue is labelled “bug”");
    assert_eq!(bug.value(), "issueLabeled");
    assert_eq!(first_schedule().label(), None);
    let areas = When::labelled("matches", "^area/");
    let json = json!({ "every": "issueLabeled", "label": "^area/", "match": "matches" });
    assert_eq!(sent(&areas), json);
    assert_eq!(heard(json), areas);
    assert_eq!(
        areas.words(),
        "When an issue gets a label that matches /^area//"
    );
    assert_eq!(
        When::labelled("contains", "bug").words(),
        "When an issue gets a label that contains “bug”"
    );
    assert!(bug.same(&When::labelled("is", "bug")));
    assert!(!bug.same(&When::labelled("contains", "bug")));
    assert!(!bug.same(&When::labelled("is", "docs")));
}

#[test]
fn narrows_an_event_by_what_it_has_and_never_a_time() {
    let filter = |field, compare, value| Filter::read(field, compare, value).expect("a filter");
    let (fix, bot) = (
        filter("title", "matches", "^fix"),
        filter("author", "isNot", "dependabot"),
    );
    assert_eq!(first_schedule().fields().len(), 0);
    assert_eq!(
        first_schedule().narrowed(std::slice::from_ref(&fix)),
        first_schedule()
    );
    let opened = When::on("pullRequestOpened");
    let fields: Vec<_> = opened.fields().iter().map(|one| field_name(one)).collect();
    assert_eq!(fields, ["Title", "Author", "Branch", "Target branch"]);
    assert_eq!(
        FILTER_MATCHES.map(match_name),
        [
            "contains",
            "doesn’t contain",
            "is",
            "isn’t",
            "matches regex"
        ]
    );
    let narrow = opened.clone().narrowed(&[fix.clone(), bot.clone()]);
    assert!(!narrow.same(&opened));
    assert_eq!(
        narrow.words(),
        "When a pull request opens, if its title matches /^fix/ and its author isn’t “dependabot”"
    );
    let sent = narrow.schedule().expect("sent");
    assert_eq!(When::from(&sent), narrow);
    assert_eq!(
        serde_json::to_value(sent).expect("json")["only"][1],
        json!({ "field": "author", "match": "isNot", "value": "dependabot" })
    );
    assert_eq!(narrow.clone().narrowed(&[]), opened);
    // Another event keeps what it can be narrowed by, and drops the rest.
    let chosen = |value| When::chosen(value, &narrow);
    assert_eq!(chosen("checksFailed").only(), [fix.clone(), bot]);
    assert_eq!(chosen("issueOpened").only(), [fix]);
    assert_eq!(chosen("branchPushed").only(), []);
    assert_eq!(chosen("daily").words(), "Every day at 9:00");
    // Nothing it doesn't know, and nothing that says nothing.
    assert_eq!(Filter::read("newer", "is", "x"), None);
    assert_eq!(Filter::read("title", "startsWith", "x"), None);
    assert_eq!(Filter::read("title", "is", " "), None);
    assert_eq!(Filter::read("title", "matches", "fix("), None);
    assert!(Filter::read("title", "contains", "fix(").is_some());
    // As JavaScript reads one.
    assert!(reads_as_pattern("^(?=fix)(?!.*wip)") && !reads_as_pattern("fix("));
}

#[test]
fn one_narrowed_in_a_way_it_doesnt_know_is_a_newer_kind() {
    let only = |field: &str, compare: &str| {
        heard(json!({
            "every": "pullRequestOpened", "only": [{ "field": field, "match": compare, "value": "fix" }],
        }))
    };
    assert_eq!(only("title", "contains").only().len(), 1);
    assert_eq!(only("milestone", "contains"), When::Unknown);
    assert_eq!(only("title", "startsWith"), When::Unknown);
    assert_eq!(
        heard(json!({ "every": "issueLabeled", "label": "bug", "match": "startsWith" })),
        When::Unknown
    );
    let changed = |schedule| known_definition(&definition(json!({ "schedule": schedule })));
    assert!(
        changed(json!({
            "every": "pullRequestOpened", "only": [{ "field": "milestone", "match": "is", "value": "1" }],
        }))
        .is_none(),
        "it would send another in its place"
    );
}

#[test]
fn tells_schedules_apart_and_sends_back_none_it_doesnt_know() {
    assert!(When::weekly(&[2, 1], "09:00").same(&When::weekly(&[1, 2], "09:00")));
    assert!(!When::weekly(&[1], "09:00").same(&When::weekly(&[1], "10:00")));
    assert!(!When::Hour { minute: 0 }.same(&When::Hour { minute: 5 }));
    let unknown = heard(json!({ "every": "fullMoon" }));
    assert_eq!(unknown, When::Unknown);
    assert_eq!(unknown.words(), "A newer kind of schedule");
    assert!(!unknown.comes_in());
    assert_eq!(
        known_definition(&definition(json!({ "schedule": { "every": "fullMoon" } }))),
        None
    );
    assert!(known_definition(&definition(json!({}))).is_some());
}

#[test]
fn every_event_it_offers_is_one_the_contract_has() {
    for choice in (when_starts(&first_schedule()).into_iter()).flat_map(|start| start.choices) {
        let when = match choice.asks {
            true => When::labelled("contains", "bug"),
            false => When::chosen(choice.value, &first_schedule()),
        };
        let sent = when.schedule().expect("sent");
        assert!(When::from(&sent).same(&when), "{}", choice.value);
        assert_eq!(when.value(), choice.value);
    }
}

#[test]
fn marks_what_starts_it() {
    assert_eq!(first_schedule().trigger(), None);
    assert_eq!(
        heard(json!({ "every": "mentioned" })).trigger(),
        Some(Subject::PullRequest)
    );
    assert_eq!(
        heard(json!({ "every": "branchPushed" })).trigger(),
        Some(Subject::Branch)
    );
    assert_eq!(When::labelled("is", "bug").trigger(), Some(Subject::Issue));
}

#[test]
fn works_out_when_it_comes_next() {
    let next = |when: When| when.next(&noon());
    assert_eq!(next(first_schedule()), Some(at(30, 9, 0)));
    assert_eq!(next(When::weekly(&[2], "14:00")), Some(at(29, 14, 0)));
    assert_eq!(next(When::weekly(&[2], "09:00")), Some(at(36, 9, 0)));
    assert_eq!(next(When::Hour { minute: 30 }), Some(at(29, 12, 30)));
    assert_eq!(next(When::Hour { minute: 0 }), Some(at(29, 13, 0)));
    assert_eq!(next(When::weekly(&[], "09:00")), Some(noon()));
}

#[test]
fn says_when_it_runs_next_and_when_a_run_was() {
    let next = |day, hour, minute| next_words(&at(day, hour, minute), &noon());
    assert_eq!(next(29, 14, 0), "today at 14:00");
    assert_eq!(next(29, 22, 5), "tonight at 22:05");
    assert_eq!(next(30, 2, 0), "tonight at 2:00");
    assert_eq!(next(30, 9, 0), "tomorrow at 9:00");
    assert_eq!(next(32, 16, 0), "on Friday at 16:00");
    assert_eq!(next(40, 9, 0), "on 10 Oct at 9:00");
    assert_eq!(
        next_short(&iso(&at(30, 9, 0)), &noon()),
        "Next tomorrow 9:00"
    );
    let was = |day, hour, minute| run_at(&iso(&at(day, hour, minute)), &noon());
    assert_eq!(was(29, 9, 2), "Today 9:02");
    assert_eq!(was(28, 9, 0), "Yesterday 9:00");
    assert_eq!(was(25, 16, 0), "Fri 16:00");
    assert_eq!(was(10, 9, 0), "10 Sept 9:00");
}

/* ---- what came of a run ---- */

#[test]
fn says_what_came_of_a_run() {
    let said = |over| run_words(&run(over));
    assert_eq!(said(json!({})), "Review #264");
    assert_eq!(
        said(json!({ "subject": null, "task": null })),
        "Made something"
    );
    assert_eq!(
        said(json!({ "reason": "Its lead ran on another plan." })),
        "Review #264 · Its lead ran on another plan."
    );
    assert_eq!(said(json!({ "state": "nothing" })), "Nothing to do");
    assert_eq!(
        said(json!({ "state": "failed", "reason": "GitHub didn’t answer" })),
        "GitHub didn’t answer"
    );
    assert_eq!(said(json!({ "state": "running" })), "Running · Review #264");
    assert_eq!(said(json!({ "state": "starting" })), "Starting");
}

/* ---- where it stands ---- */

#[test]
fn a_blocked_task_needs_the_person_even_after_a_newer_slot_was_skipped() {
    let waiting = json!({
        "id": "occ2", "at": "2026-09-29T07:02:00.000Z", "dueAt": "2026-09-29T07:00:00.000Z", "cause": "schedule",
        "state": "running", "subject": null, "reason": null,
        "task": { "id": "t1", "threadId": "th1", "title": "Review #264", "needsYou": true },
    });
    let skipped = with(waiting.clone(), json!({ "state": "skipped", "task": null }));
    let one = summary(json!({ "latest": [skipped, waiting] }));
    let when = When::from(&one.schedule);
    let standing = standing_of(stands(&one, &when, false), &noon());
    assert_eq!((standing.tone, standing.dot), (Tone::Yours, Dot::Yours));
    assert_eq!(mark_of(&one.latest[1], &noon()).state, RunState::NeedsYou);
    assert_eq!(run_words(&one.latest[1]), "Needs you · Review #264");
    assert!(needs_you(&[one]));
}

#[test]
fn stands_where_it_is() {
    let when = first_schedule();
    let standing = |over: Value, all_paused| {
        let one = summary(over);
        standing_of(stands(&one, &when, all_paused), &noon())
    };
    assert_eq!(
        standing(json!({ "state": "proposed" }), false).words,
        "Off until you turn it on"
    );
    let itself = standing(json!({ "state": "paused", "pausedBy": "itself" }), false);
    assert_eq!((itself.tone, itself.paused), (Tone::Yours, true));
    assert_eq!(
        standing(json!({ "state": "paused", "pausedBy": "person" }), false).tone,
        Tone::Paused
    );
    assert_eq!(standing(json!({}), true).status, "All paused");
    let next = standing(json!({ "nextAt": iso(&at(30, 9, 0)) }), false);
    assert_eq!(next.words, "Next tomorrow 9:00");
    assert_eq!(next.status, "Runs next tomorrow at 9:00");
    assert_eq!(standing(json!({}), false).words, "On");
    let one = summary(json!({}));
    let watching = When::on("checksFailed");
    assert_eq!(
        standing_of(stands(&one, &watching, false), &noon()).words,
        "Watching"
    );
}

#[test]
fn lists_the_one_that_paused_itself_first_and_none_deleted() {
    let all = [
        summary(json!({})),
        summary(json!({ "id": "auto3", "state": "deleted" })),
        summary(json!({ "id": "auto2", "state": "paused", "pausedBy": "itself" })),
    ];
    let ids: Vec<_> = in_order(&all).iter().map(|one| one.id.as_str()).collect();
    assert_eq!(ids, ["auto2", "auto1"]);
    assert!(needs_you(&all) && !needs_you(&all[..2]));
}

/* ---- what each run does ---- */

fn step(agent: &str, effort: Option<&str>) -> AutomationStep {
    AutomationStep {
        agent_id: agent.to_owned(),
        model: None,
        effort: Some(effort.map(str::to_owned)),
        extra: Default::default(),
    }
}

#[test]
fn ends_as_the_menu_says_keeping_a_tasks_reviewer() {
    let reviewed = task(Some(step("codex", None)), None);
    let review = review_work(ReviewOptions::default());
    assert_eq!(ends_value_of(&reviewed), "none");
    assert_eq!(
        work_of("ready", &reviewed),
        task(Some(step("codex", None)), Some(AutomationEnd2::Ready))
    );
    assert_eq!(work_of("none", &review), first_work());
    assert_eq!(work_of("review", &reviewed), review);
    let failing = When::on("checksFailed");
    assert_eq!(
        ends_words(&review, &first_schedule()),
        "Review each new pull request"
    );
    assert_eq!(ends_words(&review, &failing), "Review the pull request");
    assert!(ends_in_pull_request(&work_of("draft", &reviewed)));
    assert!(!ends_in_pull_request(&reviewed) && !ends_in_pull_request(&review));
    assert_eq!(ends_for(&failing).len(), 4);
    assert_eq!(ends_for(&When::labelled("is", "bug")).len(), 3);
}

#[test]
fn keeps_what_a_run_does_on_a_new_schedule_where_it_can() {
    let scoped = review_work(ReviewOptions {
        requested: true,
        pushes: true,
    });
    assert_eq!(work_on(&first_schedule(), &scoped), scoped);
    assert_eq!(work_on(&When::on("pullRequestOpened"), &scoped), scoped);
    let failing = work_on(&When::on("checksFailed"), &scoped);
    assert!(matches!(failing, AutomationWork::Review(_)));
    assert_eq!(review_options(&failing), ReviewOptions::default());
    assert_eq!(work_on(&When::on("branchPushed"), &scoped), first_work());
}

#[test]
fn tells_leads_apart() {
    let lead = step("claude-code", None);
    let unsaid = AutomationStep {
        effort: None,
        ..lead.clone()
    };
    assert!(same_step(Some(&lead), Some(&unsaid)));
    assert!(!same_step(
        Some(&lead),
        Some(&step("claude-code", Some("high")))
    ));
    assert!(!same_step(Some(&lead), None) && same_step(None, None));
}

#[test]
fn says_what_each_limit_was_where_the_coordinator_changed_it() {
    let moved = |now: Value, was: Value| {
        changed_limit_words(&definition(now), &definition(was))
            .into_iter()
            .filter_map(|(name, said, was)| Some((name, said, was?)))
            .collect::<Vec<_>>()
    };
    let limit = |name: &str, said: &str, was: &str| (name.into(), said.into(), was.into());
    assert_eq!(moved(json!({}), json!({})), []);
    assert_eq!(
        moved(json!({ "minutes": 120 }), json!({})),
        [limit("Stops after", "2 hours", "45 minutes")]
    );
    let wider = json!({ "work": { "kind": "review", "newPushes": true } });
    let task = json!({ "work": { "kind": "task", "review": null, "end": null } });
    let asked = json!({ "work": { "kind": "review", "reviewRequested": true } });
    assert_eq!(
        moved(wider.clone(), asked),
        [
            limit(
                "Pull requests to review",
                "Every pull request",
                "Only those that ask for my review"
            ),
            limit("Review new pushes", "On", "Off"),
        ]
    );
    assert_eq!(
        moved(wider.clone(), task.clone()),
        [limit("Review new pushes", "On", "Off")]
    );
    assert_eq!(moved(task, wider), []);
}

#[test]
fn says_its_limits() {
    assert_eq!(limit_words(&definition(json!({}))).len(), 7);
    let change = definition(json!({
        "work": { "kind": "task", "review": null, "end": "draft" },
        "allowEverything": false, "minutes": 90, "late": "skip",
    }));
    let said = limit_words(&change);
    assert_eq!(said[1].1, "1½ hours");
    assert_eq!(said[2].1, "Skip it, and wait for the next time");
    assert_eq!(said[5].1, "Five at most");
    // One that runs as something happens has nothing to say of the computer asleep.
    let opened = definition(json!({ "schedule": { "every": "pullRequestOpened" } }));
    assert_eq!(limit_words(&opened).len(), 6);
    let failing = definition(json!({ "schedule": { "every": "checksFailed" } }));
    assert_eq!(limit_words(&failing).len(), 4);
    assert_eq!(minute_choices(45).len(), 5);
    assert_eq!(
        minute_choices(240).last(),
        Some(&("240".to_owned(), "4 hours".to_owned()))
    );
}

/* ---- the view models ---- */

fn view(over: Value) -> Value {
    json!({
        "cursor": 1,
        "automation": with(
            summary_json(json!({ "allPaused": false, "postsReviews": false, "runs": [], "definition": definition_json(json!({})) })),
            over,
        ),
    })
}

#[test]
fn a_page_shows_each_press_at_once_and_goes_back_where_it_didnt_hold() {
    let opened = opened();
    opened
        .calls
        .answer("GetAutomation", |_| Ok(view(json!({}))));
    opened.calls.refuse(
        "PauseAutomation",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let model = AutomationModel::new(opened.workspace.clone(), "auto1", &opened.scope);
    opened.runtime.run();
    model.pause();
    let state = || model.view().expect("read").state.as_str().to_owned();
    assert_eq!(state(), "paused");
    assert!(model.pending());
    opened.runtime.run();
    assert_eq!(state(), "on", "what the runtime kept is read again");
    assert!(model.error().is_some() && !model.pending());
}

#[test]
fn a_change_is_the_whole_definition_again_and_a_reviews_choices_hold() {
    let opened = opened();
    opened
        .calls
        .answer("GetAutomation", |_| Ok(view(json!({}))));
    opened.calls.hold("ChangeAutomation");
    opened.calls.accept("ChangeAutomation");
    let model = AutomationModel::new(opened.workspace.clone(), "auto1", &opened.scope);
    opened.runtime.run();
    let mut next = known_definition(&model.view().expect("read").definition).expect("one it knows");
    next.name = "Evening review".to_owned();
    next.work = review_work(ReviewOptions {
        requested: true,
        pushes: false,
    });
    model.change(next);
    let shown = model.view().expect("read");
    assert_eq!(shown.name, "Evening review");
    assert!(review_options(&shown.definition.work).requested);
    opened.runtime.run();
    let made = &opened.calls.made_of("ChangeAutomation")[0]["definition"];
    assert_eq!(made["name"], "Evening review");
    assert_eq!(made["schedule"]["every"], "week");
    opened.calls.let_go("ChangeAutomation");
    opened.runtime.run();
    assert!(
        !review_options(&model.view().expect("read").definition.work).requested,
        "read back, it is as kept"
    );
}

/// Off yet, on each pull request opened, narrowed as it is turned on.
fn narrowing() -> (support::Opened, std::rc::Rc<AutomationModel>) {
    let opened = opened();
    opened.calls.answer("GetAutomation", |_| {
        let on = json!({ "schedule": { "every": "pullRequestOpened" } });
        let over = json!({ "state": "proposed", "revision": 1, "definition": definition_json(on) });
        Ok(view(over))
    });
    let model = AutomationModel::new(opened.workspace.clone(), "auto1", &opened.scope);
    opened.runtime.run();
    (opened, model)
}

fn narrow(model: &AutomationModel) {
    let mut next = known_definition(&model.view().expect("read").definition).expect("one it knows");
    let fix = Filter::read("title", "contains", "fix").expect("a filter");
    next.schedule = (When::on("pullRequestOpened").narrowed(&[fix]).schedule()).expect("sent");
    model.change(next);
}

#[test]
fn turned_on_as_it_is_changed_it_waits_for_the_change_and_turns_on_what_it_made() {
    let (opened, model) = narrowing();
    opened.calls.hold("ChangeAutomation");
    opened.calls.accept("ChangeAutomation");
    opened.calls.accept("TurnOnAutomation");
    narrow(&model);
    assert!(!model.pending(), "a change holds nothing");
    model.turn_on();
    assert!(model.pending());
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("ChangeAutomation").len(), 1);
    assert_eq!(opened.calls.made_of("TurnOnAutomation").len(), 0);
    opened.calls.let_go("ChangeAutomation");
    opened.runtime.run();
    // By the definition its own change made, not the one it was.
    assert_eq!(opened.calls.made_of("TurnOnAutomation")[0]["revision"], 2);
}

#[test]
fn it_isnt_turned_on_where_the_change_made_in_the_same_press_couldnt_be_kept() {
    let (opened, model) = narrowing();
    opened.calls.refuse(
        "ChangeAutomation",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    opened.calls.accept("TurnOnAutomation");
    narrow(&model);
    model.turn_on();
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("TurnOnAutomation").len(), 0);
    assert!(model.error().is_some() && !model.pending());
}

#[test]
fn the_tab_drops_one_and_pauses_all_at_once() {
    let opened = opened();
    opened.calls.answer("GetAutomations", |_| {
        Ok(json!({ "cursor": 1, "allPaused": false, "automations": [summary_json(json!({}))] }))
    });
    opened.calls.refuse(
        "DeleteAutomation",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    opened.calls.hold("SetAutomationsPaused");
    opened.calls.accept("SetAutomationsPaused");
    let model = AutomationsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    model.remove("auto1");
    assert_eq!(model.automations().map(|all| all.len()), Some(0));
    opened.runtime.run();
    assert_eq!(model.automations().map(|all| all.len()), Some(1));
    assert!(model.error().is_some());
    model.set_all_paused(true);
    assert!(model.all_paused());
}

#[test]
fn a_new_one_starts_blank_or_from_a_starter_and_is_made() {
    let opened = opened();
    opened
        .calls
        .answer("MakeAutomation", |_| Ok(json!({ "automationId": "auto9" })));
    let blank = new_definition(
        step("codex", None),
        None,
        Some("Europe/Budapest".to_owned()),
    );
    assert_eq!((blank.minutes, blank.allow_everything), (45, true));
    assert!(When::from(&blank.schedule).same(&first_schedule()));
    let all = starters();
    let from = new_definition(step("codex", None), all.get(1), None);
    assert_eq!(from.name, all[1].name);
    let model = NewAutomationModel::new(
        opened.workspace.clone(),
        "p1",
        althar_contract::AutomationDefinition {
            name: " Nightly ".to_owned(),
            ..blank
        },
        &opened.scope,
    );
    let made = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let heard = made.clone();
    model.make(true, move |id| *heard.borrow_mut() = id);
    assert!(model.pending());
    opened.runtime.run();
    assert_eq!(*made.borrow(), "auto9");
    let sent = &opened.calls.made_of("MakeAutomation")[0];
    assert_eq!(sent["definition"]["name"], "Nightly");
    assert_eq!(sent["on"], true);
}

#[test]
fn is_led_by_the_latest_planned_lead_whose_agent_can_work() {
    let agent = |id: &str| -> AgentStatus {
        serde_json::from_value(json!({
            "id": id, "name": id, "accounts": [], "addsAccounts": true, "download": null, "guide": null,
            "installed": true, "kept": false, "login": "", "problem": null, "signIn": "signed_in", "version": null,
            "ways": [],
        }))
        .unwrap_or_else(|error| panic!("an agent: {error}"))
    };
    let agents = [agent("claude-code"), agent("codex")];
    let led =
        |planned: &[AutomationStep], agents: &[AgentStatus]| usual_lead(planned, agents).agent_id;
    let planned = [step("codex", None), step("gone", None)];
    assert_eq!(led(&planned, &agents), "codex");
    assert_eq!(led(&[], &agents), "claude-code");
    assert_eq!(led(&[], &[]), "claude-code");
}

#[test]
fn a_name_that_didnt_hold_is_there_again_to_send_and_another_change_isnt() {
    let opened = opened();
    opened
        .calls
        .answer("GetAutomation", |_| Ok(view(json!({}))));
    opened.calls.refuse(
        "ChangeAutomation",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let model = AutomationModel::new(opened.workspace.clone(), "auto1", &opened.scope);
    opened.runtime.run();
    let was = known_definition(&model.view().expect("read").definition).expect("one it knows");
    let mut next = was.clone();
    next.prompt = "Look at every one.".to_owned();
    model.change(next);
    opened.runtime.run();
    assert_eq!(model.name_unsent(), None);
    let mut next = was;
    next.name = "Evening review".to_owned();
    model.change(next);
    opened.runtime.run();
    assert_ne!(model.view().expect("read").name, "Evening review");
    assert_eq!(model.name_unsent().as_deref(), Some("Evening review"));
}

#[test]
fn a_prompt_that_didnt_hold_is_there_again_to_edit() {
    let opened = opened();
    opened
        .calls
        .answer("GetAutomation", |_| Ok(view(json!({}))));
    opened.calls.refuse(
        "ChangeAutomation",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let model = AutomationModel::new(opened.workspace.clone(), "auto1", &opened.scope);
    opened.runtime.run();
    let mut next = known_definition(&model.view().expect("read").definition).expect("one it knows");
    next.prompt = "Look at every one, and say what is missing.".to_owned();
    model.change(next.clone());
    assert_eq!(model.prompt_unsent(), None, "on its way");
    opened.runtime.run();
    assert_eq!(model.prompt_unsent(), Some(next.prompt.clone()));
    assert_eq!(model.name_unsent(), None);
    opened.calls.accept("ChangeAutomation");
    model.change(next);
    opened.runtime.run();
    assert_eq!(model.prompt_unsent(), None);
}

#[test]
fn a_press_refused_says_so_whatever_was_changed_since() {
    let opened = opened();
    opened
        .calls
        .answer("GetAutomation", |_| Ok(view(json!({ "state": "paused" }))));
    opened.calls.hold("RunAutomationNow");
    opened.calls.refuse(
        "RunAutomationNow",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    opened.calls.accept("ChangeAutomation");
    let model = AutomationModel::new(opened.workspace.clone(), "auto1", &opened.scope);
    opened.runtime.run();
    model.run_now();
    opened.runtime.run();
    let mut next = known_definition(&model.view().expect("read").definition).expect("one it knows");
    next.minutes = 90;
    model.change(next);
    opened.runtime.run();
    assert!(
        model.pending(),
        "still being asked, though the change is made"
    );
    assert!(opened.calls.let_go("RunAutomationNow"));
    opened.runtime.run();
    assert!(model.error().is_some() && !model.pending());
}
