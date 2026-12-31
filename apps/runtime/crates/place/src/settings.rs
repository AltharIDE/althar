//! The person's settings for every project: a row each in `settings`, kept only where it differs from what it is without
//! one, so a profile that never changed one has none (packages/runtime/src/policy/plansAndReviews.ts, connections/
//! codeHosts/credit.ts, workflow/changes/pullRequestReview.ts, workflow/reviews/reviews.ts, workflow/runs/shipRoute.ts).
//! Each is read where it applies, so a change takes hold at once.

use std::collections::HashMap;

use althar_domain::AggregateType;
use althar_kit::js;
use althar_record::rusqlite::Connection;
use althar_record::{Change, WriteError, Writing, fields, sql};
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{
    self as wire, AccountStrategy, AfterMergeRule, AppSettingsCoAuthor, AppSettingsReviewSeal,
    AppSettingsRunOutside, AppSettingsSendMidTurn, PlansAndReviewsRoundsOut, SealStyle,
    SetNewProjectDefaultsPayload, SetPlansAndReviewsPayload, ShipRoute, TaskEnd, UsageLimit,
};

/// A setting's key, in its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key(pub(crate) &'static str);

/// Which roles get each server and skill (`tool_roles.rs`).
pub(crate) const AGENT_TOOLS: Key = Key("agent_tools");
const CO_AUTHOR: Key = Key("co_author");
const REVIEW_SEAL: Key = Key("review_seal");
const REVIEW_SEAL_STYLE: Key = Key("review_seal_style");
const POST_TEAM: Key = Key("post_team_reviews");
const RUN_OUTSIDE: Key = Key("run_outside");
const SEND_MID_TURN: Key = Key("send_mid_turn");
const SHIP_ROUTE: Key = Key("ship_route");
const AUTOMATIONS_PAUSED: Key = Key("automations_paused");
const COUNTDOWN: Key = Key("plan_countdown_seconds");
const ROUNDS: Key = Key("review_rounds");
const ROUNDS_OUT: Key = Key("review_rounds_out");
const USAGE_LIMIT: Key = Key("new_project_usage_limit");
const ROTATE: Key = Key("new_project_rotate_accounts");
const ACCOUNT_STRATEGY: Key = Key("new_project_account_strategy");
const END: Key = Key("new_project_end");
const PUSH_COMMITS: Key = Key("new_project_push_commits");
const POST_SCREENSHOTS: Key = Key("new_project_post_screenshots");
const RESOLVE_CONFLICTS: Key = Key("new_project_resolve_conflicts");
const MOVE_ISSUES: Key = Key("new_project_move_issues");
const AFTER_MERGE_REVIEW: Key = Key("new_project_after_merge_review");

/// Keeps a setting, or, given none, as at the value it has without one, forgets it.
pub(crate) fn keep(
    writing: &Writing<'_>,
    key: Key,
    value: Option<String>,
) -> Result<(), WriteError> {
    let Some(value) = value else {
        writing.run(sql!("DELETE FROM settings WHERE key = ?1"), [key.0])?;
        return Ok(());
    };
    writing.run(
        sql!(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
      ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
        ),
        (key.0, value, writing.timestamp()?),
    )?;
    Ok(())
}

/// A choice as it is kept: none at the value a setting has without one.
fn unless<T: PartialEq + ToString>(value: T, fallback: T) -> Option<String> {
    (value != fallback).then(|| value.to_string())
}

/// A switch as it is kept: none at the value it has without one.
fn switch(on: bool, fallback: bool) -> Option<String> {
    (on != fallback).then(|| if on { "on" } else { "off" }.to_owned())
}

/// Says one of the settings changed, by what of them it is, as the settings read names it (`settingLogged`): on the
/// workspace's own log, in the transaction that wrote it. Nothing counts their revisions: each is the first.
pub fn say(writing: &Writing<'_>, what: &str) -> Result<(), WriteError> {
    writing.notify(&Change {
        project_id: None,
        aggregate_type: AggregateType::Setting,
        aggregate_id: &format!("settings:{what}"),
        revision: 1,
    })?;
    Ok(())
}

/// Althar's co-authoring of what agents commit: on without a row.
pub fn set_co_author(writing: &Writing<'_>, on: bool) -> Result<(), WriteError> {
    keep(writing, CO_AUTHOR, switch(on, true))?;
    say(writing, "coAuthor")
}

/// The seal and the review section on pull requests: on without a row.
pub fn set_review_seal(writing: &Writing<'_>, on: bool) -> Result<(), WriteError> {
    keep(writing, REVIEW_SEAL, switch(on, true))?;
    say(writing, "reviewSeal")
}

/// The seal's look: a ring without a row.
pub fn set_review_seal_style(writing: &Writing<'_>, style: SealStyle) -> Result<(), WriteError> {
    let kept = unless(style, SealStyle::Ring);
    keep(writing, REVIEW_SEAL_STYLE, kept)?;
    say(writing, "reviewSeal")
}

/// Posting the team's reviews without asking: off without a row.
pub fn set_post_team_reviews(writing: &Writing<'_>, on: bool) -> Result<(), WriteError> {
    keep(writing, POST_TEAM, switch(on, false))?;
    say(writing, "postTeamReviews")
}

/// What "Run it" on code from outside the team answers: it asks each time without a row.
pub fn set_run_outside(writing: &Writing<'_>, to: AppSettingsRunOutside) -> Result<(), WriteError> {
    let kept = unless(to, AppSettingsRunOutside::Ask);
    keep(writing, RUN_OUTSIDE, kept)?;
    say(writing, "runOutside")
}

/// Keeps whether every automation is paused: none is without a row. Whoever pauses them says so once their cards do.
pub fn keep_automations_paused(writing: &Writing<'_>, paused: bool) -> Result<(), WriteError> {
    keep(writing, AUTOMATIONS_PAUSED, switch(paused, false))
}

/// What a message sent while an agent works does: it waits its turn without a row.
pub fn set_send_mid_turn(
    writing: &Writing<'_>,
    to: AppSettingsSendMidTurn,
) -> Result<(), WriteError> {
    let kept = unless(to, AppSettingsSendMidTurn::Queue);
    keep(writing, SEND_MID_TURN, kept)?;
    say(writing, "sendMidTurn")
}

/// The person's default route for every Ship; none goes back to each task's own.
pub fn set_ship_route(writing: &Writing<'_>, route: Option<&ShipRoute>) -> Result<(), WriteError> {
    let kept =
        route.map(|route| fields! { "review" => route.review, "far" => route.far.as_str() }.text());
    keep(writing, SHIP_ROUTE, kept)?;
    say(writing, "shipRoute")
}

/// How long work goes on alone (`PLANS_AND_REVIEWS`): what isn't given stays.
pub fn set_plans_and_reviews(
    writing: &Writing<'_>,
    change: &SetPlansAndReviewsPayload,
) -> Result<(), WriteError> {
    if let Some(countdown) = &change.countdown {
        keep(writing, COUNTDOWN, unless(*countdown, 25))?;
    }
    if let Some(rounds) = &change.rounds {
        keep(writing, ROUNDS, unless(*rounds, 3))?;
    }
    if let Some(rounds_out) = &change.rounds_out {
        let kept = unless(*rounds_out, PlansAndReviewsRoundsOut::Settled);
        keep(writing, ROUNDS_OUT, kept)?;
    }
    say(writing, "plansAndReviews")
}

/// What the rules of projects made from now on start with (`NEW_PROJECT_DEFAULTS`): what isn't given stays.
pub fn set_new_project_defaults(
    writing: &Writing<'_>,
    change: &SetNewProjectDefaultsPayload,
) -> Result<(), WriteError> {
    if let Some(limit) = &change.usage_limit {
        let kept = unless(*limit, UsageLimit::Move);
        keep(writing, USAGE_LIMIT, kept)?;
    }
    if let Some(strategy) = &change.account_strategy {
        let kept = unless(*strategy, AccountStrategy::MostRoom);
        keep(writing, ACCOUNT_STRATEGY, kept)?;
        keep(
            writing,
            ROTATE,
            switch(*strategy != AccountStrategy::First, true),
        )?;
    } else if let Some(rotates) = change.rotate_accounts {
        keep(writing, ROTATE, switch(rotates, true))?;
        // An older client still sets the switch alone: turned off, it leaves a strategy that agrees with it.
        keep(writing, ACCOUNT_STRATEGY, None)?;
    }
    if let Some(end) = &change.end {
        let kept = unless(*end, TaskEnd::Draft);
        keep(writing, END, kept)?;
    }
    if let Some(review) = &change.after_merge_review {
        let kept = unless(*review, AfterMergeRule::Major);
        keep(writing, AFTER_MERGE_REVIEW, kept)?;
    }
    for (key, on, fallback) in [
        (PUSH_COMMITS, change.push_commits, true),
        (POST_SCREENSHOTS, change.post_screenshots, false),
        (RESOLVE_CONFLICTS, change.resolve_conflicts, true),
        (MOVE_ISSUES, change.move_issues, true),
    ] {
        if let Some(on) = on {
            keep(writing, key, switch(on, fallback))?;
        }
    }
    say(writing, "newProjects")
}

/// Every setting kept, by its key.
fn kept(connection: &Connection) -> Result<HashMap<String, String>, ReadError> {
    let all = rows(connection, "SELECT key, value FROM settings", [], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    Ok(all.into_iter().collect())
}

/// A kept choice, where it is one of those there are.
fn choice<T: Copy>(kept: Option<&String>, all: &[T], word: fn(T) -> &'static str, without: T) -> T {
    let chosen = |each: &T| Some(word(*each)) == kept.map(String::as_str);
    all.iter().copied().find(chosen).unwrap_or(without)
}

/// A kept number, where it is one of the choices there are.
fn number(kept: Option<&String>, all: &[u32], without: u32) -> u32 {
    let kept = kept.and_then(|kept| js::trim(kept).parse::<f64>().ok());
    let chosen = |each: &u32| Some(f64::from(*each)) == kept;
    all.iter().copied().find(chosen).unwrap_or(without)
}

/// A kept switch: `on` or `off`, kept only where it differs from the value it has without one.
fn is_on(kept: Option<&String>, without: bool) -> bool {
    match kept.map(String::as_str) {
        Some("on") => true,
        Some("off") => false,
        _ => without,
    }
}

/// How plans start and how long review goes on (`PLANS_AND_REVIEWS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlansAndReviews {
    /// How many seconds a proposed plan waits before it starts on its own.
    pub countdown: u32,
    /// How many rounds of review a task has.
    pub rounds: u32,
    /// What a task does when its rounds run out with the lead's last fixes never reviewed.
    pub rounds_out: PlansAndReviewsRoundsOut,
}

/// How long work goes on alone now: read where it applies, so a change holds at the next plan or round.
pub fn plans_and_reviews(connection: &Connection) -> Result<PlansAndReviews, ReadError> {
    let kept = kept(connection)?;
    Ok(PlansAndReviews {
        countdown: number(kept.get(COUNTDOWN.0), &[0, 10, 25, 60], 25),
        rounds: number(kept.get(ROUNDS.0), &[1, 2, 3, 5], 3),
        rounds_out: choice(
            kept.get(ROUNDS_OUT.0),
            PlansAndReviewsRoundsOut::ALL,
            PlansAndReviewsRoundsOut::as_str,
            PlansAndReviewsRoundsOut::Settled,
        ),
    })
}

/// What the rules of a project made now start with; what they are for a person who chose nothing is the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewProjectDefaults {
    pub usage_limit: UsageLimit,
    pub rotate_accounts: bool,
    pub account_strategy: AccountStrategy,
    pub end: TaskEnd,
    pub push_commits: bool,
    pub post_screenshots: bool,
    pub resolve_conflicts: bool,
    pub move_issues: bool,
    pub after_merge_review: AfterMergeRule,
}

impl Default for NewProjectDefaults {
    fn default() -> Self {
        Self {
            usage_limit: UsageLimit::Move,
            rotate_accounts: true,
            account_strategy: AccountStrategy::MostRoom,
            end: TaskEnd::Draft,
            push_commits: true,
            post_screenshots: false,
            resolve_conflicts: true,
            move_issues: true,
            after_merge_review: AfterMergeRule::Major,
        }
    }
}

/// What the person chose for the projects made from now on.
pub fn new_project_defaults(connection: &Connection) -> Result<NewProjectDefaults, ReadError> {
    let kept = kept(connection)?;
    let of = |key: Key| kept.get(key.0);
    let without = NewProjectDefaults::default();
    let rotate_accounts = is_on(of(ROTATE), without.rotate_accounts);
    Ok(NewProjectDefaults {
        usage_limit: choice(
            of(USAGE_LIMIT),
            UsageLimit::ALL,
            UsageLimit::as_str,
            without.usage_limit,
        ),
        rotate_accounts,
        // A profile from before there were strategies says only whether accounts rotate.
        account_strategy: choice(
            of(ACCOUNT_STRATEGY),
            AccountStrategy::ALL,
            AccountStrategy::as_str,
            if rotate_accounts {
                AccountStrategy::MostRoom
            } else {
                AccountStrategy::First
            },
        ),
        end: choice(of(END), TaskEnd::ALL, TaskEnd::as_str, without.end),
        push_commits: is_on(of(PUSH_COMMITS), without.push_commits),
        post_screenshots: is_on(of(POST_SCREENSHOTS), without.post_screenshots),
        resolve_conflicts: is_on(of(RESOLVE_CONFLICTS), without.resolve_conflicts),
        move_issues: is_on(of(MOVE_ISSUES), without.move_issues),
        after_merge_review: choice(
            of(AFTER_MERGE_REVIEW),
            AfterMergeRule::ALL,
            AfterMergeRule::as_str,
            without.after_merge_review,
        ),
    })
}

/// The trailer Althar adds to each commit while it is co-author (`coAuthorLine`).
pub const CO_AUTHOR_LINE: &str =
    "Co-authored-by: Althar <337922799+AltharAi@users.noreply.github.com>";

/// The switches Settings shows beside how plans start and what new projects get.
#[derive(Clone, Debug)]
pub struct Switches {
    pub co_author: AppSettingsCoAuthor,
    pub review_seal: AppSettingsReviewSeal,
    pub post_team_reviews: bool,
    pub run_outside: AppSettingsRunOutside,
    pub send_mid_turn: AppSettingsSendMidTurn,
    /// The person's route for every Ship, where they chose one.
    pub ship_route: Option<ShipRoute>,
    /// Whether every automation is paused.
    pub automations_paused: bool,
}

/// Each switch as it stands: what it is without a row where it has none, or one this release doesn't know.
pub fn switches(connection: &Connection) -> Result<Switches, ReadError> {
    let kept = kept(connection)?;
    let of = |key: Key| kept.get(key.0);
    let route = of(SHIP_ROUTE).and_then(|route| serde_json::from_str::<ShipRoute>(route).ok());
    Ok(Switches {
        co_author: AppSettingsCoAuthor {
            on: is_on(of(CO_AUTHOR), true),
            line: CO_AUTHOR_LINE.to_owned(),
            extra: Default::default(),
        },
        review_seal: AppSettingsReviewSeal {
            on: is_on(of(REVIEW_SEAL), true),
            style: choice(
                of(REVIEW_SEAL_STYLE),
                SealStyle::ALL,
                SealStyle::as_str,
                SealStyle::Ring,
            ),
            extra: Default::default(),
        },
        post_team_reviews: is_on(of(POST_TEAM), false),
        run_outside: choice(
            of(RUN_OUTSIDE),
            AppSettingsRunOutside::ALL,
            AppSettingsRunOutside::as_str,
            AppSettingsRunOutside::Ask,
        ),
        send_mid_turn: choice(
            of(SEND_MID_TURN),
            AppSettingsSendMidTurn::ALL,
            AppSettingsSendMidTurn::as_str,
            AppSettingsSendMidTurn::Queue,
        ),
        // Without what a newer release said beside it, which the TypeScript leaves out as it reads it.
        ship_route: route.map(|route| ShipRoute {
            extra: Default::default(),
            ..route
        }),
        automations_paused: is_on(of(AUTOMATIONS_PAUSED), false),
    })
}

impl From<PlansAndReviews> for wire::PlansAndReviews {
    fn from(chosen: PlansAndReviews) -> Self {
        Self {
            countdown: i64::from(chosen.countdown),
            rounds: i64::from(chosen.rounds),
            rounds_out: chosen.rounds_out,
            extra: Default::default(),
        }
    }
}

impl From<NewProjectDefaults> for wire::NewProjectDefaults {
    fn from(chosen: NewProjectDefaults) -> Self {
        Self {
            usage_limit: chosen.usage_limit,
            rotate_accounts: chosen.rotate_accounts,
            account_strategy: chosen.account_strategy,
            end: chosen.end,
            push_commits: chosen.push_commits,
            post_screenshots: chosen.post_screenshots,
            resolve_conflicts: chosen.resolve_conflicts,
            move_issues: chosen.move_issues,
            after_merge_review: chosen.after_merge_review,
            extra: Default::default(),
        }
    }
}
