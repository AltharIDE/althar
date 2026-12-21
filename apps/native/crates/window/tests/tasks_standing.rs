//! What stands between a ready change and merging it, as the board's card and the workspace's line say it: each thing
//! in the way, most pressing first, and the one next thing to do.

use althar_contract::ChangeSummary;
use althar_window::shared::tasks::standing::{
    Blocker, Icon, MergeNow, NextThing, Said, Tone, doing_words, done_here, facts_of, is_blocked,
    label_words, next_words, offers_merge_when_green, standing_of,
};
use althar_words::words;
use serde_json::{Value, json};

/// `fixtures.change`: the default pull request, with `over` laid over it.
fn change(over: Value) -> ChangeSummary {
    let mut base = json!({
        "product": "github", "number": 12, "title": "Add a retry",
        "url": "https://github.com/kestrel/api/pull/12", "state": "open", "draft": true,
        "noun": "pull request", "short": "PR", "prefix": "#", "repository": "kestrel/api",
        "slug": null, "additions": 12, "deletions": 3, "changedFiles": 2, "head": "abc123",
        "checks": {
            "outcome": "failed", "passed": 1, "failed": 1, "running": 0, "total": 2,
            "failing": ["test"],
            "list": [
                { "name": "test", "state": "failed", "summary": "2 failed" },
                { "name": "lint", "state": "passed", "summary": null },
            ],
        },
        "listening": true, "localHead": null, "unpushed": 0, "diverged": null,
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn checks(over: Value) -> Value {
    let mut base = json!({
        "outcome": "passed", "passed": 2, "failed": 0, "running": 0, "total": 2, "failing": [],
        "list": [
            { "name": "test", "state": "passed", "summary": null },
            { "name": "lint", "state": "passed", "summary": null },
        ],
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn said(over: Value) -> Vec<(String, Tone)> {
    let change = change(over);
    facts_of(&change, &standing_of(&change))
        .into_iter()
        .map(|fact| (fact.words, fact.tone))
        .collect()
}

fn words_and_icon(change: &ChangeSummary) -> Vec<(String, Option<Icon>, Tone)> {
    facts_of(change, &standing_of(change))
        .into_iter()
        .map(|Said { words, icon, tone }| (words, icon, tone))
        .collect()
}

fn row(text: &str, tone: Tone) -> (String, Tone) {
    (text.to_string(), tone)
}

fn row3(text: &str, icon: Option<Icon>, tone: Tone) -> (String, Option<Icon>, Tone) {
    (text.to_string(), icon, tone)
}

#[test]
fn puts_a_branch_that_has_parted_from_its_pull_request_first_and_leaves_the_next_thing_to_the_task()
{
    let parted = change(json!({
        "diverged": { "kind": "rewritten", "local": 2, "onPullRequest": 1 },
        "localHead": "def456", "unpushed": 2, "checks": checks(json!({})),
    }));
    let standing = standing_of(&parted);
    // A plain push would be refused, so the commits not on it aren't offered as one.
    assert_eq!(standing.blockers, [Blocker::Parted]);
    assert_eq!(standing.next, None);
    assert_eq!(
        words_and_icon(&parted),
        [row3(
            "Branch and PR have parted",
            Some(Icon::Branch),
            Tone::Warm
        )]
    );
}

#[test]
fn counts_commits_not_on_the_pull_request_only_once_the_branchs_head_here_is_known() {
    assert_eq!(
        standing_of(&change(
            json!({ "localHead": null, "unpushed": 3, "checks": checks(json!({})) })
        ))
        .blockers,
        []
    );
    for unpushed in [1, 4] {
        assert_eq!(
            said(
                json!({ "localHead": "def456", "unpushed": unpushed, "checks": checks(json!({})) })
            ),
            [row("All 2 checks passed", Tone::Ok)]
        );
    }
    assert_eq!(
        standing_of(&change(
            json!({ "localHead": "def456", "unpushed": 4, "checks": checks(json!({})) })
        ))
        .next,
        Some(NextThing::Push { commits: 4.0 })
    );
}

#[test]
fn offers_no_push_for_commits_that_go_up_on_their_own_and_says_why_where_althar_held_them() {
    // Going up as the lead's turn ends: nothing for the person to push, and nothing accepted until they're on it.
    let going = change(json!({
        "localHead": "def456", "unpushed": 1, "pushing": { "held": null }, "checks": checks(json!({})),
    }));
    let standing = standing_of(&going);
    assert_eq!(standing.blockers, [Blocker::Going { commits: 1.0 }]);
    assert_eq!(standing.next, None);
    assert_eq!(
        words_and_icon(&going),
        [row3(
            "1 commit going up to the PR",
            Some(Icon::Up),
            Tone::Live
        )]
    );
    assert!(!is_blocked(&standing));
    let failing =
        checks(json!({ "outcome": "failed", "passed": 1, "failed": 1, "failing": ["test"] }));
    // Failing as they go up, the checks run again on them: nothing to ask of the lead until they're on it.
    assert_eq!(
        standing_of(&change(json!({
            "localHead": "def456", "unpushed": 1, "pushing": { "held": null }, "checks": failing,
        })))
        .next,
        None
    );
    // Held: the person's Push, with why it didn't go up beside it.
    let held = change(json!({
        "localHead": "def456", "unpushed": 1,
        "pushing": { "held": "Someone else pushed to PR #1" }, "checks": checks(json!({})),
    }));
    assert_eq!(
        standing_of(&held).next,
        Some(NextThing::Push { commits: 1.0 })
    );
    assert_eq!(
        words_and_icon(&held),
        [row3(
            "Someone else pushed to PR #1",
            Some(Icon::Up),
            Tone::Warm
        )]
    );
    // Where every push is the person's, as before.
    assert_eq!(
        standing_of(&change(
            json!({ "localHead": "def456", "unpushed": 1, "checks": checks(json!({})) })
        ))
        .next,
        Some(NextThing::Push { commits: 1.0 })
    );
}

#[test]
fn offers_no_push_for_commits_that_wait_for_ship_nor_says_they_are_going_up() {
    let held = change(json!({
        "localHead": "def456", "unpushed": 2,
        "pushing": { "held": "Held for Ship", "ship": true }, "checks": checks(json!({})),
    }));
    let standing = standing_of(&held);
    assert_eq!(standing.blockers, [Blocker::Shipping { commits: 2.0 }]);
    assert_eq!(standing.next, None);
    assert_eq!(
        words_and_icon(&held),
        [row3("2 commits not shipped", Some(Icon::Up), Tone::Warm)]
    );
    assert!(!is_blocked(&standing));
}

#[test]
fn says_a_conflict_with_the_branch_it_merges_into_by_name_where_it_is_known_and_asks_the_lead_to_resolve_it()
 {
    let named = change(json!({ "conflicts": true, "target": "main", "checks": checks(json!({})) }));
    assert_eq!(
        words_and_icon(&named)
            .into_iter()
            .map(|one| one.0)
            .collect::<Vec<_>>(),
        ["Conflicts with main"]
    );
    assert_eq!(standing_of(&named).next, Some(NextThing::Resolve));
    // Seen before Althar kept which branch it merges into.
    assert_eq!(
        said(json!({ "conflicts": true, "checks": checks(json!({})) })),
        [row("Has a merge conflict", Tone::Warm)]
    );
    // Not worked out yet is no conflict.
    assert_eq!(
        standing_of(&change(
            json!({ "conflicts": null, "checks": checks(json!({})) })
        ))
        .blockers,
        []
    );
}

#[test]
fn names_the_one_check_that_failed_or_counts_them_when_several_did() {
    assert_eq!(said(json!({})), [row("test failed", Tone::Danger)]);
    let two = checks(
        json!({ "outcome": "failed", "passed": 0, "failed": 2, "failing": ["test", "lint"] }),
    );
    assert_eq!(
        said(json!({ "checks": two })),
        [row("2 checks failed", Tone::Danger)]
    );
    // Failed without a name the host gave.
    assert_eq!(
        said(
            json!({ "checks": checks(json!({ "outcome": "failed", "passed": 1, "failed": 1, "failing": [] })) })
        ),
        [row("1 check failed", Tone::Danger)]
    );
    assert_eq!(
        standing_of(&change(json!({ "checks": two }))).next,
        Some(NextThing::Fix {
            failing: vec!["test".into(), "lint".into()]
        })
    );
}

#[test]
fn waits_on_checks_still_running_with_nothing_to_do_but_wait() {
    let running = change(json!({
        "checks": checks(json!({ "outcome": "running", "passed": 1, "running": 1, "total": 3 })),
    }));
    assert_eq!(
        words_and_icon(&running),
        [row3("Checks running, 1 of 3 passed", None, Tone::Live)]
    );
    assert_eq!(standing_of(&running).next, None);
}

#[test]
fn leaves_skipped_checks_out_of_the_counts() {
    let skipped = json!({ "name": "deploy", "state": "skipped", "summary": null });
    let list = json!([{ "name": "test", "state": "passed", "summary": null }, skipped, skipped]);
    assert_eq!(
        said(json!({ "checks": checks(json!({ "passed": 1, "total": 3, "list": list })) })),
        [row("1 check passed", Tone::Ok)]
    );
    let mut with_e2e = list.as_array().unwrap().clone();
    with_e2e.push(json!({ "name": "e2e", "state": "running", "summary": null }));
    let running = change(json!({
        "checks": checks(json!({ "outcome": "running", "passed": 1, "running": 1, "total": 4, "list": with_e2e })),
    }));
    assert_eq!(
        words_and_icon(&running)
            .into_iter()
            .map(|one| one.0)
            .collect::<Vec<_>>(),
        ["Checks running, 1 of 2 passed"]
    );
}

#[test]
fn holds_on_cancelled_checks_once_the_rest_are_done_as_a_host_holds_a_merge_on_one() {
    let list = |names: &[&str]| -> Value {
        names
            .iter()
            .map(|name| json!({ "name": name, "state": "cancelled", "summary": null }))
            .collect()
    };
    let one =
        change(json!({ "checks": checks(json!({ "passed": 1, "list": list(&["deploy"]) })) }));
    assert_eq!(
        words_and_icon(&one)
            .into_iter()
            .map(|one| (one.0, one.1))
            .collect::<Vec<_>>(),
        [("deploy cancelled".to_string(), Some(Icon::Stop))]
    );
    assert_eq!(standing_of(&one).next, None);
    assert_eq!(
        said(json!({ "checks": checks(json!({ "passed": 0, "list": list(&["deploy", "e2e"]) })) })),
        [row("2 checks cancelled", Tone::Warm)]
    );
    // Run again by Althar, they are running before the host shows them so.
    let again = change(json!({
        "checks": checks(json!({ "outcome": "running", "passed": 1, "list": list(&["deploy"]) })),
    }));
    assert!(matches!(
        standing_of(&again).blockers[..],
        [Blocker::Running { .. }]
    ));
}

#[test]
fn reads_what_blocks_first_then_what_to_do_and_offers_the_push_first_as_it_runs_the_checks_again() {
    let many = change(
        json!({ "localHead": "def456", "unpushed": 2, "conflicts": true, "target": "main" }),
    );
    // The commits are the button's to say; beside a conflict, only that pushing clears it is.
    assert_eq!(
        words_and_icon(&many)
            .into_iter()
            .map(|one| one.0)
            .collect::<Vec<_>>(),
        [
            "The push should resolve the conflict with main",
            "test failed"
        ]
    );
    assert_eq!(
        standing_of(&many).next,
        Some(NextThing::Push { commits: 2.0 })
    );
    let running = change(json!({
        "localHead": "def456", "unpushed": 3,
        "checks": checks(json!({ "outcome": "running", "passed": 1, "running": 1, "total": 3 })),
    }));
    assert_eq!(
        words_and_icon(&running)
            .into_iter()
            .map(|one| one.0)
            .collect::<Vec<_>>(),
        ["Checks running, 1 of 3 passed"]
    );
}

#[test]
fn is_blocked_by_a_conflict_or_failed_checks_unless_pushing_is_what_clears_the_conflict() {
    let blocked = |over: Value| is_blocked(&standing_of(&change(over)));
    assert!(blocked(
        json!({ "conflicts": true, "checks": checks(json!({})) })
    ));
    assert!(blocked(json!({})));
    assert!(!blocked(
        json!({ "localHead": "def456", "unpushed": 5, "conflicts": true, "checks": checks(json!({})) })
    ));
    assert!(!blocked(
        json!({ "localHead": "def456", "unpushed": 5, "checks": checks(json!({})) })
    ));
    assert!(!blocked(json!({
        "checks": checks(json!({ "outcome": "running", "passed": 1, "running": 1, "total": 3 })),
    })));
}

#[test]
fn says_how_the_checks_went_where_nothing_is_in_the_way_green_only_where_every_one_passed() {
    assert_eq!(
        words_and_icon(&change(
            json!({ "checks": checks(json!({ "passed": 1, "total": 1, "list": [] })) })
        )),
        [row3("1 check passed", Some(Icon::Check), Tone::Ok)]
    );
    assert_eq!(
        said(json!({ "checks": checks(json!({})) })),
        [row("All 2 checks passed", Tone::Ok)]
    );
    // One skipped: none is in the way, though not all passed.
    assert_eq!(
        said(json!({ "checks": checks(json!({ "passed": 1, "total": 2, "list": [] })) })),
        [row("1 of 2 checks passed", Tone::Quiet)]
    );
    assert_eq!(
        said(json!({ "checks": null })),
        [row("No checks ran", Tone::Quiet)]
    );
    assert_eq!(
        said(json!({ "checks": checks(json!({ "passed": 0, "total": 0, "list": [] })) })),
        [row("No checks ran", Tone::Quiet)]
    );
    assert_eq!(
        standing_of(&change(json!({ "checks": null }))).next,
        Some(NextThing::Merge)
    );
}

mod only_optional_checks_failed {
    //! A change whose only failures are optional checks (#1117).
    use super::*;

    fn site() -> Value {
        checks(json!({
            "outcome": "failed", "passed": 2, "failed": 1, "total": 3,
            "failing": ["Workers Builds: althar-site"],
            "list": [
                { "name": "check", "state": "passed", "summary": null },
                { "name": "test", "state": "passed", "summary": null },
                { "name": "Workers Builds: althar-site", "state": "failed", "summary": null },
            ],
        }))
    }

    fn needs() -> Value {
        json!([{ "kind": "checks", "state": "met", "have": 2, "need": 2, "required": ["check", "test"] }])
    }

    #[test]
    fn says_the_required_checks_passed_and_the_optional_failure_quietly_never_red() {
        let seen = change(json!({ "checks": site(), "needs": needs() }));
        assert!(!is_blocked(&standing_of(&seen)));
        assert_eq!(
            words_and_icon(&seen),
            [
                row3("All 2 required checks passed", Some(Icon::Check), Tone::Ok),
                row3(
                    "Optional Workers Builds: althar-site failed",
                    None,
                    Tone::Quiet
                ),
            ]
        );
    }

    #[test]
    fn says_a_skipped_required_check_is_met_not_passed_beside_an_optional_failure_still_ready_still_not_red()
     {
        let mut skipped = site();
        skipped["passed"] = json!(1);
        skipped["list"] = json!([
            { "name": "check", "state": "passed", "summary": null },
            { "name": "test", "state": "skipped", "summary": null },
            { "name": "Workers Builds: althar-site", "state": "failed", "summary": null },
        ]);
        let seen = change(json!({ "checks": skipped, "needs": needs() }));
        assert!(!is_blocked(&standing_of(&seen)));
        assert_eq!(
            words_and_icon(&seen),
            [
                row3("All 2 required checks met", Some(Icon::Check), Tone::Ok),
                row3(
                    "Optional Workers Builds: althar-site failed",
                    None,
                    Tone::Quiet
                ),
            ]
        );
    }

    #[test]
    fn says_nothing_green_while_a_required_check_hasnt_reported_yet_and_counts_each_required_name_once()
     {
        // `lint` is required and not yet reported: still to come, not passed.
        let waiting = change(json!({
            "checks": site(),
            "needs": [{
                "kind": "checks", "state": "waiting", "have": 2, "need": 3, "who": ["lint"],
                "required": ["check", "test", "lint"],
            }],
        }));
        assert!(!is_blocked(&standing_of(&waiting)));
        assert_eq!(
            facts_of(&waiting, &standing_of(&waiting))
                .into_iter()
                .map(|fact| (fact.words, fact.tone))
                .collect::<Vec<_>>(),
            [
                row("Checks running, 2 of 3 passed", Tone::Live),
                row("Optional Workers Builds: althar-site failed", Tone::Quiet),
            ]
        );
        // Two runs of `test`: still two required checks.
        let mut twice = site();
        twice["passed"] = json!(3);
        twice["total"] = json!(4);
        twice["list"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "name": "test", "state": "passed", "summary": null }));
        let seen = change(json!({ "checks": twice, "needs": needs() }));
        assert_eq!(
            facts_of(&seen, &standing_of(&seen))[0].words,
            "All 2 required checks passed"
        );
    }

    #[test]
    fn still_says_a_required_failure_in_red_the_optional_one_quietly_after_it() {
        let mut both = site();
        both["failed"] = json!(2);
        both["failing"] = json!(["test", "Workers Builds: althar-site"]);
        let seen = change(json!({ "checks": both, "needs": needs() }));
        assert_eq!(
            facts_of(&seen, &standing_of(&seen))
                .into_iter()
                .map(|fact| (fact.words, fact.tone))
                .collect::<Vec<_>>(),
            [
                row("test failed", Tone::Danger),
                row("Optional Workers Builds: althar-site failed", Tone::Quiet),
            ]
        );
    }
}

mod the_next_thing_in_words {
    use super::*;

    #[test]
    fn keeps_ship_and_the_fix_after_a_merge_actionable_in_place_with_their_own_progress_and_retry_words()
     {
        let ship = NextThing::Ship { commits: 2.0 };
        assert!(done_here(&ship));
        assert_eq!(next_words(&ship), "Ship");
        assert_eq!(doing_words(&ship), "Shipping");
        assert_eq!(label_words(&ship, "PR #12", false), "Ship 2 commits");
        assert_eq!(
            label_words(&ship, "PR #12", true),
            "Try shipping 2 commits again"
        );
        let fix = NextThing::FixAfterMerge {
            words: "PR #12".into(),
        };
        assert!(done_here(&fix));
        assert_eq!(next_words(&fix), "Fix it");
        assert_eq!(doing_words(&fix), "Fixing");
        assert_eq!(
            label_words(&fix, "PR #12", false),
            "The lead fixes them, and its fix goes up as a new pull request after PR #12"
        );
        assert!(done_here(&NextThing::Merge));
        assert!(done_here(&NextThing::Push { commits: 1.0 }));
        assert!(!done_here(&NextThing::Resolve));
        assert!(!done_here(&NextThing::Fix {
            failing: vec!["test".into()]
        }));
    }

    #[test]
    fn promises_a_review_before_ship_only_where_its_plan_actually_has_one() {
        let ship = words().app.shared.ship;
        assert_eq!(
            ship.hint(1.0, true),
            "Its review reads 1 commit first, then they go up"
        );
        assert_eq!(ship.hint(2.0, false), "2 commits go up");
    }

    #[test]
    fn says_each_next_thing_as_its_button_does() {
        assert_eq!(next_words(&NextThing::Merge), "Accept and merge");
        assert_eq!(
            next_words(&NextThing::Push { commits: 1.0 }),
            "Push 1 commit"
        );
        assert_eq!(
            next_words(&NextThing::Push { commits: 3.0 }),
            "Push 3 commits"
        );
        assert_eq!(
            next_words(&NextThing::Resolve),
            "Ask the lead to resolve it"
        );
        assert_eq!(
            next_words(&NextThing::Fix {
                failing: vec!["test".into()]
            }),
            "Ask the lead to fix it"
        );
    }

    #[test]
    fn says_a_push_or_merge_while_it_is_under_way() {
        assert_eq!(doing_words(&NextThing::Merge), "Merging");
        assert_eq!(
            doing_words(&NextThing::Push { commits: 1.0 }),
            "Pushing 1 commit"
        );
        assert_eq!(
            doing_words(&NextThing::Push { commits: 2.0 }),
            "Pushing 2 commits"
        );
    }

    #[test]
    fn names_the_pull_request_the_button_acts_on_for_a_screen_reader_and_that_it_tries_again_after_it_failed()
     {
        let push = |commits: f64| NextThing::Push { commits };
        assert_eq!(
            label_words(&NextThing::Merge, "PR #12", false),
            "Accept and merge PR #12"
        );
        assert_eq!(
            label_words(&NextThing::Merge, "PR #12", true),
            "Try merging PR #12 again"
        );
        assert_eq!(
            label_words(&push(1.0), "PR #12", false),
            "Push 1 commit to PR #12"
        );
        assert_eq!(
            label_words(&push(5.0), "PR #12", false),
            "Push 5 commits to PR #12"
        );
        assert_eq!(
            label_words(&push(1.0), "PR #12", true),
            "Try pushing 1 commit to PR #12 again"
        );
        assert_eq!(
            label_words(&push(5.0), "PR #12", true),
            "Try pushing 5 commits to PR #12 again"
        );
    }
}

mod where_merge_when_checks_pass_is_offered {
    use super::*;

    fn running() -> Value {
        json!({
            "draft": false,
            "checks": checks(json!({
                "outcome": "running", "passed": 1, "running": 1,
                "list": [{ "name": "test", "state": "running", "summary": null }],
            })),
        })
    }

    const IDLE: MergeNow = MergeNow {
        merging: None,
        awaits: false,
        held: false,
        waits_on_ship: false,
    };

    #[test]
    fn goes_by_the_pull_request_alone() {
        // The rule takes no phase, so the card and the parts menu can't differ by it.
        assert!(offers_merge_when_green(&change(running()), IDLE));
    }

    #[test]
    fn is_held_back_by_a_press_under_way_a_hold_commits_waiting_on_ship_or_commits_not_on_the_pull_request()
     {
        let seen = change(running());
        assert!(!offers_merge_when_green(
            &seen,
            MergeNow {
                merging: Some("merging"),
                ..IDLE
            }
        ));
        assert!(!offers_merge_when_green(
            &seen,
            MergeNow {
                awaits: true,
                ..IDLE
            }
        ));
        assert!(!offers_merge_when_green(
            &seen,
            MergeNow { held: true, ..IDLE }
        ));
        assert!(!offers_merge_when_green(
            &seen,
            MergeNow {
                waits_on_ship: true,
                ..IDLE
            }
        ));
        let mut unpushed = running();
        unpushed["unpushed"] = json!(1);
        assert!(!offers_merge_when_green(&change(unpushed), IDLE));
    }

    #[test]
    fn is_not_offered_once_its_checks_pass_or_one_fails() {
        assert!(!offers_merge_when_green(
            &change(json!({ "checks": checks(json!({})) })),
            IDLE
        ));
    }
}
