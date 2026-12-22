//! Plan usage as the window shows it (`features/usage`, tests/renderer/features/usage/planUsage.test.tsx): the logic of
//! its cases. What the kit draws of it (the peek's rows, its buttons) is held by the kit's own tests and stories.

mod models_fixtures;
mod support;

use althar_contract::{
    ErrorCode, ErrorCodeNotFound, ModelRoom, PlanUsage, UsageWindow, UsageWindowKind,
};
use althar_window::features::usage::model::PlanModel;
use althar_window::features::usage::plan::{
    PlanAgent, Room, elapsed_of, limit_words, plan_of, room_of, window_name,
};
use althar_window::features::usage::sign_in_ending::{when_of, whose_of};
use althar_window::shared::models::agents::brand_of;
use althar_window::shared::words::clock;
use jiff::Timestamp;
use models_fixtures::models;
use serde_json::{Value, json};
use support::{Opened, opened};

const RESET: &str = "2026-10-15T15:00:00.000Z";
const WEEK: &str = "2026-10-19T09:00:00.000Z";
const SIGNED_OUT: &str = "Signed out. Sign in again to read usage.";
const NO_CONSOLE: &str = "OpenCode reads Go’s usage only through an OpenCode Console sign-in, and this account has none.";

fn at(iso: &str) -> Timestamp {
    iso.parse().unwrap()
}

fn now() -> Timestamp {
    at("2026-10-15T10:05:00.000Z")
}

fn over(base: &Value, extra: Value) -> Value {
    let mut base = base.clone();
    base.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    base
}

/// An account as the fixtures' `usageAccount` makes it.
fn account(extra: Value) -> Value {
    over(
        &json!({
            "agentId": "codex", "agentName": "Codex", "accountId": "acc_codex_work", "accountName": "work",
            "paidBy": "plan", "source": "agent", "observedAt": "2026-10-15T10:00:00.000Z", "plan": "pro",
            "windows": [window("five_hour", None, 60., Some(RESET))], "resetWindows": [], "fault": null,
            "noReading": null, "resetSince": false,
        }),
        extra,
    )
}

fn window(kind: &str, label: Option<&str>, used: f64, resets_at: Option<&str>) -> Value {
    json!({ "kind": kind, "label": label, "usedPercent": used, "resetsAt": resets_at })
}

fn usage(accounts: &[Value]) -> PlanUsage {
    serde_json::from_value(json!({ "accounts": accounts })).unwrap()
}

fn agents(accounts: &[Value], now: Timestamp) -> Vec<PlanAgent> {
    plan_of(Some(&usage(accounts)), now)
}

fn sign_in_again(message: &str) -> Value {
    json!({ "kind": "sign_in_again", "message": message })
}

fn codex_side() -> Value {
    account(json!({
        "accountId": "acc_codex_side", "accountName": "side",
        "windows": [window("five_hour", None, 21., Some(RESET)), window("weekly", None, 50., Some(WEEK))],
    }))
}

fn claude() -> Value {
    account(json!({
        "agentId": "claude-code", "agentName": "Claude Code", "accountId": "acc_claude", "accountName": "personal",
        "source": "endpoint",
        "windows": [window("five_hour", None, 97., Some(RESET)), window("weekly", Some("Opus"), 99., Some(WEEK))],
    }))
}

fn copilot() -> Value {
    account(json!({
        "agentId": "copilot", "agentName": "GitHub Copilot", "accountId": "acc_copilot", "accountName": "me",
        "source": null, "observedAt": null, "plan": null, "windows": [],
        "noReading": "Copilot shares no plan usage with other apps.",
    }))
}

/// Claude Code with its five hours nearly out until RESET, and 60% of its week left.
fn claude_both() -> Value {
    account(json!({
        "agentId": "claude-code", "agentName": "Claude Code", "accountId": "acc_claude", "accountName": "personal",
        "source": "acp_extension",
        "windows": [window("five_hour", None, 97., Some(RESET)), window("weekly", None, 40., Some(WEEK))],
    }))
}

fn claude_key() -> Value {
    account(json!({
        "agentId": "claude-code", "agentName": "Claude Code", "accountId": "acc_claude_key",
        "accountName": "gateway", "paidBy": "key", "source": null, "observedAt": null, "plan": null, "windows": [],
    }))
}

/// OpenCode with its Go plan, unread for want of a Console sign-in.
fn go_unread() -> Value {
    account(json!({
        "agentId": "opencode", "agentName": "OpenCode", "accountId": "acc_opencode", "plan": "OpenCode Go",
        "source": null, "observedAt": null, "windows": [], "noReading": NO_CONSOLE,
    }))
}

fn room(extra: Value) -> ModelRoom {
    serde_json::from_value(over(
        &json!({
            "agentId": "claude-code", "model": "opus", "accountId": "acc_claude", "accountName": "personal",
            "several": false, "leftPercent": 1, "resetsAt": WEEK, "kind": "weekly", "label": "Opus",
        }),
        extra,
    ))
    .unwrap()
}

fn has(left: f64, until: Option<String>, account: Option<&str>) -> Option<Option<Room>> {
    Some(Some(Room {
        left,
        until,
        account: account.map(str::to_owned),
    }))
}

#[test]
fn names_monthly_and_provider_defined_windows_and_keeps_an_unknown_reset_time_unknown() {
    assert_eq!(window_name(&UsageWindowKind::Monthly, None), "Month");
    assert_eq!(
        window_name(&UsageWindowKind::Other, Some("Credits")),
        "Credits"
    );
    assert_eq!(window_name(&UsageWindowKind::Other, None), "");
    let local = account(json!({
        "agentId": "local-agent", "agentName": "Local agent", "plan": "Local plan",
        "windows": [window("monthly", None, 20., None)],
    }));
    let read = agents(std::slice::from_ref(&local), now());
    let row = &read[0];
    assert_eq!(
        (row.id.as_str(), row.name.as_str()),
        ("local-agent", "Local agent")
    );
    assert_eq!((row.left, &row.until, row.brand), (80., &None, None));
    assert_eq!(row.accounts[0].windows[0].label, "Month");
    assert_eq!(row.accounts[0].windows[0].until, None);
    let rooms = [room(json!({
        "agentId": "local-agent", "model": "large", "leftPercent": 80, "resetsAt": null, "kind": "monthly",
        "label": null,
    }))];
    assert_eq!(
        room_of("local-agent:large", &rooms, Some(&usage(&[local])), now()),
        has(80., None, None)
    );
}

#[test]
fn keeps_an_unread_plan_connected_a_signed_out_one_stopped_and_an_expired_reading_unnumbered() {
    let local = account(json!({
        "agentId": "local-agent", "agentName": "Local agent", "plan": "Local plan",
        "windows": [window("monthly", None, 20., None)],
    }));
    let unread = over(
        &local,
        json!({ "windows": [], "noReading": "Not published yet." }),
    );
    let connected = &agents(std::slice::from_ref(&unread), now())[0];
    assert_eq!(connected.connected.as_deref(), Some("Connected"));
    assert_eq!(connected.left, 0.);
    let out = over(&local, json!({ "fault": sign_in_again("Sign in again.") }));
    let stopped = &agents(std::slice::from_ref(&out), now())[0];
    assert_eq!(stopped.stopped.as_deref(), Some("Signed out"));
    assert!(stopped.sign_in);
    let other = over(&unread, json!({ "accountId": "another" }));
    assert_eq!(
        agents(&[out, other], now())[0].connected.as_deref(),
        Some("Connected")
    );
    let reset = over(&unread, json!({ "resetSince": true }));
    assert_eq!(
        agents(&[reset], now())[0].unread.as_deref(),
        Some("Reset since last check")
    );
}

#[test]
fn names_a_window_as_a_row_does_and_as_a_sentence_does() {
    assert_eq!(window_name(&UsageWindowKind::FiveHour, None), "5 hours");
    assert_eq!(
        window_name(&UsageWindowKind::Weekly, Some("Opus")),
        "Opus week"
    );
    assert_eq!(
        window_name(&UsageWindowKind::Other, Some("Extra usage")),
        "Extra usage"
    );
    assert_eq!(
        limit_words(&UsageWindowKind::Weekly, Some("Opus")),
        "weekly Opus limit"
    );
    assert_eq!(
        limit_words(&UsageWindowKind::FiveHour, None),
        "five-hour limit"
    );
}

#[test]
fn gives_an_agent_the_room_of_its_account_with_the_most_least_room_first() {
    let read = agents(
        &[account(json!({})), codex_side(), claude(), copilot()],
        now(),
    );
    let said: Vec<_> = read
        .iter()
        .map(|agent| (agent.name.as_str(), agent.left, agent.account.as_deref()))
        .collect();
    // Work has 40% of its five hours, Side 50% of its week: work goes to Side.
    assert_eq!(
        said,
        [("Claude Code", 3., None), ("Codex", 50., Some("side"))]
    );
    assert_eq!(read[1].limit, "weekly limit");
    // Opened, the account work goes to first, then the rest tightest first, each named where there are several.
    let names: Vec<_> = read[1]
        .accounts
        .iter()
        .map(|account| account.name.as_deref())
        .collect();
    assert_eq!(names, [Some("side"), Some("work")]);
    // A model's own window is in the detail, not the agent's figure.
    let windows: Vec<_> = read[0].accounts[0]
        .windows
        .iter()
        .map(|window| (window.label.as_str(), window.left))
        .collect();
    assert_eq!(windows, [("5 hours", 3.), ("Opus week", 1.)]);
}

#[test]
fn gives_an_agent_the_room_of_an_account_that_can_run_keeping_one_signed_out_with_its_last_numbers()
{
    let out = account(json!({
        "accountId": "acc_codex_side", "accountName": "side",
        "windows": [window("five_hour", None, 20., Some(RESET))], "fault": sign_in_again(SIGNED_OUT),
    }));
    let work = account(json!({ "windows": [window("five_hour", None, 97., Some(RESET))] }));
    let codex = &agents(&[work, out.clone()], now())[0];
    // Side's saved 80% runs nothing: new work starts on Work, at 3%.
    assert_eq!((codex.left, codex.account.as_deref()), (3., Some("work")));
    // Side last, said signed out, so the peek gives its card its own Sign in.
    let accounts: Vec<_> = codex
        .accounts
        .iter()
        .map(|account| (account.name.as_deref(), account.signed_out))
        .collect();
    assert_eq!(accounts, [(Some("work"), false), (Some("side"), true)]);
    // With every account signed out it says why in place of a figure, after every agent that can run.
    let claude = account(json!({
        "agentId": "claude-code", "agentName": "Claude Code", "accountId": "acc_claude",
        "windows": [window("five_hour", None, 99., Some(RESET))],
    }));
    let read = agents(&[out.clone(), claude], now());
    assert_eq!((read[0].name.as_str(), read[0].left), ("Claude Code", 1.));
    assert_eq!(read[0].stopped, None);
    assert_eq!(read[1].name, "Codex");
    assert_eq!(read[1].stopped.as_deref(), Some("Signed out"));
    assert_eq!(read[1].accounts[0].windows[0].left, 80.);
    assert_eq!(read[1].accounts[0].fault.as_deref(), Some(SIGNED_OUT));
    // Nor does a picker give its own default model the saved 80%.
    assert_eq!(room_of("codex:", &[], Some(&usage(&[out])), now()), None);
}

#[test]
fn shows_opencode_go_as_its_plan_read_like_any_other_and_connected_where_nothing_reads_it() {
    let windows = json!([
        window("five_hour", None, 9., Some(RESET)),
        window("weekly", None, 42., Some(WEEK))
    ]);
    let go = over(
        &go_unread(),
        json!({ "source": "agent", "observedAt": "2026-10-15T10:00:00.000Z", "noReading": null, "windows": windows }),
    );
    let read = &agents(std::slice::from_ref(&go), now())[0];
    assert_eq!(
        (read.name.as_str(), read.left, read.limit.as_str()),
        ("OpenCode Go", 58., "weekly limit")
    );
    // Connected but unread, after the agents with a figure, and never the one that counts.
    let both = agents(&[go_unread(), claude_both()], now());
    assert_eq!(both[0].name, "Claude Code");
    assert_eq!(both[1].name, "OpenCode Go");
    assert_eq!(both[1].connected.as_deref(), Some("Connected"));
    assert_eq!(both[1].stopped, None);
    assert_eq!(both[1].accounts[0].fault.as_deref(), Some(NO_CONSOLE));
    let fault = json!({ "fault": sign_in_again("OpenCode Go needs signing in again.") });
    // Refused, with nothing read or with numbers kept in the detail: signed in again from its row.
    for refused in [over(&go_unread(), fault.clone()), over(&go, fault)] {
        let row = &agents(&[refused], now())[0];
        assert_eq!(row.name, "OpenCode Go");
        assert_eq!(row.stopped.as_deref(), Some("Signed out"));
        assert!(row.sign_in);
    }
    // A plan that reports nothing and names no plan of its agent's own (Copilot) still has no row.
    assert_eq!(agents(&[copilot()], now()), []);
}

#[test]
fn shows_copilot_cli_s_premium_requests_as_its_month_and_no_row_where_they_couldn_t_be_read() {
    let month = over(
        &copilot(),
        json!({
            "agentName": "GitHub Copilot CLI", "source": "agent", "observedAt": "2026-10-15T10:00:00.000Z",
            "noReading": null, "windows": [window("monthly", None, 40., Some("2026-11-01T00:00:00.000Z"))],
        }),
    );
    let read = agents(&[month, claude_both()], now());
    let row = &read[1];
    assert_eq!(
        (row.id.as_str(), row.name.as_str()),
        ("copilot", "GitHub Copilot CLI")
    );
    assert_eq!(row.brand, brand_of("copilot"));
    assert!(row.brand.is_some());
    assert_eq!((row.left, row.limit.as_str()), (60., "monthly limit"));
    let window = &row.accounts[0].windows[0];
    assert_eq!(
        (window.id.as_str(), window.label.as_str(), window.left),
        ("monthly", "Month", 60.)
    );
    let ids: Vec<_> = agents(&[copilot(), claude_both()], now())
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    assert_eq!(ids, ["claude-code"]);
}

#[test]
fn shows_opencode_go_connected_where_an_old_account_s_key_was_refused_and_a_new_one_s_works() {
    let again = "OpenCode Go needs signing in again.";
    let personal = over(
        &go_unread(),
        json!({
            "accountId": "acc_personal", "accountName": "Personal", "source": "agent",
            "observedAt": "2026-10-15T10:00:00.000Z", "noReading": null,
            "windows": [window("weekly", None, 42., Some(WEEK))], "fault": sign_in_again(again),
        }),
    );
    let fresh = over(
        &go_unread(),
        json!({ "accountId": "acc_fresh", "accountName": "Account 2" }),
    );
    let both = &agents(&[personal.clone(), fresh.clone()], now())[0];
    assert_eq!(both.connected.as_deref(), Some("Connected"));
    assert_eq!((both.stopped.as_deref(), both.sign_in), (None, false));
    // Each account says how it stands in the detail, the one signed out last.
    let accounts: Vec<_> = both
        .accounts
        .iter()
        .map(|one| (one.name.as_deref(), one.fault.as_deref(), one.signed_out))
        .collect();
    assert_eq!(
        accounts,
        [
            (Some("Account 2"), Some(NO_CONSOLE), false),
            (Some("Personal"), Some(again), true)
        ]
    );
    // Account 2 refused too: nothing runs, so the row signs Go in again.
    let refused = over(&fresh, json!({ "fault": sign_in_again(again) }));
    let row = &agents(&[personal, refused], now())[0];
    assert_eq!(
        (row.stopped.as_deref(), row.sign_in),
        (Some("Signed out"), true)
    );
    // A first read that failed, with Go's key there: connected, and why it has no numbers.
    let timed_out = "OpenCode couldn’t read Go’s usage: timed out.";
    let failed = over(
        &fresh,
        json!({ "fault": { "kind": "unreachable", "message": timed_out }, "noReading": timed_out }),
    );
    let row = &agents(&[failed], now())[0];
    assert_eq!(row.connected.as_deref(), Some("Connected"));
    assert_eq!(row.accounts[0].fault.as_deref(), Some(timed_out));
}

#[test]
fn gives_opencode_go_s_models_go_s_room_and_says_nothing_for_its_per_use_ones() {
    let connected = usage(&[go_unread()]);
    assert_eq!(
        room_of("opencode:opencode-go/glm-5.3", &[], Some(&connected), now()),
        Some(None)
    );
    assert_eq!(
        room_of(
            "opencode:opencode/deepseek-v4.1-flash",
            &[],
            Some(&connected),
            now()
        ),
        None
    );
    // OpenCode's own default may be Zen's as well as Go's: nothing said of it, though Go is read.
    let read = over(
        &go_unread(),
        json!({ "source": "agent", "noReading": null, "windows": [window("weekly", None, 42., Some(WEEK))] }),
    );
    assert_eq!(
        room_of("opencode:", &[], Some(&usage(&[read])), now()),
        None
    );
}

#[test]
fn keeps_an_account_every_window_of_which_has_reset_since_beside_one_still_read() {
    let plus = account(
        json!({ "accountName": "Plus", "windows": [window("five_hour", None, 39., Some(RESET))] }),
    );
    let main = account(json!({
        "accountId": "acc_codex_main", "accountName": "Main", "windows": [],
        "resetWindows": [window("monthly", None, 19., Some("2026-10-15T09:00:00.000Z"))],
        "fault": sign_in_again(SIGNED_OUT),
    }));
    let codex = &agents(&[plus.clone(), main.clone()], now())[0];
    assert_eq!((codex.left, codex.account.as_deref()), (61., Some("Plus")));
    let accounts: Vec<_> = codex
        .accounts
        .iter()
        .map(|one| {
            let window = &one.windows[0];
            (
                one.name.as_deref(),
                one.signed_out,
                window.label.as_str(),
                window.unread,
            )
        })
        .collect();
    assert_eq!(
        accounts,
        [
            (Some("Plus"), false, "5 hours", false),
            (Some("Main"), true, "Month", true)
        ]
    );
    // Its only reading from an account signed out, the other signed in but reset since: only not checked since reset.
    let reset = over(
        &plus,
        json!({ "windows": [], "resetWindows": plus["windows"], "resetSince": true }),
    );
    let out = over(
        &main,
        json!({ "windows": [window("weekly", None, 30., Some(WEEK))], "resetWindows": [] }),
    );
    let agent = &agents(&[reset.clone(), out.clone()], now())[0];
    assert_eq!(agent.unread.as_deref(), Some("Reset since last check"));
    assert_eq!((agent.stopped.as_deref(), agent.sign_in), (None, false));
    let accounts: Vec<_> = agent
        .accounts
        .iter()
        .map(|one| (one.name.as_deref(), one.signed_out))
        .collect();
    assert_eq!(accounts, [(Some("Plus"), false), (Some("Main"), true)]);
    // Both signed out: then it is.
    let reset = over(&reset, json!({ "fault": sign_in_again(SIGNED_OUT) }));
    let agent = &agents(&[reset, out], now())[0];
    assert_eq!(
        (agent.stopped.as_deref(), agent.sign_in),
        (Some("Signed out"), true)
    );
}

#[test]
fn says_how_old_numbers_are_only_once_they_are_old_and_why_a_read_failed() {
    let expired = "Sign-in expired. Claude Code renews it on its next run.";
    let old = account(json!({
        "observedAt": "2026-10-15T08:00:00.000Z", "fault": { "kind": "expired", "message": expired },
    }));
    let one = &agents(&[old], now())[0].accounts[0];
    assert_eq!(one.age.as_deref(), Some("Last read 2h ago"));
    assert_eq!(one.fault.as_deref(), Some(expired));
    let fresh = agents(&[account(json!({}))], at("2026-10-15T10:10:00.000Z"));
    assert_eq!(fresh[0].accounts[0].age, None);
}

#[test]
fn says_a_read_that_must_wait_in_its_short_line_with_the_saved_numbers_stale() {
    let waiting = account(json!({
        "observedAt": "2026-10-15T09:50:00.000Z",
        "fault": { "kind": "unreachable", "message": "Rate limited. Tries again later." },
    }));
    let one = &agents(&[waiting], at("2026-10-15T10:00:00.000Z"))[0].accounts[0];
    assert_eq!(
        one.fault.as_deref(),
        Some("Rate limited. Tries again later.")
    );
    assert_eq!(one.age.as_deref(), Some("Last read 10m ago"));
    assert!(one.stale);
    assert!(!one.windows.is_empty());
    // Old numbers set against now's clock would mislead: no tick on a stale bar.
    assert!(one.windows.iter().all(|window| window.elapsed.is_none()));
}

#[test]
fn says_once_for_the_agent_what_every_one_of_its_accounts_failed_with_alike() {
    let of = |id: &str, name: &str, fault: Value| {
        account(json!({
            "accountId": id, "accountName": name, "observedAt": "2026-10-15T09:45:00.000Z", "fault": fault,
        }))
    };
    let main = of("acc_codex_work", "Main", sign_in_again(SIGNED_OUT));
    let pro = of("acc_codex_pro", "Pro", sign_in_again(SIGNED_OUT));
    let agent = &agents(&[main.clone(), pro], now())[0];
    assert_eq!(
        (agent.stopped.as_deref(), agent.sign_in),
        (Some("Signed out"), true)
    );
    assert_eq!(agent.fault.as_deref(), Some(SIGNED_OUT));
    for (one, name) in agent.accounts.iter().zip(["Main", "Pro"]) {
        assert_eq!((one.name.as_deref(), &one.fault), (Some(name), &None));
        assert_eq!(
            (one.age.as_deref(), one.stale),
            (Some("Last read 20m ago"), true)
        );
    }
    // Failed differently, each says its own.
    let no_reply = "No reply. Tries again soon.";
    let other = of(
        "acc_codex_pro",
        "Pro",
        json!({ "kind": "unreachable", "message": no_reply }),
    );
    let apart = &agents(&[main, other], now())[0];
    assert_eq!(apart.fault, None);
    let mut faults: Vec<_> = apart
        .accounts
        .iter()
        .filter_map(|one| one.fault.as_deref())
        .collect();
    faults.sort_unstable();
    assert_eq!(faults, [no_reply, SIGNED_OUT]);
}

#[test]
fn leaves_out_an_account_that_is_waiting_with_no_numbers_yet() {
    let none = account(json!({
        "observedAt": null, "windows": [],
        "fault": { "kind": "unreachable", "message": "Rate limited. Tries again later." },
    }));
    assert_eq!(agents(&[none], now()), []);
}

#[test]
fn gives_a_model_the_runtime_s_room_an_agent_s_own_default_the_agent_s_and_says_when_its_plan_isn_t_read()
 {
    let rooms = [
        room(json!({})),
        room(json!({
            "agentId": "codex", "model": "gpt-5.2", "accountId": "acc_codex_side", "accountName": "side",
            "several": true, "leftPercent": 50, "resetsAt": RESET, "label": null,
        })),
    ];
    let usage = usage(&[
        account(json!({})),
        codex_side(),
        claude(),
        copilot(),
        claude_key(),
    ]);
    let of = |id: &str| room_of(id, &rooms, Some(&usage), now());
    assert_eq!(
        of("claude-code:opus"),
        has(1., Some(clock(WEEK, now())), None)
    );
    assert_eq!(
        of("codex:gpt-5.2"),
        has(50., Some(clock(RESET, now())), Some("side"))
    );
    assert_eq!(of("claude-code:"), has(3., Some(clock(RESET, now())), None));
    assert_eq!(of("copilot:gpt-5"), Some(None));
    // Nothing to say of an agent with no plan here.
    assert_eq!(of("gemini-cli:gemini-3-pro"), None);
}

#[test]
fn marks_how_far_through_its_window_now_is_only_where_the_length_and_reset_are_known() {
    let of = |kind: &str, resets_at: Option<&str>, now: &str| {
        let window: UsageWindow =
            serde_json::from_value(window(kind, None, 10., resets_at)).unwrap();
        elapsed_of(&window, at(now))
    };
    let noon = "2026-10-15T10:05:00.000Z";
    // Ends 15:00 and began 10:00: five minutes in is 2%.
    assert_eq!(of("five_hour", Some(RESET), noon), Some(2.));
    assert_eq!(
        of("weekly", Some("2026-10-18T22:05:00.000Z"), noon),
        Some(50.)
    );
    assert_eq!(
        of("monthly", Some("2026-11-15T10:05:00.000Z"), noon),
        Some(0.)
    );
    // 31 May starts on 30 April, and 31 March on 28 February, not in the reset's own month.
    let month = |end: &str, now: &str| of("monthly", Some(end), now);
    assert_eq!(
        month("2026-05-31T10:05:00.000Z", "2026-05-15T10:05:00.000Z"),
        Some(48.)
    );
    assert_eq!(
        month("2026-03-31T10:05:00.000Z", "2026-03-01T10:05:00.000Z"),
        Some(3.)
    );
    assert_eq!(of("weekly", None, noon), None);
    assert_eq!(of("other", Some(WEEK), noon), None);
    // Not begun yet by that length, or already over: nothing to mark.
    assert_eq!(
        of("five_hour", Some("2026-10-16T15:00:00.000Z"), noon),
        None
    );
    assert_eq!(
        of("five_hour", Some("2026-10-15T09:00:00.000Z"), noon),
        None
    );
}

#[test]
fn ends_every_window_s_row_with_the_time_left_the_exact_time_on_hover_and_one_reset_not_checked_since()
 {
    let read = [account(json!({ "windows": [
        window("five_hour", None, 21., Some(RESET)), window("weekly", None, 50., Some(WEEK)),
        window("weekly", Some("Opus"), 40., None),
    ] }))];
    let windows = |now: Timestamp| agents(&read, now)[0].accounts[0].windows.clone();
    let said: Vec<_> = windows(now())
        .into_iter()
        .map(|window| (window.resets, window.resets_title))
        .collect();
    let row = |a: &str, b: String| (a.to_owned(), b);
    assert_eq!(
        said,
        [
            row(
                "in 4h 55m",
                format!("Resets {} · in 4h 55m", clock(RESET, now()))
            ),
            row(
                "in 3d 22h",
                format!("Resets {} · in 3d 22h", clock(WEEK, now()))
            ),
            row(
                "no reset time",
                "The provider gave no reset time for this window.".to_owned()
            ),
        ]
    );
    // The time left moves with the clock, though nothing is read again.
    assert_eq!(
        windows(at("2026-10-15T12:35:00.000Z"))[0].resets,
        "in 2h 25m"
    );
    // Reset since it was read: said so, with no figure that could read as an empty limit.
    let after = at("2026-10-15T15:01:00.000Z");
    let reset = &windows(after)[0];
    let when = clock(RESET, after);
    assert_eq!(reset.resets, format!("reset {when}"));
    assert_eq!(
        reset.resets_title,
        format!("Reset at {when} · not checked since")
    );
    assert_eq!(reset.note.as_deref(), Some("not checked since"));
    assert!(reset.unread);
    assert!(!windows(after)[1].unread);
}

#[test]
fn shows_the_windows_the_runtime_sends_apart_as_reset_beside_those_still_read() {
    let both = claude_both();
    let sent = [over(
        &both,
        json!({ "windows": [both["windows"][1]], "resetWindows": [both["windows"][0]] }),
    )];
    let read = &agents(&sent, now())[0];
    let rows: Vec<_> = read.accounts[0]
        .windows
        .iter()
        .map(|window| (window.label.as_str(), window.unread))
        .collect();
    assert_eq!(rows, [("Week", false), ("5 hours", true)]);
    // The figure is still the week's alone.
    assert_eq!((read.left, read.limit.as_str()), (60., "weekly limit"));
}

#[test]
fn shows_every_window_as_not_checked_since_where_the_runtime_sends_all_of_them_apart() {
    let after = at("2026-10-20T00:00:00.000Z");
    let both = claude_both();
    let sent = over(
        &both,
        json!({ "windows": [], "resetWindows": both["windows"], "resetSince": true }),
    );
    let agent = &agents(&[sent], after)[0];
    assert_eq!(agent.unread.as_deref(), Some("Reset since last check"));
    let rows: Vec<_> = agent.accounts[0]
        .windows
        .iter()
        .map(|window| (window.label.as_str(), window.unread, window.resets.clone()))
        .collect();
    assert_eq!(
        rows,
        [
            ("5 hours", true, format!("reset {}", clock(RESET, after))),
            ("Week", true, format!("reset {}", clock(WEEK, after)))
        ]
    );
}

#[test]
fn leaves_out_a_window_whose_reset_has_passed_as_unknown_and_a_model_s_room_with_it() {
    let rooms = [room(json!({
        "model": "sonnet", "leftPercent": 3, "resetsAt": RESET, "kind": "five_hour", "label": null,
    }))];
    let read = usage(&[claude_both()]);
    let after = at("2026-10-15T15:01:00.000Z");
    let before = &plan_of(Some(&read), now())[0];
    assert_eq!(
        (before.left, before.limit.as_str()),
        (3., "five-hour limit")
    );
    let of = |id: &str, usage: &PlanUsage, now| room_of(id, &rooms, Some(usage), now);
    assert_eq!(
        of("claude-code:sonnet", &read, now())
            .flatten()
            .map(|room| room.left),
        Some(3.)
    );
    // Its five hours have started again, and how much of them is used no one has said yet: the week says, alone.
    let agent = &plan_of(Some(&read), after)[0];
    assert_eq!((agent.left, agent.limit.as_str()), (60., "weekly limit"));
    let labels: Vec<_> = agent.accounts[0]
        .windows
        .iter()
        .map(|window| window.label.as_str())
        .collect();
    assert_eq!(labels, ["5 hours", "Week"]);
    assert_eq!(of("claude-code:sonnet", &read, after), None);
    assert_eq!(
        of("claude-code:", &read, after),
        has(60., Some(clock(WEEK, after)), None)
    );
    // With none of its windows still known it has no figure, and a model's room is no reading, never all of its plan.
    let both = claude_both();
    let five_hours = usage(&[over(&both, json!({ "windows": [both["windows"][0]] }))]);
    let agent = &plan_of(Some(&five_hours), after)[0];
    assert_eq!(agent.unread.as_deref(), Some("Reset since last check"));
    assert!(agent.accounts[0].windows[0].unread);
    assert_eq!(of("claude-code:sonnet", &five_hours, after), Some(None));
    assert_eq!(of("claude-code:", &five_hours, after), Some(None));
}

#[test]
fn keeps_an_agent_whose_windows_have_all_reset_with_why_after_every_one_with_a_figure() {
    let after = at("2026-10-20T00:00:00.000Z");
    let codex = account(
        json!({ "windows": [window("weekly", None, 30., Some("2026-10-25T00:00:00.000Z"))] }),
    );
    let expired = "Sign-in expired. Claude Code renews it on its next run.";
    // Even one that passes on its own: with no numbers to keep to, it's all there is to say.
    for (kind, message) in [
        ("expired", expired),
        ("unreachable", "No reply. Tries again soon."),
    ] {
        let faulted = over(
            &claude_both(),
            json!({ "fault": { "kind": kind, "message": message } }),
        );
        let read = agents(&[faulted, codex.clone()], after);
        assert_eq!((read[0].name.as_str(), &read[0].unread), ("Codex", &None));
        assert_eq!(read[1].name, "Claude Code");
        assert_eq!(read[1].unread.as_deref(), Some("Reset since last check"));
        assert_eq!(read[1].accounts[0].fault.as_deref(), Some(message));
    }
    // As the runtime sends it once every window has reset by its own clock: none of them, and that they reset.
    let sent = over(
        &claude_both(),
        json!({ "windows": [], "resetSince": true, "fault": { "kind": "expired", "message": expired } }),
    );
    let agent = &agents(&[sent], after)[0];
    assert_eq!(agent.unread.as_deref(), Some("Reset since last check"));
    assert!(
        agent.accounts[0]
            .age
            .as_ref()
            .unwrap()
            .starts_with("Last read ")
    );
    assert_eq!(agent.accounts[0].fault.as_deref(), Some(expired));
    // Signed out as well, it can't run: said as it is, not as unread.
    let out = over(
        &claude_both(),
        json!({ "fault": sign_in_again("Sign in.") }),
    );
    let agent = &agents(&[out], after)[0];
    assert_eq!(
        (agent.stopped.as_deref(), &agent.unread),
        (Some("Signed out"), &None)
    );
    // One never read with windows has nothing to say there yet.
    let never = over(&claude_both(), json!({ "windows": [] }));
    assert_eq!(agents(&[never], after), []);
}

fn reads(on: &Opened, usage: &Value) -> PlanModel {
    on.calls
        .answer_with::<althar_contract::calls::GetPlanUsage>(usage);
    on.calls
        .answer_with::<althar_contract::calls::GetModels>(json!([]));
    let model = PlanModel::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    model
}

#[test]
fn reads_every_account_again_as_it_opens_and_only_then() {
    let on = opened();
    let model = reads(&on, &json!({ "accounts": [account(json!({}))] }));
    assert_eq!(on.calls.made_of("GetPlanUsage").len(), 1);
    assert_eq!(model.agents(now())[0].left, 40.);
    on.calls
        .answer_with::<althar_contract::calls::GetPlanUsage>(json!({ "accounts": [claude()] }));
    model.set_open(true, now());
    assert!(model.open(now()));
    on.runtime.run();
    assert_eq!(on.calls.made_of("GetPlanUsage")[1]["refresh"], json!(true));
    // What it read shows, whole.
    assert_eq!(model.agents(now())[0].name, "Claude Code");
    model.set_open(false, now());
    on.runtime.run();
    assert!(!model.open(now()));
    assert_eq!(on.calls.made_of("GetPlanUsage").len(), 2);
}

#[test]
fn isn_t_there_while_nothing_is_read_nor_for_agents_that_share_nothing() {
    let on = opened();
    let model = reads(&on, &json!({ "accounts": [copilot(), claude_key()] }));
    assert_eq!(model.agents(now()), []);
    model.set_open(true, now());
    assert!(!model.open(now()));
    on.runtime.run();
    assert_eq!(on.calls.made_of("GetPlanUsage").len(), 1);
}

const ENDS: &str = "2026-10-18T09:00:00.000Z";

fn ending(extra: Value) -> Value {
    over(
        &json!({
            "agentId": "claude-code", "agentName": "Claude Code", "accountId": "acc_claude",
            "accountName": "personal", "several": false, "endsAt": ENDS, "stage": "soon",
        }),
        extra,
    )
}

#[test]
fn says_whose_sign_in_ends_and_by_when_and_goes_at_once_when_put_aside() {
    let on = opened();
    let model = reads(
        &on,
        &json!({ "accounts": [claude()], "endings": [ending(json!({ "several": true }))] }),
    );
    let shown = model.ending().unwrap();
    assert_eq!(whose_of(&shown), "Claude Code (personal)");
    assert_eq!(when_of(&shown, now()), Some(clock(ENDS, now())));
    on.calls.hold("DismissSignInEnding");
    model.put_aside(&shown);
    // Gone before the runtime answers, or is even asked.
    assert!(model.ending().is_none());
    on.runtime.run();
    let made = &on.calls.made_of("DismissSignInEnding")[0];
    assert_eq!(made["accountId"], json!("acc_claude"));
    assert_eq!(made["endsAt"], json!(ENDS));
    assert_eq!(made["stage"], json!("soon"));
}

#[test]
fn a_warning_the_runtime_didn_t_keep_put_aside_comes_back() {
    let on = opened();
    let model = reads(
        &on,
        &json!({ "accounts": [claude()], "endings": [ending(json!({}))] }),
    );
    on.calls.refuse(
        "DismissSignInEnding",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    model.put_aside(&model.ending().unwrap());
    assert!(model.ending().is_none());
    on.runtime.run();
    assert!(model.ending().is_some());
}

#[test]
fn says_a_sign_in_has_ended_where_the_runtime_says_so_and_nothing_while_all_is_well() {
    let on = opened();
    let model = reads(&on, &json!({ "accounts": [claude()] }));
    assert!(model.ending().is_none());
    let on = opened();
    let ended = json!({ "accounts": [claude()], "endings": [ending(json!({ "stage": "ended" }))] });
    let model = reads(&on, &ended);
    // Its date is days off: the check already said signed out, and the bar says what the row does.
    assert_eq!(when_of(&model.ending().unwrap(), now()), None);
}

#[test]
fn an_agent_turned_off_goes_from_the_bar_at_once_and_stays_gone_over_an_older_view() {
    let on = opened();
    let older = json!({
        "accounts": [account(json!({})), claude()], "endings": [ending(json!({}))],
    });
    on.calls
        .answer_with::<althar_contract::calls::GetPlanUsage>(&older);
    on.calls
        .answer_with::<althar_contract::calls::GetModels>(models());
    let model = PlanModel::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    assert!(model.ending().is_some());
    // The runtime never answers the switch.
    on.calls.hold("SetAgentOff");
    althar_window::data::models::Models::of(&on.workspace).set_agent_off(
        "claude-code",
        true,
        || {},
    );
    assert!(model.ending().is_none());
    assert_eq!(model.agents(now())[0].name, "Codex");
    let again: PlanUsage = serde_json::from_value(older).unwrap();
    on.workspace
        .reads()
        .set::<PlanUsage>(&althar_client::reads::keys::plan_usage().key, move |_| {
            Some(again)
        });
    assert!(model.ending().is_none());
    assert_eq!(model.agents(now()).len(), 1);
}
