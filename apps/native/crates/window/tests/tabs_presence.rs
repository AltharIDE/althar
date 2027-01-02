//! Where the person looks, said to the workspace (`features/tabs`: the renderer's `presence.test.ts`).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::testing::FakeCalls;
use althar_contract::ConnectionInfo;
use althar_window::features::tabs::looks::Looks;
use althar_window::features::tabs::presence::{AFTER_FRAME, PRESENCE_LASTS, Presence};
use althar_window::navigation::kept::{Kept, key_of};
use althar_window::navigation::place::Place;
use serde_json::{Value, json};

use support::opened;

/// What a home from before presence said as the window connected: it lists `SayPresence` nowhere.
fn older() -> ConnectionInfo {
    serde_json::from_value(json!({
        "apiVersion": 2,
        "appVersion": "1.0.0",
        "calls": ["ListProjects"],
        "has": ["ListProjects"],
        "hostDeviceId": format!("dev_{}", "2".repeat(32)),
        "identity": {
            "actorId": "person_1",
            "deviceId": format!("dev_{}", "3".repeat(32)),
            "role": "socket",
            "workspaceId": format!("home_{}", "1".repeat(32)),
        },
        "positions": { "logs": [], "workspaceId": format!("home_{}", "1".repeat(32)) },
    }))
    .expect("a connection's information")
}

fn said(calls: &FakeCalls) -> Vec<Value> {
    calls.made_of("SayPresence")
}

#[test]
fn says_the_place_on_show_once_it_shows_the_last_of_a_quick_run_alone_and_again_before_the_home_lets_it_go()
 {
    let opened = opened();
    opened.calls.accept("SayPresence");
    let kept = Rc::new(RefCell::new(Kept::default()));
    kept.borrow_mut().show(&Place::home());
    let presence = Presence::new(&opened.scope, &opened.calls.calls(), kept.clone());
    // Not as the screen is shown, in the frame that shows it: after.
    opened.runtime.run();
    assert!(said(&opened.calls).is_empty());
    opened.runtime.adjust(AFTER_FRAME);
    assert_eq!(said(&opened.calls), [json!({})]);
    // Through three screens at once: only where it stops.
    let change = |change: &dyn Fn(&mut Kept)| {
        change(&mut kept.borrow_mut());
        presence.kept_changed();
    };
    change(&|kept| kept.hide(&key_of(&Place::home()).unwrap()));
    change(&|kept| kept.show(&Place::thread("thr_1")));
    change(&|kept| kept.hide(&key_of(&Place::thread("thr_1")).unwrap()));
    change(&|kept| kept.show(&Place::thread("thr_2")));
    change(&|kept| kept.hide(&key_of(&Place::thread("thr_2")).unwrap()));
    change(&|kept| kept.show(&Place::project("proj_1")));
    opened.runtime.adjust(AFTER_FRAME);
    assert_eq!(
        said(&opened.calls),
        [json!({}), json!({ "projectId": "proj_1" })]
    );
    opened.runtime.adjust(PRESENCE_LASTS / 2);
    assert_eq!(said(&opened.calls).len(), 3);
    assert_eq!(said(&opened.calls)[2], json!({ "projectId": "proj_1" }));
    drop(presence);
    opened.runtime.adjust(PRESENCE_LASTS);
    assert_eq!(said(&opened.calls).len(), 3);
}

#[test]
fn says_it_again_as_the_watch_begins_again_the_home_having_forgotten_it_with_the_connection() {
    let opened = opened();
    opened.calls.accept("SayPresence");
    let kept = Rc::new(RefCell::new(Kept::default()));
    kept.borrow_mut().show(&Place::thread("thr_1"));
    let presence = Presence::new(&opened.scope, &opened.calls.calls(), kept);
    opened.runtime.adjust(AFTER_FRAME);
    presence.listening();
    opened.runtime.adjust(AFTER_FRAME);
    assert_eq!(
        said(&opened.calls),
        [
            json!({ "threadId": "thr_1" }),
            json!({ "threadId": "thr_1" })
        ]
    );
    drop(presence);
}

#[test]
fn says_nothing_to_a_home_from_before_presence() {
    let opened = opened();
    opened.calls.accept("SayPresence");
    let kept = Rc::new(RefCell::new(Kept::default()));
    kept.borrow_mut().show(&Place::home());
    opened.calls.connected(older());
    drop(Presence::new(&opened.scope, &opened.calls.calls(), kept));
    opened.runtime.adjust(PRESENCE_LASTS);
    assert!(said(&opened.calls).is_empty());
}

#[test]
fn a_window_tells_its_workspace_each_place_of_its_own_until_it_looks_at_none() {
    let opened = opened();
    opened.calls.accept("SayPresence");
    let looks = Looks::new(opened.workspace.clone(), Some(&Place::home()));
    assert!(looks.tells(&opened.workspace));
    opened.runtime.adjust(AFTER_FRAME);
    looks.at(Some(&Place::home()));
    looks.at(Some(&Place::thread("thr_1")));
    opened.runtime.adjust(AFTER_FRAME);
    let told = [json!({}), json!({ "threadId": "thr_1" })];
    assert_eq!(said(&opened.calls), told);
    // Settings are no place of the workspace's: nothing is said of them, nor where the person was any more.
    looks.at(Some(&Place::settings("general")));
    opened.runtime.adjust(PRESENCE_LASTS);
    assert_eq!(said(&opened.calls), told);
    looks.at(Some(&Place::project("proj_1")));
    opened.runtime.adjust(AFTER_FRAME);
    assert_eq!(said(&opened.calls)[2], json!({ "projectId": "proj_1" }));
    drop(looks);
    opened.runtime.adjust(PRESENCE_LASTS);
    assert_eq!(said(&opened.calls).len(), 3);
}
