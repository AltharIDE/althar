//! What starts an automation, on a clock the test holds and in a time zone it names: once for each of its times, whatever the
//! computer slept through, its clock did or was changed. Its project has no repository a task could work in, so each run is
//! kept as it began and no agent starts: a task's start is held by the scenarios (packages/runtime-conformance).

#![cfg(all(unix, feature = "testing"))]

mod support;

use std::path::Path;

use althar_kit::js::date_parse;
use althar_kit::time::stagger_of;
use serde_json::{Value, json};
use support::{Window, profile, start_with, store};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

fn ones(kind: &str) -> String {
    format!("{kind}_{}", "1".repeat(32))
}

fn at(iso: &str) -> i64 {
    date_parse(iso).unwrap()
}

/// Every day at a time.
fn daily(time: &str) -> Value {
    json!({ "every": "week", "days": [1, 2, 3, 4, 5, 6, 7], "at": time })
}

/// An automation on since `since`, in a project of its own.
fn seeded(profile: &Path, since: &str, schedule: Value, late: &str) {
    let (project, person, device) = (ones("proj"), ones("act"), ones("dev"));
    let id = ones("auto");
    let parts = json!({
        "schedule": schedule, "zone": "UTC", "lead": { "agentId": "codex", "model": null },
        "work": { "kind": "task", "review": null, "end": null }, "allowEverything": true, "minutes": 45, "late": late,
    });
    let rows = format!(
        "INSERT INTO projects (id, slug, name, created_by_actor_id, created_at) VALUES ('{project}', 'shop', 'Shop', '{person}', '{since}');
         INSERT INTO automations (id, project_id, device_id, state, definition, since, made_by_actor_id, created_at, updated_at)
           VALUES ('{id}', '{project}', '{device}', 'on', 1, '{since}', '{person}', '{since}', '{since}');
         INSERT INTO automation_definitions (automation_id, project_id, number, name, prompt, parts, made_by_actor_id, made_at)
           VALUES ('{id}', '{project}', 1, 'Release notes', 'Write them.', '{parts}', '{person}', '{since}');"
    );
    store(profile).execute_batch(&rows).unwrap();
}

/// The runtime open at a time, in a zone.
struct Open {
    window: Window,
    now: i64,
}

fn open(profile: &Path, now: i64, zone: &str) -> Open {
    let clock = althar_kit::clock::iso_of_millis(now);
    let control = json!({ "clock": clock, "ids": clock }).to_string();
    let environment = [
        ("ALTHAR_TEST_CONTROL", control.as_str()),
        ("ALTHAR_FAKE_AGENTS", "1"),
        ("TZ", zone),
    ];
    let mut app = start_with(profile, &environment);
    app.ready();
    let mut open = Open {
        window: Window::open(app),
        now,
    };
    open.settles();
    open
}

impl Open {
    fn settles(&mut self) {
        self.window.control(json!({ "do": "settle" }));
    }

    /// The clock goes on to `until`, a few minutes at a time, as a computer that is awake sees it.
    fn awake_until(&mut self, until: i64) {
        while self.now < until {
            self.goes((until - self.now).min(2 * MINUTE));
        }
    }

    /// And at once, as one that slept sees it.
    fn goes(&mut self, ms: i64) {
        self.now += ms;
        self.window.control(json!({ "do": "advance", "ms": ms }));
        self.settles();
    }
}

/// Its runs, each its slot, and whether it was missed or began.
fn runs(profile: &Path) -> Vec<(String, bool)> {
    let connection = store(profile);
    let sql = "SELECT slot, state = 'missed' FROM automation_occurrences ORDER BY rowid";
    let mut read = connection.prepare(sql).unwrap();
    let runs = read.query_map([], |row| Ok((row.get(0)?, row.get(1)?)));
    runs.unwrap().map(Result::unwrap).collect()
}

fn ran(slot: &str) -> (String, bool) {
    (slot.to_owned(), false)
}

fn missed(slot: &str) -> (String, bool) {
    (slot.to_owned(), true)
}

/// The runs there were from `since` on, the computer awake a while from each of `wakes` and asleep between.
fn woken(since: &str, schedule: Value, zone: &str, wakes: &[&str]) -> Vec<(String, bool)> {
    let profile = profile();
    seeded(profile.path(), since, schedule, "once");
    let mut open = open(profile.path(), at(since), zone);
    for wake in wakes {
        open.goes(at(wake) - open.now);
        open.awake_until(at(wake) + 4 * MINUTE);
    }
    open.window.stop();
    runs(profile.path())
}

#[test]
fn a_time_runs_once_however_often_althar_opens() {
    let profile = profile();
    let profile = profile.path();
    seeded(profile, "2026-12-01T08:00:00.000Z", daily("09:00"), "once");
    let nine = at("2026-12-01T09:00:00.000Z") + stagger_of(&ones("auto"));
    // Its few minutes after nine aren't over.
    let mut one = open(profile, nine - 2 * MINUTE, "UTC");
    one.goes(MINUTE);
    assert_eq!(runs(profile), []);
    one.goes(2 * MINUTE);
    assert_eq!(runs(profile), [ran("2026-12-01T09:00")]);
    one.window.stop();
    let mut again = open(profile, nine + 5 * MINUTE, "UTC");
    again.awake_until(nine + 15 * MINUTE);
    again.window.stop();
    assert_eq!(runs(profile), [ran("2026-12-01T09:00")]);
}

#[test]
fn of_the_times_a_computer_slept_through_the_last_runs_once_it_has_settled_and_the_others_never() {
    let profile = profile();
    let profile = profile.path();
    seeded(profile, "2026-12-01T08:00:00.000Z", daily("09:00"), "once");
    let mut open = open(profile, at("2026-12-01T08:00:00.000Z"), "UTC");
    // Three days asleep, awake at eleven: today's is within its hours.
    open.goes(3 * 24 * HOUR + 3 * HOUR);
    assert_eq!(runs(profile), []);
    open.awake_until(open.now + 6 * MINUTE);
    assert_eq!(runs(profile), [ran("2026-12-04T09:00")]);
    // A day and half asleep, awake at half past eleven at night: today's is long over, and said to be missed.
    open.goes(24 * HOUR + 12 * HOUR + 30 * MINUTE);
    open.awake_until(open.now + 6 * MINUTE);
    open.window.stop();
    let missed_one = missed("2026-12-05T09:00");
    assert_eq!(runs(profile), [ran("2026-12-04T09:00"), missed_one]);
}

#[test]
fn a_time_slept_through_is_let_go_where_the_person_says_so() {
    let profile = profile();
    let profile = profile.path();
    seeded(profile, "2026-12-01T08:00:00.000Z", daily("09:00"), "skip");
    let mut open = open(profile, at("2026-12-01T10:00:00.000Z"), "UTC");
    open.awake_until(open.now + 6 * MINUTE);
    open.window.stop();
    assert_eq!(runs(profile), [missed("2026-12-01T09:00")]);
}

#[test]
fn a_time_before_it_was_turned_on_is_no_run_but_one_whose_minutes_are_to_come_is() {
    let stagger = stagger_of(&ones("auto"));
    let nine = at("2026-12-01T09:00:00.000Z");
    for (since, expected) in [
        (nine + stagger - MINUTE, vec![ran("2026-12-01T09:00")]),
        (nine + stagger + MINUTE, vec![]),
    ] {
        let profile = profile();
        let since_iso = althar_kit::clock::iso_of_millis(since);
        seeded(profile.path(), &since_iso, daily("09:00"), "once");
        let mut open = open(profile.path(), since, "UTC");
        open.awake_until(nine + stagger + 6 * MINUTE);
        open.window.stop();
        assert_eq!(runs(profile.path()), expected, "{since_iso}");
    }
}

#[test]
fn changed_or_paused_as_what_came_waits_for_the_computer_to_settle_it_is_said_to_be_missed() {
    let profile = profile();
    let profile = profile.path();
    seeded(profile, "2026-12-01T08:00:00.000Z", daily("09:00"), "once");
    let mut open = open(profile, at("2026-12-01T08:00:00.000Z"), "UTC");
    open.goes(3 * HOUR);
    let definition = json!({
        "name": "Release notes", "prompt": "Write them.", "schedule": daily("13:00"), "zone": "UTC",
        "lead": { "agentId": "codex", "model": null }, "work": { "kind": "task", "review": null, "end": null },
        "allowEverything": true, "minutes": 45, "late": "once",
    });
    let id = ones("auto");
    let changed = json!({ "automationId": id, "definition": definition });
    open.window.call("ChangeAutomation", changed).unwrap();
    open.settles();
    assert_eq!(runs(profile), [missed("2026-12-01T09:00")]);
    open.goes(3 * HOUR);
    let paused = json!({ "automationId": id });
    open.window.call("PauseAutomation", paused).unwrap();
    open.awake_until(open.now + 6 * MINUTE);
    open.window.stop();
    assert_eq!(
        runs(profile),
        [missed("2026-12-01T09:00"), missed("2026-12-01T13:00")]
    );
}

#[test]
fn an_hour_the_clocks_skip_or_repeat_runs_it_once() {
    // At 1:00 on the 28th of March the clocks go to 2:00: half past one comes as half past two does.
    let wakes = [
        "2027-03-28T01:15:00.000Z",
        "2027-03-28T01:45:00.000Z",
        "2027-03-28T02:45:00.000Z",
        "2027-03-29T00:45:00.000Z",
        "2027-03-29T01:45:00.000Z",
    ];
    let since = "2027-03-27T12:00:00.000Z";
    let forward = woken(since, daily("01:30"), "Europe/London", &wakes);
    let expected = [ran("2027-03-28T01:30"), ran("2027-03-29T01:30")];
    assert_eq!(forward, expected);
    // At 2:00 on the 25th of October they go back to 1:00: the first half past one is the one.
    let wakes = [
        "2026-10-25T00:45:00.000Z",
        "2026-10-25T01:45:00.000Z",
        "2026-10-26T01:45:00.000Z",
    ];
    let since = "2026-10-24T12:00:00.000Z";
    let back = woken(since, daily("01:30"), "Europe/London", &wakes);
    let expected = [ran("2026-10-25T01:30"), ran("2026-10-26T01:30")];
    assert_eq!(back, expected);
}

#[test]
fn every_day_runs_through_the_ends_of_months_and_years() {
    let evenings = |days: &[&str]| {
        let wakes: Vec<String> = days
            .iter()
            .map(|day| format!("{day}T23:45:00.000Z"))
            .collect();
        let wakes: Vec<&str> = wakes.iter().map(String::as_str).collect();
        let since = wakes[0].replace("T23:45", "T12:00");
        let ran: Vec<_> = days
            .iter()
            .map(|day| ran(&format!("{day}T23:30")))
            .collect();
        assert_eq!(woken(&since, daily("23:30"), "UTC", &wakes), ran);
    };
    evenings(&["2028-02-28", "2028-02-29", "2028-03-01"]);
    evenings(&["2026-12-30", "2026-12-31", "2027-01-01"]);
    evenings(&["2027-04-29", "2027-04-30", "2027-05-01"]);
}

#[test]
fn a_time_is_where_the_computer_is() {
    // A Sunday in Auckland while it is still Saturday in UTC.
    let sunday = json!({ "every": "week", "days": [7], "at": "08:00" });
    let wakes = ["2026-12-05T19:15:00.000Z", "2026-12-06T08:15:00.000Z"];
    let there = woken(
        "2026-12-05T12:00:00.000Z",
        sunday,
        "Pacific/Auckland",
        &wakes,
    );
    assert_eq!(there, [ran("2026-12-06T08:00")]);
}

#[test]
fn a_run_left_starting_ends_once_and_starts_nothing_paused_since() {
    let since = "2026-12-01T08:00:00.000Z";
    let left = |then: &str| {
        let profile = profile();
        seeded(profile.path(), since, daily("09:00"), "once");
        let (run, project, id) = (ones("occ"), ones("proj"), ones("auto"));
        let slot = at("2026-12-01T09:00:00.000Z");
        let due = althar_kit::clock::iso_of_millis(slot);
        let fired = althar_kit::clock::iso_of_millis(slot + stagger_of(&id));
        let rows = format!(
            "INSERT INTO automation_occurrences (id, project_id, automation_id, definition, cause, slot, state, due_at, fired_at)
               VALUES ('{run}', '{project}', '{id}', 1, 'schedule', '2026-12-01T09:00', 'starting', '{due}', '{fired}'); {then}"
        );
        store(profile.path()).execute_batch(&rows).unwrap();
        let now = slot + stagger_of(&id) + MINUTE;
        let mut open = open(profile.path(), now, "UTC");
        open.awake_until(now + 6 * MINUTE);
        open.window.stop();
        assert_eq!(runs(profile.path()), [ran("2026-12-01T09:00")]);
        let sql = "SELECT state, coalesce(reason, '') FROM automation_occurrences";
        let read = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
        let ended: (String, String) = store(profile.path()).query_row(sql, [], read).unwrap();
        ended
    };
    let (state, reason) = left("");
    let tried = "Althar couldn’t start its task.";
    assert_eq!((state.as_str(), reason.as_str()), ("failed", tried));
    let (state, reason) = left("UPDATE automations SET state = 'paused', paused_by = 'person'");
    let stopped = "Althar stopped before its task started.";
    assert_eq!((state.as_str(), reason.as_str()), ("failed", stopped));
}

#[test]
fn a_run_of_one_that_is_gone_ends_as_the_third_that_failed_and_pauses_nothing() {
    let since = "2026-12-01T08:00:00.000Z";
    let (project, id) = (ones("proj"), ones("auto"));
    let ended = |then: &str| {
        let profile = profile();
        seeded(profile.path(), since, daily("09:00"), "once");
        let run = |digit: &str, slot: &str, state: &str| {
            let ended = (state == "failed").then(|| format!("'{slot}:00.000Z'"));
            let ended = ended.unwrap_or_else(|| "NULL".to_owned());
            format!(
                "INSERT INTO automation_occurrences (id, project_id, automation_id, definition, cause, slot, state, due_at, fired_at, ended_at)
                   VALUES ('occ_{}', '{project}', '{id}', 1, 'schedule', '{slot}', '{state}', '{slot}:00.000Z', '{slot}:00.000Z', {ended});",
                digit.repeat(32)
            )
        };
        let rows = [
            run("1", "2026-11-29T09:00", "failed"),
            run("2", "2026-11-30T09:00", "failed"),
            run("3", "2026-12-01T09:00", "starting"),
            then.to_owned(),
        ];
        store(profile.path()).execute_batch(&rows.concat()).unwrap();
        let mut open = open(profile.path(), at("2026-12-01T09:10:00.000Z"), "UTC");
        open.awake_until(at("2026-12-01T09:16:00.000Z"));
        open.window.stop();
        let sql = "SELECT o.state, o.reason, a.state FROM automation_occurrences o JOIN automations a ON a.id = o.automation_id
            WHERE o.slot = '2026-12-01T09:00'";
        let read = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
        let ended: (String, Option<String>, String) =
            store(profile.path()).query_row(sql, [], read).unwrap();
        ended
    };
    let stopped = Some("Althar stopped before its task started.".to_owned());
    let failed = |stands: &str| ("failed".to_owned(), stopped.clone(), stands.to_owned());
    assert_eq!(
        ended("UPDATE automations SET state = 'deleted'"),
        failed("deleted")
    );
    let archived = format!("UPDATE projects SET archived_at = '{since}'");
    assert_eq!(ended(&archived), failed("on"));
    // One that is there pauses itself, as its third.
    let tried = Some("Althar couldn’t start its task.".to_owned());
    assert_eq!(ended(""), ("failed".to_owned(), tried, "paused".to_owned()));
}
