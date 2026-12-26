//! Althar's settings the workspace keeps, as Settings changes them (the renderer's `useCoAuthor`, `useReviewSeal`,
//! `usePlansAndReviews`, `useNewProjectDefaults`, `useAgentsAtOnce` and the rest).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::{Again, keys};
use althar_contract::{
    AppSettings, AppSettingsRunOutside, ErrorCode, ErrorCodeNotFound, Lane, ShipRoute,
};
use althar_window::features::settings::choices::Choices;
use serde_json::{Value, json};

use support::{Opened, opened};

struct Set {
    opened: Opened,
    choices: Choices,
}

fn set() -> Set {
    let opened = opened();
    let kept = Rc::new(RefCell::new(json!({
        "agentsAtOnce": { "count": 6, "own": null, "machine": { "count": 6, "memory": 32, "cores": 10 } },
        "automationsPaused": false,
        "coAuthor": { "on": true, "line": "Co-authored-by: Althar <ai@althar.ai>" },
        "folderWait": "week",
        "newProjects": {
            "accountStrategy": "most_room", "afterMergeReview": "major", "end": "draft", "moveIssues": true,
            "postScreenshots": false, "pushCommits": true, "resolveConflicts": true, "rotateAccounts": true,
            "usageLimit": "move",
        },
        "plansAndReviews": { "countdown": 25, "rounds": 3, "roundsOut": "settled" },
        "postTeamReviews": false,
        "reviewSeal": { "on": true, "style": "ring" },
    })));
    opened
        .calls
        .answer("GetSettings", move |_| Ok(kept.borrow().clone()));
    let choices = Choices::new(opened.workspace.clone(), &opened.scope);
    opened.runtime.run();
    Set { opened, choices }
}

impl Set {
    fn now(&self) -> Rc<AppSettings> {
        self.choices.settings().expect("the settings, read")
    }

    /// What `tag` was asked, without its command's id.
    fn asked(&self, tag: &str) -> Vec<Value> {
        let mut made = self.opened.calls.made_of(tag);
        for one in &mut made {
            one.as_object_mut().expect("a payload").remove("commandId");
        }
        made
    }
}

#[test]
fn shows_a_change_at_once_and_asks_for_that_alone() {
    let one = set();
    for tag in [
        "SetCoAuthor",
        "SetPlansAndReviews",
        "SetNewProjectDefaults",
        "SetRunOutside",
    ] {
        one.opened.calls.accept(tag);
    }
    one.choices.set_co_author(false);
    assert!(!one.now().co_author.on, "at once");
    one.choices.set_plans(&json!({ "countdown": 60 }));
    let plans = one.now().plans_and_reviews.clone();
    assert_eq!((plans.countdown, plans.rounds), (60, 3));
    // Choosing the first account says they don't take turns.
    one.choices
        .set_defaults(&json!({ "accountStrategy": "first" }));
    assert!(!one.now().new_projects.rotate_accounts);
    one.choices.set_run_outside(AppSettingsRunOutside::Safe);
    one.opened.runtime.run();
    assert_eq!(one.asked("SetCoAuthor"), [json!({ "on": false })]);
    assert_eq!(
        one.asked("SetPlansAndReviews"),
        [json!({ "countdown": 60 })]
    );
    assert_eq!(
        one.asked("SetNewProjectDefaults"),
        [json!({ "accountStrategy": "first" })]
    );
    assert_eq!(one.asked("SetRunOutside"), [json!({ "to": "safe" })]);
}

#[test]
fn reads_again_what_was_kept_where_a_change_isnt_and_says_so_of_that_setting_alone() {
    let one = set();
    one.opened.calls.refuse(
        "SetReviewSeal",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    one.choices.set_seal(false);
    assert!(!one.now().review_seal.on);
    one.opened.runtime.run();
    assert!(one.now().review_seal.on, "as the runtime kept it");
    assert!(one.choices.seal.failed() && !one.choices.co_author.failed());
}

#[test]
fn a_number_of_ones_own_goes_back_to_the_machines() {
    let one = set();
    one.opened.calls.accept("SetAgentsAtOnce");
    one.choices.set_at_once(Some(9));
    let read = |one: &Set| serde_json::to_value(&one.now().agents_at_once).unwrap();
    assert_eq!(
        (read(&one)["count"].as_i64(), read(&one)["own"].as_i64()),
        (Some(9), Some(9))
    );
    one.choices.set_at_once(None);
    assert_eq!(
        (read(&one)["count"].as_i64(), read(&one)["own"].as_i64()),
        (Some(6), None)
    );
    one.opened.runtime.run();
    assert_eq!(
        one.asked("SetAgentsAtOnce"),
        [json!({ "count": 9 }), json!({ "count": null })]
    );
}

/// Two steps of the slider, a read of the settings begun between them: it brings what was there before the second, which
/// a third step would then count from.
#[test]
fn a_read_begun_before_a_change_doesnt_put_the_old_number_back() {
    let one = set();
    let calls = &one.opened.calls;
    calls.accept("SetAgentsAtOnce");
    one.choices.set_at_once(Some(2));
    one.opened.runtime.run();
    // The feed says they changed, and they are being read as the next step is taken.
    calls.hold("GetSettings");
    let reads = one.opened.workspace.reads();
    reads.invalidate(&keys::settings().key, Again::Shown, Lane::Immediate);
    one.opened.runtime.run();
    calls.hold("SetAgentsAtOnce");
    one.choices.set_at_once(Some(3));
    calls.let_go("GetSettings");
    one.opened.runtime.run();
    let read = serde_json::to_value(&one.now().agents_at_once).unwrap();
    assert_eq!(read["count"].as_i64(), Some(3));
}

/// Ship's Make this my default: the way every Ship goes until another is chosen, or each task's own again.
#[test]
fn keeps_the_way_the_persons_ships_go() {
    let one = set();
    one.opened.calls.accept("SetShipRoute");
    assert_eq!(one.now().ship_route, None);
    let merged = json!({ "far": "merge", "review": true });
    let route: ShipRoute = serde_json::from_value(merged.clone()).unwrap();
    one.choices.set_ship_route(Some(route.clone()));
    assert_eq!(one.now().ship_route, Some(route), "at once");
    one.choices.set_ship_route(None);
    assert_eq!(one.now().ship_route, None);
    one.opened.runtime.run();
    assert_eq!(
        one.asked("SetShipRoute"),
        [json!({ "route": merged }), json!({ "route": null })]
    );
}
