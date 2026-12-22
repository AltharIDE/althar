//! What every part says about an automation (`automationWords.test.ts`).

use althar_contract::{
    AutomationRun, AutomationStep, AutomationWork, HeardAutomationDefinition,
    HeardAutomationSummary, HeardSchedule, ThreadItem,
};
use althar_window::features::automations::lead::usual_lead;
use althar_window::features::automations::model::blank_definition;
use althar_window::features::automations::words::*;
use althar_window::shared::words::device;
use jiff::ZonedDateTime;
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

/// On this computer's clock, here Budapest's: a day of September 2026.
fn local(day: i64, hours: i8, minutes: i8) -> ZonedDateTime {
    date(2026, 9, 1)
        .at(hours, minutes, 0, 0)
        .checked_add(jiff::Span::new().days(day - 1))
        .expect("a day")
        .to_zoned_datetime(TimeZone::get("Europe/Budapest").expect("a zone"))
        .expect("a time")
}

fn iso(at: &ZonedDateTime) -> String {
    at.timestamp().to_string()
}

/// Tuesday 29 September 2026, at noon.
fn noon() -> Now {
    Now(local(29, 12, 0))
}

fn read<T: serde::de::DeserializeOwned>(wire: Value) -> T {
    serde_json::from_value(wire).expect("what the contract reads")
}

fn week(days: &[i64], at: &str) -> HeardSchedule {
    read(json!({ "every": "week", "days": days, "at": at }))
}

fn hour(minute: i64) -> HeardSchedule {
    read(json!({ "every": "hour", "minute": minute }))
}

fn first() -> HeardSchedule {
    week(&[1, 2, 3, 4, 5], "09:00")
}

fn unknown() -> HeardSchedule {
    read(json!({ "every": "moon" }))
}

/// What the contract has, with some of it as the test says.
fn with(mut base: Value, over: Value) -> Value {
    let all = base.as_object_mut().expect("an object");
    all.extend(over.as_object().expect("an object").clone());
    base
}

fn definition(over: Value) -> HeardAutomationDefinition {
    read(with(
        json!({
            "name": "Morning review", "prompt": "Review the pull requests opened since yesterday by anyone but me.",
            "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" }, "zone": "Europe/London",
            "lead": { "agentId": "claude-code", "model": null, "effort": null }, "work": { "kind": "review" },
            "allowEverything": true, "minutes": 45, "late": "once",
        }),
        over,
    ))
}

fn run_wire(over: Value) -> Value {
    with(
        json!({
            "id": "occ1", "cause": "schedule", "state": "made", "dueAt": "2026-09-29T09:00:00.000Z",
            "at": "2026-09-29T09:02:00.000Z", "subject": "Review #264", "reason": null,
            "task": { "id": "t9", "threadId": "th9", "title": "Review #264" },
        }),
        over,
    )
}

fn run(over: Value) -> AutomationRun {
    read(run_wire(over))
}

fn summary(over: Value) -> HeardAutomationSummary {
    read(with(
        json!({
            "id": "auto1", "projectId": "p1", "name": "Morning review", "prompt": "Review.",
            "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" }, "work": "review", "state": "on",
            "pausedBy": null, "pauseReason": null, "nextAt": iso(&local(30, 9, 0)), "latest": [run_wire(json!({}))],
        }),
        over,
    ))
}

fn work(wire: Value) -> AutomationWork {
    read(wire)
}

fn values(choices: &[Choice]) -> Vec<&str> {
    choices.iter().map(|choice| choice.value.as_str()).collect()
}

/* ---- when an automation runs, in words ---- */

#[test]
fn names_a_preset_as_the_menu_does_and_any_other_schedule_as_the_coordinator_says_it() {
    for (schedule, said) in [
        (week(&[7, 1, 2, 3, 4, 5, 6], "02:00"), "Every night at 2:00"),
        (week(&[5, 1, 2, 3, 4], "09:00"), "Every weekday at 9:00"),
        (hour(0), "Every hour"),
        (hour(15), "Every hour at :15"),
        (
            week(&[2, 4], "22:30"),
            "Every Tuesday and Thursday at 22:30",
        ),
    ] {
        assert_eq!(when_words(&schedule), said);
    }
}

#[test]
fn offers_the_presets_and_the_schedule_it_is_on_where_it_is_none_of_them() {
    let presets: Vec<Choice> = when_choices(&week(&[1], "09:00"))
        .into_iter()
        .filter(|choice| choice.group.is_none())
        .collect();
    assert_eq!(
        values(&presets),
        ["weekdays", "daily", "monday", "friday", "nightly", "hourly"]
    );
    let own = week(&[6, 7], "10:00");
    assert_eq!(when_value_of(&own), "own");
    let choice = &when_choices(&own)[6];
    assert_eq!(
        (choice.value.as_str(), choice.label.as_str()),
        ("own", "Every weekend at 10:00")
    );
    assert_eq!(schedule_of("own", &own), own);
    assert_eq!(schedule_of("friday", &own), week(&[5], "16:00"));
}

#[test]
fn tells_schedules_apart_by_their_days_and_time_or_their_minute() {
    assert!(same_schedule(&hour(0), &hour(0)));
    assert!(!same_schedule(&hour(0), &hour(5)));
    assert!(!same_schedule(&hour(0), &week(&[1], "09:00")));
    assert!(!same_schedule(&week(&[1], "09:00"), &hour(0)));
    assert!(same_schedule(
        &week(&[2, 1], "09:00"),
        &week(&[1, 2], "09:00")
    ));
    assert!(!same_schedule(&week(&[1], "09:00"), &week(&[1], "10:00")));
}

#[test]
fn says_a_schedule_of_a_newer_kind_as_one_and_sends_back_no_definition_on_it() {
    let unknown = unknown();
    assert_eq!(when_words(&unknown), "A newer kind of schedule");
    assert_eq!(when_value_of(&unknown), "own");
    assert_eq!(when_choices(&unknown)[6].label, "A newer kind of schedule");
    // Two it doesn't know it can't tell apart; one it knows is another.
    assert!(same_schedule(&unknown, &unknown));
    assert!(!same_schedule(&unknown, &hour(0)));
    assert!(!same_schedule(&week(&[1], "09:00"), &unknown));
    let newer = HeardAutomationDefinition {
        schedule: unknown,
        ..definition(json!({}))
    };
    assert!(known_definition(&newer).is_none());
    let known = known_definition(&definition(json!({}))).expect("one it knows");
    assert_eq!(json!(known), json!(definition(json!({}))));
}

#[test]
fn offers_each_event_after_the_times_under_what_it_happens_to_and_labelled_last() {
    let events: Vec<Choice> = when_choices(&first())
        .into_iter()
        .filter(|choice| choice.group.is_some())
        .collect();
    let under = |group: &str| -> Vec<&str> {
        let in_group = events.iter().filter(|choice| choice.group == Some(group));
        in_group.map(|choice| choice.value.as_str()).collect()
    };
    assert_eq!(under("Pull requests").len(), 11);
    assert_eq!(
        under("Default branch"),
        ["branchPushed", "branchChecksFailed"]
    );
    assert_eq!(
        under("Issues"),
        ["issueOpened", "issueAssigned", "labelled"]
    );
    let last = events.last().expect("labelled");
    assert_eq!(last.label, "When an issue is labelled…");
    assert!(last.asks_label);
    let failing = on_event("checksFailed");
    assert_eq!(when_words(&failing), "When a pull request’s checks fail");
    assert_eq!(when_value_of(&failing), "checksFailed");
    assert_eq!(
        schedule_of("branchPushed", &first()),
        on_event("branchPushed")
    );
    assert!(same_schedule(&failing, &on_event("checksFailed")));
    assert!(!same_schedule(&failing, &on_event("branchChecksFailed")));
    assert!(!same_schedule(&failing, &first()));
    // Another time starts from every weekday at 9:00, as from one every hour.
    assert_eq!(time_of(&failing), (vec![1, 2, 3, 4, 5], "09:00".to_owned()));
}

#[test]
fn runs_on_an_issue_labelled_as_it_says_the_label_it_is_on_offered_before_labelled() {
    let bug = labelled_of(" bug ");
    assert_eq!(label_of(&bug), "bug");
    assert_eq!(label_of(&first()), "");
    assert_eq!(when_words(&bug), "When an issue is labelled “bug”");
    assert_eq!(when_value_of(&bug), "issueLabeled");
    let choices = when_choices(&bug);
    assert!(values(&choices).ends_with(&["issueLabeled", "labelled"]));
    assert!(!values(&when_choices(&first())).contains(&"issueLabeled"));
    // Chosen again, it stays on its label.
    assert_eq!(schedule_of("issueLabeled", &bug), bug);
    assert!(same_schedule(&bug, &labelled_of("bug")));
    assert!(!same_schedule(&bug, &labelled_of("docs")));
}

#[test]
fn marks_what_starts_it_and_knows_those_that_run_as_something_happens() {
    for (schedule, trigger, comes) in [
        (first(), Trigger::Time, false),
        (hour(0), Trigger::Time, false),
        (unknown(), Trigger::Time, false),
        (on_event("pullRequestOpened"), Trigger::PullRequests, true),
        (on_event("mentioned"), Trigger::PullRequests, true),
        (on_event("branchPushed"), Trigger::Branch, true),
        (on_event("issueAssigned"), Trigger::Issues, true),
        (labelled_of("bug"), Trigger::Issues, true),
    ] {
        assert_eq!(trigger_of(&schedule), trigger);
        assert_eq!(comes_in(&schedule), comes);
    }
}

#[test]
fn starts_another_time_from_the_schedule_s_own_and_makes_a_weekly_one() {
    assert_eq!(time_of(&week(&[3], "07:30")), (vec![3], "07:30".to_owned()));
    assert_eq!(time_of(&hour(0)), (vec![1, 2, 3, 4, 5], "09:00".to_owned()));
    assert_eq!(weekly_of(&[6, 9, 7], "08:00"), week(&[6, 7], "08:00"));
}

#[test]
fn works_out_when_a_schedule_comes_next() {
    let next = |schedule: HeardSchedule| next_slot(&schedule, &noon());
    assert_eq!(next(first()), Some(local(30, 9, 0)));
    assert_eq!(next(week(&[2], "14:00")), Some(local(29, 14, 0)));
    assert_eq!(next(week(&[2], "09:00")), Some(local(36, 9, 0)));
    assert_eq!(next(hour(30)), Some(local(29, 12, 30)));
    assert_eq!(next(hour(0)), Some(local(29, 13, 0)));
    // A schedule with no day it could run on stays where it is.
    assert_eq!(next(week(&[], "09:00")), Some(noon().0));
    assert_eq!(next(on_event("mentioned")), None);
}

#[test]
fn says_when_it_runs_next_as_a_sentence_reads_it() {
    let next = |at: ZonedDateTime| next_words(&at, &noon());
    assert_eq!(next(local(29, 14, 0)), "today at 14:00");
    assert_eq!(next(local(29, 22, 5)), "tonight at 22:05");
    assert_eq!(next(local(30, 2, 0)), "tonight at 2:00");
    assert_eq!(next(local(30, 9, 0)), "tomorrow at 9:00");
    assert_eq!(next(local(32, 16, 0)), "on Friday at 16:00");
    assert_eq!(next(local(40, 9, 0)), "on 10 Oct at 9:00");
    let short = |at: ZonedDateTime| next_short(&iso(&at), &noon());
    assert_eq!(short(local(30, 9, 0)), "Next tomorrow 9:00");
    assert_eq!(short(local(32, 16, 0)), "Next on Friday 16:00");
}

#[test]
fn says_when_a_run_was() {
    let was = |at: ZonedDateTime| run_at(&iso(&at), &noon());
    assert_eq!(was(local(29, 9, 2)), "Today 9:02");
    assert_eq!(was(local(28, 9, 0)), "Yesterday 9:00");
    assert_eq!(was(local(25, 16, 0)), "Fri 16:00");
    assert_eq!(was(local(10, 9, 0)), "10 Sep 9:00");
}

/* ---- what came of a run ---- */

#[test]
fn says_what_a_run_made_found_or_why_not_and_its_own_word_where_it_says_nothing() {
    let plan = "OpenCode Go refused its sign-in, so its lead ran on Claude Code.";
    let missed = format!("Missed while {} slept", device().the);
    for (over, said) in [
        (json!({}), "Review #264"),
        (json!({ "subject": null }), "Review #264"),
        (json!({ "subject": null, "task": null }), "Made something"),
        // A run that went to another plan says so after what it made, and whatever its ending.
        (
            json!({ "reason": plan }),
            &format!("Review #264 · {plan}") as &str,
        ),
        (
            json!({ "subject": null, "task": null, "reason": "Found 2 new pull requests; 1 more waits" }),
            "Found 2 new pull requests; 1 more waits",
        ),
        (
            json!({ "state": "nothing", "reason": "No new pull requests" }),
            "No new pull requests",
        ),
        (json!({ "state": "nothing" }), "Nothing to do"),
        (json!({ "state": "failed" }), "Failed"),
        (json!({ "state": "missed" }), &missed),
        (
            json!({ "state": "missed", "reason": "Althar was closed" }),
            "Althar was closed",
        ),
        (json!({ "state": "skipped" }), "Skipped"),
        (json!({ "state": "running" }), "Running · Review #264"),
        (
            json!({ "state": "running", "subject": null, "task": null }),
            "Running",
        ),
        (json!({ "state": "starting" }), "Starting"),
    ] {
        assert_eq!(run_words(&run(over)), said);
    }
}

#[test]
fn draws_each_run_as_the_kit_s_mark() {
    let mark = mark_of(&run(json!({ "at": iso(&local(29, 9, 2)) })), &noon());
    assert_eq!(
        mark,
        RunMark {
            id: "occ1".to_owned(),
            state: RunState::Made,
            at: "Today 9:02".to_owned(),
            words: "Review #264".to_owned(),
        }
    );
    let starting = mark_of(&run(json!({ "state": "starting" })), &noon());
    assert_eq!(starting.state, RunState::Starting);
}

/* ---- where an automation stands ---- */

fn waiting() -> Value {
    run_wire(json!({
        "state": "running", "task": { "id": "t9", "threadId": "th9", "title": "Review #264", "needsYou": true },
    }))
}

#[test]
fn shows_a_blocked_task_as_needing_the_person_even_after_a_newer_slot_was_skipped() {
    let skipped = run_wire(json!({ "state": "skipped", "task": null }));
    let one = summary(json!({ "latest": [skipped, waiting()] }));
    let stands = standing_of(&one, false, &noon());
    assert_eq!(
        (stands.tone, stands.paused, stands.dot),
        (Tone::Yours, false, Dot::Yours)
    );
    assert_eq!(stands.words, "Needs you");
    let waiting: AutomationRun = read(waiting());
    assert_eq!(mark_of(&waiting, &noon()).state, RunState::NeedsYou);
    assert_eq!(run_words(&waiting), "Needs you · Review #264");
    assert!(needs_you(&[one]));
    let working = summary(json!({ "latest": [run_wire(json!({ "state": "running" }))] }));
    assert_eq!(standing_of(&working, false, &noon()).tone, Tone::Live);
}

#[test]
fn is_off_paused_running_or_on_with_when_it_runs_next() {
    let stands = |over: Value, all_paused: bool| {
        let one = summary(over);
        let stands = standing_of(&one, all_paused, &noon());
        (stands.tone, stands.words, stands.status, stands.dot)
    };
    let same = |tone, words: &str, dot| (tone, words.to_owned(), words.to_owned(), dot);
    assert_eq!(
        stands(json!({ "state": "proposed" }), false),
        same(Tone::Quiet, "Off until you turn it on", Dot::Off)
    );
    assert_eq!(
        stands(json!({ "state": "paused", "pausedBy": "itself" }), false),
        same(Tone::Yours, "Paused itself", Dot::Yours)
    );
    assert_eq!(
        stands(json!({ "state": "paused", "pausedBy": "person" }), false),
        same(Tone::Paused, "Paused", Dot::Off)
    );
    assert_eq!(
        stands(json!({}), true),
        (
            Tone::Paused,
            "Paused".to_owned(),
            "All paused".to_owned(),
            Dot::Off
        )
    );
    let running = |state: &str, at: ZonedDateTime| json!({ "latest": [run_wire(json!({ "state": state, "at": iso(&at) }))] });
    assert_eq!(
        stands(running("running", local(29, 9, 21)), false),
        same(Tone::Live, "Running since 9:21", Dot::On)
    );
    assert_eq!(
        stands(running("starting", local(28, 23, 0)), false).1,
        "Running since Yesterday 23:00"
    );
    assert_eq!(
        stands(json!({}), false),
        (
            Tone::Quiet,
            "Next tomorrow 9:00".to_owned(),
            "Runs next tomorrow at 9:00".to_owned(),
            Dot::On
        )
    );
    assert_eq!(
        stands(json!({ "nextAt": null }), false),
        same(Tone::Quiet, "On", Dot::On)
    );
    // On as something happens, it has no next time: it watches for it.
    assert_eq!(
        stands(
            json!({ "nextAt": null, "schedule": { "every": "checksFailed" } }),
            false
        ),
        same(Tone::Quiet, "Watching", Dot::On)
    );
}

#[test]
fn lists_the_one_that_paused_itself_first_and_none_deleted() {
    let itself = json!({ "id": "auto2", "state": "paused", "pausedBy": "itself" });
    let all = [
        summary(json!({})),
        summary(json!({ "id": "auto3", "state": "deleted" })),
        summary(itself),
    ];
    let ids: Vec<String> = in_order(&all).into_iter().map(|one| one.id).collect();
    assert_eq!(ids, ["auto2", "auto1"]);
    assert!(needs_you(&all));
    let by_person = json!({ "state": "paused", "pausedBy": "person" });
    assert!(!needs_you(&[summary(json!({})), summary(by_person)]));
}

/* ---- what each run does ---- */

#[test]
fn ends_as_the_menu_says_keeping_a_task_s_reviewer() {
    let reviewer = json!({ "agentId": "codex", "model": null, "effort": null });
    let task =
        |review: Value, end: Value| work(json!({ "kind": "task", "review": review, "end": end }));
    let review = work(json!({ "kind": "review" }));
    let none = task(Value::Null, Value::Null);
    let draft = task(Value::Null, json!("draft"));
    assert_eq!(
        [&review, &none, &draft].map(ends_value_of),
        ["review", "none", "draft"]
    );
    assert_eq!(
        work_of("ready", &task(reviewer.clone(), Value::Null)),
        task(reviewer.clone(), json!("ready"))
    );
    assert_eq!(work_of("none", &review), none);
    assert_eq!(work_of("review", &task(reviewer, json!("draft"))), review);
    assert_eq!(
        ends_words(&none, &first()),
        format!("Nothing leaves {}", device().this)
    );
    assert_eq!(
        ends_words(&review, &first()),
        "Review each new pull request"
    );
    assert_eq!(
        ends_words(&review, &on_event("checksFailed")),
        "Review the pull request"
    );
    assert_eq!(
        [&draft, &none, &review].map(ends_in_pull_request),
        [true, false, false]
    );
}

#[test]
fn offers_a_review_where_a_run_can_be_one() {
    let all = ["none", "draft", "ready", "review"];
    for (schedule, offered) in [
        (first(), &all[..]),
        (on_event("pullRequestOpened"), &all[..]),
        (on_event("branchChecksFailed"), &all[..3]),
        (labelled_of("bug"), &all[..3]),
    ] {
        assert_eq!(values(&ends_for(&schedule)), offered);
    }
}

#[test]
fn keeps_what_a_run_does_on_a_new_schedule_where_it_can() {
    let scoped = work(json!({ "kind": "review", "reviewRequested": true, "newPushes": true }));
    let review = work(json!({ "kind": "review" }));
    let task = work(json!({ "kind": "task", "review": null, "end": "draft" }));
    assert_eq!(work_on(&first(), &scoped), scoped);
    assert_eq!(work_on(&on_event("pullRequestOpened"), &scoped), scoped);
    assert_eq!(work_on(&on_event("checksFailed"), &scoped), review);
    // On the default branch or an issue a run can only be a task: a new one's.
    assert_eq!(work_on(&on_event("branchPushed"), &scoped), first_work());
    assert_eq!(work_on(&labelled_of("bug"), &review), first_work());
    assert_eq!(work_on(&labelled_of("bug"), &task), task);
}

#[test]
fn tells_leads_apart_by_agent_model_and_effort() {
    let step = |wire: Value| -> AutomationStep { read(wire) };
    let lead = step(json!({ "agentId": "claude-code", "model": null, "effort": null }));
    let unsaid = step(json!({ "agentId": "claude-code", "model": null }));
    let harder = step(json!({ "agentId": "claude-code", "model": null, "effort": "high" }));
    assert!(same_step(Some(&lead), Some(&unsaid)));
    assert!(!same_step(Some(&lead), Some(&harder)));
    assert!(!same_step(Some(&lead), None));
    assert!(same_step(None, None));
}

#[test]
fn says_its_limits_in_words_with_its_pull_requests_where_it_opens_them() {
    let asleep = asleep();
    let names = |over: Value| -> Vec<String> {
        let limits = limit_words(&definition(over));
        limits.into_iter().map(|(name, _)| name).collect()
    };
    let scope = ["Pull requests to review", "Review new pushes"];
    let after = ["Agent places", "If it fails"];
    let every = ["Allow everything", "Stops after"];
    assert_eq!(
        names(json!({})),
        [&scope[..], &every, &[asleep.as_str()], &after].concat()
    );
    // One that runs as something happens finds what happened while the computer slept once it wakes.
    assert_eq!(
        names(json!({ "schedule": { "every": "pullRequestOpened" } })),
        [&scope[..], &every, &after].concat()
    );
    // A review of the one pull request something happened to has no choice of which, or of new pushes.
    assert_eq!(
        names(json!({ "schedule": { "every": "checksFailed" } })),
        [every, after].concat()
    );
    let said = |over: Value, name: &str| -> String {
        let limits = limit_words(&definition(over));
        let found = limits.into_iter().find(|(one, _)| one == name);
        found.expect("said").1
    };
    let change = json!({
        "work": { "kind": "task", "review": null, "end": "draft" }, "minutes": 90, "late": "skip",
    });
    assert_eq!(said(change.clone(), "Stops after"), "1½ hours");
    assert_eq!(
        said(change.clone(), &asleep),
        "Skip it, and wait for the next time"
    );
    assert_eq!(said(change, "Open pull requests"), "Five at most");
    assert_eq!(
        said(json!({}), "Pull requests to review"),
        "Every pull request"
    );
    assert_eq!(said(json!({}), "Review new pushes"), "Off");
    let chosen =
        json!({ "work": { "kind": "review", "reviewRequested": true, "newPushes": true } });
    assert_eq!(said(chosen.clone(), "Review new pushes"), "On");
    assert_eq!(
        said(chosen, "Pull requests to review"),
        "Only those that ask for my review"
    );
}

#[test]
fn offers_how_long_a_run_may_work_with_the_time_it_has_where_it_is_none_of_them() {
    let labels = |minutes: i64| -> Vec<String> {
        let choices = minute_choices(minutes);
        choices.into_iter().map(|choice| choice.label).collect()
    };
    assert_eq!(
        labels(45),
        [
            "15 minutes",
            "30 minutes",
            "45 minutes",
            "1½ hours",
            "2 hours"
        ]
    );
    assert!(labels(60).contains(&"1 hour".to_owned()));
    assert_eq!(labels(240).last().map(String::as_str), Some("4 hours"));
}

/* ---- a new automation ---- */

#[test]
fn starts_blank_with_every_limit_s_default_in_the_zone_it_is_made_in() {
    let lead = json!({ "agentId": "codex", "model": "gpt-5.2-codex", "effort": "high" });
    assert_eq!(
        json!(blank_definition(
            read(lead.clone()),
            Some("Europe/Budapest")
        )),
        json!({
            "name": "", "prompt": "", "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" },
            "zone": "Europe/Budapest", "lead": lead, "work": { "kind": "task", "review": null, "end": null },
            "allowEverything": true, "minutes": 45, "late": "once",
        })
    );
}

#[test]
fn is_led_by_the_first_agent_s_own_model_where_no_task_was_planned() {
    let items: Vec<ThreadItem> = Vec::new();
    assert_eq!(
        json!(usual_lead(&items, &[])),
        json!({ "agentId": "claude-code", "model": null, "effort": null })
    );
}
