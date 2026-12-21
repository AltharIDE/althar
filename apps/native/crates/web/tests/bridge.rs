//! Ports `apps/desktop/tests/main/browser/bridge.test.ts`: how the runtime's tools reach the page beside a
//! conversation (ADR-100): the page an owner id names is a task's or a project's, every field of a call is checked,
//! and what can't be read is answered in words.
//!
//! Skipped, because they test Electron's and the process wiring, not logic that is pure:
//! - `answers_the_runtime_process_to_the_process_that_asked`, `ends_a_call_the_runtime_gave_up_on_and_answers_it_no_more`,
//!   `drives_a_request_once_where_the_same_one_comes_twice_while_it_is_under_way` and
//!   `ignores_every_other_sender_nothing_is_driven_and_nothing_is_answered`: they need `bridgeOf` with a driven `Pages`,
//!   `AbortController`s and the `isRuntime` sender check. Only the reading of the message is ported (below).
//! - `has_no_channel_by_which_a_window_or_a_page_drives_a_page`: it needs `electron`'s `ipcMain` and `ipc.ts`.
//! - `is_a_tasks_or_a_projects_named_by_the_runtime_from_the_session_and_no_other` and
//!   `gives_the_test_hook_the_same_path_with_no_sender_to_check`: they drive a page through `Pages`; what they say of
//!   the owner and the call read is covered by the ported `reads_*` and `is_refused_in_words_*` tests.
//! - `says_what_went_wrong_where_driving_the_page_throws_never_throwing_itself`: only its words are ported.
//! - In `refuses_what_is_not_a_call_an_operation_it_does_not_have_and_fields_of_the_wrong_kind` and
//!   `keeps_the_choices_to_a_hundred_strings_and_a_wait_to_the_seconds_it_may_last`, the `NaN` and infinite numbers:
//!   JSON can't carry them to Rust, so they can't arrive.

use althar_web::bridge::{
    Button, Incoming, LogKind, PAGE_OPS, PageCall, PageMoveWord, PageTarget, PageViewport,
    ScrollTo, call_of, could_not, parse_message, read_request,
};
use althar_web::cookies::OwnerKind;
use serde_json::{Value, json};

const BAD: &str = "That isn’t a request Althar’s pages take.";
const SAY: &str = "Say which element: a ref from page_snapshot, or a CSS selector.";
const NOT_AN_ADDRESS: &str =
    "That isn’t a web address. Give one such as http://localhost:5173/ or example.com.";

fn task() -> String {
    format!("task_{}", "a1".repeat(16))
}

fn project() -> String {
    format!("proj_{}", "b2".repeat(16))
}

fn bad(value: Value) {
    assert_eq!(call_of(&value), Err(BAD), "{value}");
}

fn rf(name: &str) -> Option<PageTarget> {
    Some(PageTarget::Ref(name.to_string()))
}

fn sel(name: &str) -> Option<PageTarget> {
    Some(PageTarget::Selector(name.to_string()))
}

#[test]
fn leaves_alone_a_message_that_is_not_a_page_call() {
    for message in [
        json!(null),
        json!("page"),
        json!(7),
        json!({"type": "screenshot"}),
        json!({"type": "pages"}),
        json!({}),
    ] {
        assert_eq!(parse_message(&message), Incoming::NotForPages, "{message}");
    }
}

#[test]
fn has_no_one_to_answer_where_a_call_names_no_request() {
    let long = "x".repeat(101);
    for request_id in [json!(null), json!(""), json!(7), json!(long)] {
        let message = json!({"type": "page", "requestId": request_id, "owner": task(), "call": {"op": "state"}});
        assert_eq!(parse_message(&message), Incoming::NoRequest, "{request_id}");
    }
    let message = json!({"type": "page", "owner": task(), "call": {"op": "state"}});
    assert_eq!(parse_message(&message), Incoming::NoRequest);
    let whole =
        json!({"type": "page", "requestId": "r1", "owner": task(), "call": {"op": "state"}});
    assert_eq!(
        parse_message(&whole),
        Incoming::Call {
            request_id: "r1",
            owner: &whole["owner"],
            call: &whole["call"]
        }
    );
    let cancel = json!({"type": "page-cancel", "requestId": "r1"});
    assert_eq!(
        parse_message(&cancel),
        Incoming::Cancel { request_id: "r1" }
    );
}

#[test]
fn is_refused_in_words_where_the_id_is_anything_else_and_nothing_is_driven() {
    let owners = [
        json!(null),
        json!(7),
        json!(""),
        json!("task_1"),
        json!(format!("task_{}", "A1".repeat(16))),
        json!(format!("repo_{}", "a1".repeat(16))),
        json!(format!("{}/../x", task())),
        json!({"id": task()}),
    ];
    for owner in owners {
        assert_eq!(
            read_request(&owner, &json!({"op": "state"})),
            Err("That isn’t a page Althar can open.".to_string()),
            "{owner}"
        );
    }
    let (owner, call) = read_request(&json!(task()), &json!({"op": "state"})).unwrap();
    assert_eq!(
        (owner.kind, owner.id.as_str(), call),
        (OwnerKind::Task, task().as_str(), PageCall::State)
    );
    let (owner, _) = read_request(&json!(project()), &json!({"op": "state"})).unwrap();
    assert_eq!((owner.kind, owner.id), (OwnerKind::Project, project()));
    assert_eq!(
        read_request(&json!(task()), &json!({"op": "drive"})),
        Err(BAD.to_string())
    );
}

#[test]
fn says_what_went_wrong_where_driving_the_page_throws_never_throwing_itself() {
    assert_eq!(
        could_not("Object has been destroyed"),
        "The page couldn’t do that: Object has been destroyed"
    );
}

/// Every call the tools make, whole, and the call it reads as.
fn calls() -> Vec<(Value, PageCall)> {
    vec![
        (json!({"op": "state"}), PageCall::State),
        (
            json!({"op": "open", "url": "localhost:5173"}),
            PageCall::Open {
                url: "localhost:5173".into(),
            },
        ),
        (
            json!({"op": "move", "move": "back"}),
            PageCall::Move {
                r#move: PageMoveWord::Back,
            },
        ),
        (
            json!({"op": "viewport", "viewport": "phone"}),
            PageCall::Viewport {
                viewport: PageViewport::Phone,
            },
        ),
        (
            json!({"op": "snapshot", "target": null}),
            PageCall::Snapshot { target: None },
        ),
        (
            json!({"op": "snapshot", "target": {"ref": "e3"}}),
            PageCall::Snapshot { target: rf("e3") },
        ),
        (
            json!({"op": "screenshot", "target": {"selector": "main > .list"}, "fullPage": false}),
            PageCall::Screenshot {
                target: sel("main > .list"),
                full_page: false,
            },
        ),
        (
            json!({"op": "logs", "since": 0, "kind": "all"}),
            PageCall::Logs {
                since: 0,
                kind: LogKind::All,
            },
        ),
        (
            json!({"op": "click", "target": {"ref": "e12"}, "button": "left", "double": false}),
            PageCall::Click {
                target: PageTarget::Ref("e12".into()),
                button: Button::Left,
                double: false,
            },
        ),
        (
            json!({"op": "hover", "target": {"selector": ".menu"}}),
            PageCall::Hover {
                target: PageTarget::Selector(".menu".into()),
            },
        ),
        (
            json!({"op": "type", "target": {"ref": "e5"}, "text": "refund", "replace": true, "submit": false}),
            PageCall::Type {
                target: PageTarget::Ref("e5".into()),
                text: "refund".into(),
                replace: true,
                submit: false,
            },
        ),
        (
            json!({"op": "press", "key": "Control+A", "target": null}),
            PageCall::Press {
                key: "Control+A".into(),
                target: None,
            },
        ),
        (
            json!({"op": "scroll", "target": null, "to": "down", "by": null}),
            PageCall::Scroll {
                target: None,
                to: Some(ScrollTo::Down),
                by: None,
            },
        ),
        (
            json!({"op": "select", "target": {"ref": "e8"}, "values": ["es"]}),
            PageCall::Select {
                target: PageTarget::Ref("e8".into()),
                values: vec!["es".into()],
            },
        ),
        (
            json!({"op": "wait", "text": "Saved", "gone": null, "target": null, "seconds": 10}),
            PageCall::Wait {
                text: Some("Saved".into()),
                gone: None,
                target: None,
                seconds: 10.0,
            },
        ),
        (
            json!({"op": "evaluate", "script": "document.title"}),
            PageCall::Evaluate {
                script: "document.title".into(),
            },
        ),
        (
            json!({"op": "dialog", "accept": true, "text": null}),
            PageCall::Dialog {
                accept: true,
                text: None,
            },
        ),
        (
            json!({"op": "dialog", "accept": false, "text": "a prompt’s answer"}),
            PageCall::Dialog {
                accept: false,
                text: Some("a prompt’s answer".into()),
            },
        ),
    ]
}

#[test]
fn covers_every_operation_there_is() {
    let made = calls();
    for op in PAGE_OPS {
        assert!(made.iter().any(|(json, _)| json["op"] == op), "{op}");
    }
}

#[test]
fn reads_every_call_whole_as_the_tools_make_it() {
    for (json, call) in calls() {
        assert_eq!(call_of(&json), Ok(call.clone()), "{json}");
        // And what is said back is read the same.
        let said = serde_json::to_value(&call).unwrap();
        assert_eq!(said["op"], json["op"]);
        assert_eq!(call_of(&said), Ok(call), "{said}");
    }
    // The shape the runtime sends is the one that is read.
    let click = PageCall::Click {
        target: PageTarget::Ref("e12".into()),
        button: Button::Left,
        double: false,
    };
    assert_eq!(
        serde_json::to_value(click).unwrap(),
        json!({"op": "click", "target": {"ref": "e12"}, "button": "left", "double": false})
    );
}

#[test]
fn takes_a_target_a_tool_left_out_where_it_is_optional_as_none() {
    assert_eq!(
        call_of(&json!({"op": "snapshot"})),
        Ok(PageCall::Snapshot { target: None })
    );
    assert_eq!(
        call_of(&json!({"op": "press", "key": "Enter"})),
        Ok(PageCall::Press {
            key: "Enter".into(),
            target: None
        })
    );
    assert_eq!(
        call_of(&json!({"op": "scroll"})),
        Ok(PageCall::Scroll {
            target: None,
            to: None,
            by: None
        })
    );
}

#[test]
fn names_exactly_one_of_a_ref_and_a_selector_and_a_ref_is_one_the_snapshot_gives() {
    let long = "a".repeat(4_001);
    let targets = [
        json!({"ref": "e1", "selector": ".a"}),
        json!({}),
        json!({"ref": "x1"}),
        json!({"ref": "e"}),
        json!({"ref": "e12345678901"}),
        json!({"ref": 5}),
        json!({"selector": ""}),
        json!({"selector": long}),
        json!({"selector": 3}),
        json!("e1"),
    ];
    for target in targets {
        assert_eq!(
            call_of(&json!({"op": "hover", "target": target})),
            Err(BAD),
            "{target}"
        );
    }
    let longest = "a".repeat(4_000);
    assert_eq!(
        call_of(&json!({"op": "hover", "target": {"selector": longest}})),
        Ok(PageCall::Hover {
            target: PageTarget::Selector(longest)
        })
    );
}

#[test]
fn says_to_name_an_element_where_an_action_needs_one() {
    assert_eq!(
        call_of(&json!({"op": "click", "button": "left", "double": false})),
        Err(SAY)
    );
    assert_eq!(call_of(&json!({"op": "hover", "target": null})), Err(SAY));
    assert_eq!(
        call_of(&json!({"op": "type", "text": "a", "replace": true, "submit": false})),
        Err(SAY)
    );
    assert_eq!(call_of(&json!({"op": "select", "values": ["a"]})), Err(SAY));
}

#[test]
fn refuses_what_is_not_a_call_an_operation_it_does_not_have_and_fields_of_the_wrong_kind() {
    for value in [
        json!(null),
        json!("click"),
        json!(7),
        json!([]),
        json!({}),
        json!({"op": "drive"}),
        json!({"op": 5}),
        json!({"op": "constructor"}),
        json!({"op": "__proto__"}),
    ] {
        bad(value);
    }
    bad(json!({"op": "move", "move": "sideways"}));
    bad(json!({"op": "viewport", "viewport": "watch"}));
    bad(json!({"op": "screenshot", "target": null}));
    bad(json!({"op": "logs", "since": -1, "kind": "all"}));
    bad(json!({"op": "logs", "since": 1.5, "kind": "all"}));
    bad(json!({"op": "logs", "since": 0, "kind": "everything"}));
    bad(json!({"op": "click", "target": {"ref": "e1"}, "button": "back", "double": false}));
    bad(json!({"op": "click", "target": {"ref": "e1"}, "button": "left", "double": "yes"}));
    bad(
        json!({"op": "type", "target": {"ref": "e1"}, "text": 5, "replace": true, "submit": false}),
    );
    bad(
        json!({"op": "type", "target": {"ref": "e1"}, "text": "a", "replace": "yes", "submit": false}),
    );
    bad(json!({"op": "scroll", "target": null, "to": "sideways", "by": null}));
    bad(json!({"op": "scroll", "target": null, "to": null, "by": 1_000_000}));
    assert_eq!(
        call_of(&json!({"op": "scroll", "target": null, "to": "top", "by": -100_000})),
        Ok(PageCall::Scroll {
            target: None,
            to: Some(ScrollTo::Top),
            by: Some(-100_000.0)
        })
    );
}

#[test]
fn keeps_every_string_to_its_length_and_refuses_a_nul_in_one() {
    assert_eq!(
        call_of(&json!({"op": "open", "url": ""})),
        Err(NOT_AN_ADDRESS)
    );
    assert_eq!(
        call_of(&json!({"op": "open", "url": format!("http://a.test/{}", "x".repeat(8_192))})),
        Err(NOT_AN_ADDRESS)
    );
    assert_eq!(
        call_of(&json!({"op": "open", "url": "http://a.test/\u{0}"})),
        Err(NOT_AN_ADDRESS)
    );
    let one = |text: String| json!({"op": "type", "target": {"ref": "e1"}, "text": text, "replace": true, "submit": false});
    assert!(matches!(
        call_of(&one("x".repeat(20_000))),
        Ok(PageCall::Type { .. })
    ));
    assert_eq!(call_of(&one("x".repeat(20_001))), Err(BAD));
    assert_eq!(call_of(&one("a\u{0}b".into())), Err(BAD));
    bad(json!({"op": "press", "key": "k".repeat(65), "target": null}));
    bad(json!({"op": "press", "key": "", "target": null}));
    bad(json!({"op": "evaluate", "script": ""}));
    assert!(matches!(
        call_of(&json!({"op": "evaluate", "script": "x".repeat(20_000)})),
        Ok(PageCall::Evaluate { .. })
    ));
    bad(json!({"op": "evaluate", "script": "x".repeat(20_001)}));
    bad(json!({"op": "evaluate", "script": 7}));
    assert_eq!(
        call_of(&json!({"op": "dialog", "accept": true})),
        Ok(PageCall::Dialog {
            accept: true,
            text: None
        })
    );
    assert_eq!(
        call_of(&json!({"op": "dialog", "accept": true, "text": ""})),
        Ok(PageCall::Dialog {
            accept: true,
            text: Some(String::new())
        })
    );
    bad(json!({"op": "dialog", "accept": "yes"}));
    bad(json!({"op": "dialog"}));
    bad(json!({"op": "dialog", "accept": true, "text": 7}));
    bad(json!({"op": "dialog", "accept": true, "text": "x".repeat(20_001)}));
    // Lengths are counted as JavaScript counts them, in UTF-16 code units: an emoji is two.
    bad(json!({"op": "press", "key": "😀".repeat(33), "target": null}));
    assert!(call_of(&json!({"op": "press", "key": "😀".repeat(32), "target": null})).is_ok());
}

#[test]
fn keeps_the_choices_to_a_hundred_strings_and_a_wait_to_the_seconds_it_may_last() {
    let select = |values: Value| json!({"op": "select", "target": {"ref": "e1"}, "values": values});
    bad(select(json!([])));
    bad(select(json!(vec!["a"; 101])));
    assert!(matches!(
        call_of(&select(json!(vec!["a"; 100]))),
        Ok(PageCall::Select { .. })
    ));
    bad(select(json!([5])));
    for seconds in [json!(0), json!(0.5), json!(61), json!("10")] {
        bad(json!({"op": "wait", "text": "a", "gone": null, "target": null, "seconds": seconds}));
    }
    for seconds in [1.0, 10.0, 60.0] {
        let read = call_of(
            &json!({"op": "wait", "text": null, "gone": null, "target": null, "seconds": seconds}),
        );
        assert_eq!(
            read,
            Ok(PageCall::Wait {
                text: None,
                gone: None,
                target: None,
                seconds
            })
        );
    }
    bad(json!({"op": "wait", "text": "", "gone": null, "target": null, "seconds": 5}));
    bad(json!({"op": "wait", "text": "a".repeat(501), "gone": null, "target": null, "seconds": 5}));
}

#[test]
fn doesnt_carry_anything_it_was_not_meant_to_extra_fields_are_left_behind() {
    assert_eq!(
        call_of(&json!({"op": "state", "owner": "task_x", "extra": true})),
        Ok(PageCall::State)
    );
    assert_eq!(
        call_of(&json!({"op": "open", "url": "http://a.test/", "owner": "task_x"})),
        Ok(PageCall::Open {
            url: "http://a.test/".into()
        })
    );
}
