//! Ports `apps/desktop/tests/main/browser/drive.test.ts`: what an agent driving a page beside its conversation needs
//! that has no browser in it: the keys it presses, how the person's own input is told from its, the log of what the
//! page said and what failed, what the in-page driver may answer (read as untrusted), and every answer in words.
//!
//! Every case is ported. In the case that reads a PNG's size, Node's `Buffer` is `Vec<u8>` and `base64`; the
//! `locatedOf` case's bad answers are the same list as JSON values, and `undefined` fields are absent keys.

use althar_web::devices::Viewport;
use althar_web::drive::keys::{chord_of, key_events, keydowns, modifier};
use althar_web::drive::logs::{
    CAPACITY, LogKind, LogLevel, MOST_READ, Which, log_words, logs_of, read_logs, trouble_since,
};
use althar_web::drive::read::{
    answer_of, chosen_of, described_of, done_of, filled_of, input_of, layout_of, located_of,
    scrolled_of, snapshot_of,
};
use althar_web::drive::words::{
    self, Cause, DialogType, PageDialog, PageFacts, PageLine, Place, Refusal, SignInService, Whose,
    acted, answered_words, dialog_of, dialog_words, line_words, moved_words, refusal_words,
    sign_in_words, state_words, viewport_words,
};
use althar_web::drive::{Hand, person_used, png_size};
use althar_web::driving::{Failed, Found, Point};
use althar_web::picked::{BoxRect, PageSize, Picked, picked_of};
use base64::Engine;
use serde_json::{Value, json};

fn picked_json() -> Value {
    json!({
        "selector": "button.save",
        "label": "button.save",
        "text": "Save",
        "rect": { "x": 10, "y": 20, "width": 80, "height": 32 },
        "font": "14px · 500 · Inter",
        "colour": "#000000",
        "background": "#ffffff",
        "page": { "width": 640, "height": 700 },
    })
}

fn picked() -> Picked {
    Picked {
        selector: "button.save".into(),
        label: "button.save".into(),
        text: "Save".into(),
        rect: BoxRect {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 32.0,
        },
        font: "14px · 500 · Inter".into(),
        colour: "#000000".into(),
        background: "#ffffff".into(),
        page: PageSize {
            width: 640.0,
            height: 700.0,
        },
    }
}

fn found_json() -> Value {
    json!({
        "ok": true,
        "ref": "e12",
        "role": "button",
        "name": "Save",
        "rect": { "x": 10, "y": 20, "width": 80, "height": 32 },
        "at": { "x": 50, "y": 36 },
        "picked": picked_json(),
        "covered": null,
        "disabled": false,
        "editable": false,
        "inView": true,
    })
}

fn found() -> Found {
    Found {
        r#ref: "e12".into(),
        role: "button".into(),
        name: "Save".into(),
        rect: BoxRect {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 32.0,
        },
        at: Point { x: 50.0, y: 36.0 },
        picked: picked(),
        covered: None,
        disabled: false,
        editable: false,
        in_view: true,
    }
}

/// The found element's JSON with some fields replaced (a `Null` removes none; `remove` takes keys away).
fn found_with(changes: Value, remove: &[&str]) -> Value {
    let mut value = found_json();
    let object = value.as_object_mut().unwrap();
    for (key, new) in changes.as_object().unwrap() {
        object.insert(key.clone(), new.clone());
    }
    for key in remove {
        object.remove(*key);
    }
    value
}

// ─── keys ──────────────────────────────────────────────────────────────

fn names(key: &str, mac: bool) -> Result<Vec<String>, String> {
    chord_of(key, mac).map(|strokes| strokes.into_iter().map(|stroke| stroke.key).collect())
}

fn ok(list: &[&str]) -> Result<Vec<String>, String> {
    Ok(list.iter().map(|s| s.to_string()).collect())
}

#[test]
fn keys_reads_names_aliases_single_characters_and_function_keys() {
    assert_eq!(names("Enter", false), ok(&["Enter"]));
    assert_eq!(names("return", false), ok(&["Enter"]));
    assert_eq!(names("esc", false), ok(&["Escape"]));
    assert_eq!(names("PageDown", false), ok(&["PageDown"]));
    assert_eq!(names("arrowdown", false), ok(&["ArrowDown"]));
    assert_eq!(names("F5", false), ok(&["F5"]));
    assert_eq!(names("Space", false), ok(&[" "]));
    assert_eq!(names("a", false), ok(&["a"]));
    assert_eq!(names("/", false), ok(&["/"]));
    assert_eq!(names("é", false), ok(&["é"]));
}

#[test]
fn keys_reads_chords_modifiers_first_control_or_meta_as_the_systems_own() {
    assert_eq!(names("Control+A", false), ok(&["Control", "a"]));
    assert_eq!(names("Shift+Tab", false), ok(&["Shift", "Tab"]));
    assert_eq!(names("ctrl+shift+k", false), ok(&["Control", "Shift", "K"]));
    assert_eq!(names("ControlOrMeta+K", true), ok(&["Meta", "k"]));
    assert_eq!(names("ControlOrMeta+K", false), ok(&["Control", "k"]));
    assert_eq!(names("Cmd+Option+I", false), ok(&["Meta", "Alt", "i"]));
    assert_eq!(names("Control++", false), ok(&["Control", "+"]));
    assert_eq!(names("+", false), ok(&["+"]));
    assert_eq!(names("Shift", false), ok(&["Shift"]));
}

#[test]
fn keys_says_what_it_doesnt_know_with_what_it_does() {
    let long = "a".repeat(65);
    for bad in [
        "",
        "Fn",
        "Control+Banana",
        "Control+Control+A",
        "Banana+A",
        long.as_str(),
    ] {
        let why = names(bad, false).expect_err(bad);
        assert!(
            why.contains("isn’t a key I know. Use a name such as Enter"),
            "{bad}: {why}"
        );
    }
}

#[test]
fn keys_sends_a_chords_keys_down_in_order_and_up_in_reverse_the_page_typing_only_what_no_shortcut_holds()
 {
    let strokes = chord_of("Control+A", false).unwrap();
    let events = key_events(&strokes, false);
    let said: Vec<String> = events
        .iter()
        .map(|one| {
            format!(
                "{} {} {}",
                one["type"].as_str().unwrap(),
                one["key"].as_str().unwrap(),
                one["modifiers"]
            )
        })
        .collect();
    let control = modifier::CONTROL;
    assert_eq!(
        said,
        vec![
            format!("rawKeyDown Control {control}"),
            format!("rawKeyDown a {control}"),
            format!("keyUp a {control}"),
            format!("keyUp Control {control}"),
        ]
    );
    assert!(!events.iter().any(|one| one.get("text").is_some()));
    assert_eq!(keydowns(&strokes), 2);
}

#[test]
fn keys_types_the_character_of_a_plain_key_and_enter_as_a_return() {
    let letter = chord_of("Shift+a", false).unwrap();
    let enter = chord_of("Enter", false).unwrap();
    let second = &key_events(&letter, false)[1];
    assert_eq!(second["type"], "keyDown");
    assert_eq!(second["key"], "A");
    assert_eq!(second["text"], "A");
    assert_eq!(second["code"], "KeyA");
    assert_eq!(second["windowsVirtualKeyCode"], 65);
    let first = &key_events(&enter, false)[0];
    assert_eq!(first["type"], "keyDown");
    assert_eq!(first["key"], "Enter");
    assert_eq!(first["text"], "\r");
    assert_eq!(first["windowsVirtualKeyCode"], 13);
}

#[test]
fn keys_gives_a_mac_its_editing_command_for_a_shortcut_which_its_keyboard_layer_would_have_said() {
    let strokes = chord_of("ControlOrMeta+A", true).unwrap();
    let mac = &key_events(&strokes, true)[1];
    assert_eq!(mac["key"], "a");
    assert_eq!(mac["modifiers"], modifier::META);
    assert_eq!(mac["commands"], json!(["selectAll"]));
    assert!(key_events(&strokes, false)[1].get("commands").is_none());
}

// ─── the person's input wins ───────────────────────────────────────────

#[test]
fn the_persons_input_is_the_person_when_the_page_counts_more_real_inputs_than_the_lead_sent() {
    let mut hand = Hand {
        baseline: 4.0,
        injected: 1.0,
    };
    assert!(!person_used(&mut hand, Some(5.0)));
    assert!(person_used(&mut hand, Some(6.0)));
    hand.injected = 3.0;
    assert!(!person_used(&mut hand, Some(7.0)));
    assert!(person_used(&mut hand, Some(8.0)));
}

#[test]
fn the_persons_input_begins_again_at_a_new_document_which_counts_from_none() {
    let mut hand = Hand {
        baseline: 9.0,
        injected: 2.0,
    };
    assert!(!person_used(&mut hand, Some(0.0)));
    assert_eq!(
        hand,
        Hand {
            baseline: 0.0,
            injected: 0.0
        }
    );
    assert!(person_used(&mut hand, Some(2.0)));
}

#[test]
fn the_persons_input_cant_tell_where_the_page_doesnt_say() {
    assert!(!person_used(
        &mut Hand {
            baseline: 0.0,
            injected: 0.0
        },
        None
    ));
    assert_eq!(input_of(&json!(3)), Some(3.0));
    assert_eq!(input_of(&json!(-1)), None);
    assert_eq!(input_of(&json!("3")), None);
    // JSON has no NaN; a page's NaN arrives as null.
    assert_eq!(input_of(&Value::Null), None);
}

// ─── the log of what the page said ─────────────────────────────────────

#[test]
fn the_log_numbers_entries_from_one_across_the_pages_life_keeping_the_last_few_hundred() {
    let mut logs = logs_of(3, 0);
    assert_eq!(logs.mark(), 0);
    for text in ["a", "b", "c", "d"] {
        logs.add(LogKind::Console, "info", text);
    }
    assert_eq!(logs.mark(), 4);
    let kept: Vec<(u64, &str)> = logs
        .all()
        .iter()
        .map(|entry| (entry.n, entry.text.as_str()))
        .collect();
    assert_eq!(kept, vec![(2, "b"), (3, "c"), (4, "d")]);
}

#[test]
fn the_log_reads_what_came_after_a_point_of_one_kind_or_both_and_says_where_to_read_on() {
    let mut logs = logs_of(CAPACITY, 0);
    logs.add(
        LogKind::Console,
        "error",
        "TypeError: x is undefined (app.js:12)",
    );
    logs.add(
        LogKind::Network,
        "error",
        "GET http://localhost:5173/api answered 500 Internal Server Error",
    );
    logs.add(LogKind::Console, "warn", "deprecated");
    let numbers = |since, which| {
        read_logs(&logs, since, which, MOST_READ)
            .entries
            .iter()
            .map(|entry| entry.n)
            .collect::<Vec<_>>()
    };
    assert_eq!(numbers(0, Which::All), vec![1, 2, 3]);
    assert_eq!(numbers(1, Which::All), vec![2, 3]);
    assert_eq!(numbers(0, Which::Network), vec![2]);
    let levels: Vec<LogLevel> = read_logs(&logs, 0, Which::Console, MOST_READ)
        .entries
        .iter()
        .map(|entry| entry.level)
        .collect();
    assert_eq!(levels, vec![LogLevel::Error, LogLevel::Warning]);
    let read = read_logs(&logs, 0, Which::All, 2);
    assert_eq!((read.next, read.more, read.lost), (2, 1, false));
    assert_eq!(
        log_words(&read, 0, Which::All),
        [
            "Console messages and failed requests since 0 (2 of 3):",
            "[1] console error TypeError: x is undefined (app.js:12)",
            "[2] network error GET http://localhost:5173/api answered 500 Internal Server Error",
            "Read on from 2 for the other 1. Log mark: 2.",
        ]
        .join("\n")
    );
}

#[test]
fn the_log_says_nothing_new_with_the_mark_to_read_from_next_and_says_when_older_entries_were_dropped()
 {
    let mut logs = logs_of(2, 0);
    for text in ["a", "b", "c"] {
        logs.add(LogKind::Console, "info", text);
    }
    assert_eq!(
        log_words(&read_logs(&logs, 3, Which::All, MOST_READ), 3, Which::All),
        "Console messages and failed requests: nothing new since 3. Log mark: 3."
    );
    assert!(
        log_words(
            &read_logs(&logs, 0, Which::Console, MOST_READ),
            0,
            Which::Console
        )
        .contains("(Older entries were dropped as the log filled.)")
    );
}

#[test]
fn the_log_keeps_an_entry_to_one_line_cut_short_and_an_unknown_level_as_info() {
    let mut logs = logs_of(CAPACITY, 0);
    logs.add(
        LogKind::Console,
        "verbose",
        &format!("first\n  second   {}", "x".repeat(500)),
    );
    let entry = &logs.all()[0];
    assert_eq!(entry.level, LogLevel::Info);
    assert!(entry.text.starts_with("first second x"));
    assert_eq!(entry.text.encode_utf16().count(), 400);
    assert!(entry.text.ends_with('…'));
}

#[test]
fn the_log_tells_what_went_wrong_after_a_point_in_a_line_and_nothing_where_nothing_did() {
    let mut logs = logs_of(CAPACITY, 0);
    logs.add(LogKind::Console, "error", "old");
    let mark = logs.mark();
    assert_eq!(trouble_since(&logs, mark), "");
    logs.add(LogKind::Console, "info", "fine");
    assert_eq!(trouble_since(&logs, mark), "");
    logs.add(LogKind::Console, "error", "boom");
    assert_eq!(
        trouble_since(&logs, mark),
        "Meanwhile: 1 console error. page_logs with since 1 reads it."
    );
    logs.add(LogKind::Console, "warning", "hmm");
    logs.add(
        LogKind::Network,
        "error",
        "GET x failed: net::ERR_CONNECTION_REFUSED",
    );
    logs.add(LogKind::Network, "error", "GET y answered 404");
    assert_eq!(
        trouble_since(&logs, mark),
        "Meanwhile: 1 console error, 1 console warning, 2 failed requests. page_logs with since 1 reads them."
    );
}

#[test]
fn carries_a_log_on_from_where_a_page_that_slept_left_it() {
    let mut logs = logs_of(500, 41);
    assert_eq!(logs.mark(), 41);
    assert_eq!(logs.add(LogKind::Console, "info", "woke"), 42);
    let read = read_logs(&logs, 41, Which::All, MOST_READ);
    assert_eq!(
        read.entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>(),
        vec!["woke"]
    );
    assert!(!read.lost);
}

// ─── what the in-page driver may answer ────────────────────────────────

#[test]
fn the_driver_is_read_whole_or_not_at_all() {
    assert_eq!(located_of(&found_json()), Some(Ok(found())));
    let why = "e9 isn’t on the page any more. Take a new snapshot.";
    assert_eq!(
        located_of(&json!({ "ok": false, "why": why })),
        Some(Err(Failed { why: why.into() }))
    );
    let bad = [
        Value::Null,
        json!("found"),
        json!({}),
        json!({ "ok": true }),
        found_with(json!({ "ref": "x1" }), &[]),
        found_with(json!({ "ref": "e1; alert(1)" }), &[]),
        found_with(json!({ "role": 7 }), &[]),
        found_with(json!({ "name": "n".repeat(301) }), &[]),
        found_with(json!({ "rect": { "x": 1, "y": 1 } }), &[]),
        found_with(json!({ "at": { "x": "a", "y": 1 } }), &[]),
        found_with(
            json!({ "picked": { "selector": "", "label": "button.save", "text": "Save", "rect": { "x": 10, "y": 20, "width": 80, "height": 32 }, "font": "14px · 500 · Inter", "colour": "#000000", "background": "#ffffff", "page": { "width": 640, "height": 700 } } }),
            &[],
        ),
        found_with(json!({ "covered": 4 }), &[]),
        found_with(json!({ "disabled": "no" }), &[]),
        found_with(json!({}), &["editable"]),
        found_with(json!({ "inView": null }), &[]),
        json!({ "ok": false }),
        json!({ "ok": false, "why": 5 }),
    ];
    for one in &bad {
        assert_eq!(located_of(one), None, "{one}");
    }
    let covered = located_of(&found_with(json!({ "covered": "div.modal" }), &[]))
        .unwrap()
        .unwrap();
    assert_eq!(covered.covered.as_deref(), Some("div.modal"));
}

#[test]
fn the_driver_reads_a_snapshot_a_layout_a_scroll_a_fill_a_choice_and_a_description_the_same_way() {
    let snapshot = snapshot_of(&json!({ "ok": true, "text": "- button \"Save\" [ref=e1]", "nodes": 1, "truncated": false })).unwrap().unwrap();
    assert_eq!(
        (snapshot.text.as_str(), snapshot.nodes, snapshot.truncated),
        ("- button \"Save\" [ref=e1]", 1.0, false)
    );
    assert_eq!(
        snapshot_of(&json!({ "ok": true, "text": 3, "nodes": 1, "truncated": false })),
        None
    );
    assert_eq!(
        snapshot_of(
            &json!({ "ok": true, "text": "x".repeat(200_001), "nodes": 1, "truncated": false })
        ),
        None
    );
    assert_eq!(
        snapshot_of(&json!({ "ok": false, "why": "Nothing on the page matches `.x`." })),
        Some(Err(Failed {
            why: "Nothing on the page matches `.x`.".into()
        }))
    );
    let layout = layout_of(&json!({ "width": 640, "height": 700, "scrollX": 0, "scrollY": 10, "contentWidth": 640, "contentHeight": 2000 })).unwrap();
    assert_eq!(layout.content_height, 2000.0);
    assert_eq!(layout_of(&json!({ "width": 640 })), None);
    assert!(
        scrolled_of(&json!({ "ok": true, "x": 0, "y": 5, "atStart": false, "atEnd": true }))
            .unwrap()
            .unwrap()
            .at_end
    );
    assert_eq!(scrolled_of(&json!({ "ok": true, "x": 0, "y": 5 })), None);
    assert_eq!(
        filled_of(&json!({ "ok": true, "value": "abc" })),
        Some(Ok("abc".to_string()))
    );
    assert_eq!(filled_of(&json!({ "ok": true, "value": 4 })), None);
    assert_eq!(
        chosen_of(&json!({ "ok": true, "chosen": ["Spain"] })),
        Some(Ok(vec!["Spain".to_string()]))
    );
    assert_eq!(chosen_of(&json!({ "ok": true, "chosen": [1] })), None);
    assert_eq!(
        chosen_of(&json!({ "ok": true, "chosen": vec!["x"; 101] })),
        None
    );
    assert_eq!(
        described_of(&json!({ "ok": true, "picked": picked_json() })),
        Some(Ok(picked()))
    );
    assert_eq!(described_of(&json!({ "ok": true, "picked": {} })), None);
    assert!(done_of(&json!({ "ok": true })).unwrap().is_ok());
    assert_eq!(
        done_of(&json!({ "ok": false, "why": "No." })),
        Some(Err(Failed { why: "No.".into() }))
    );
    assert_eq!(done_of(&json!({ "ok": "yes" })), None);
    assert_eq!(picked_of(&picked_json()), Some(picked()));
}

#[test]
fn reads_a_pngs_size_from_its_header_and_nothing_elses() {
    let mut header = vec![0u8; 33];
    header[..8].copy_from_slice(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    header[8..12].copy_from_slice(&13u32.to_be_bytes());
    header[12..16].copy_from_slice(b"IHDR");
    header[16..20].copy_from_slice(&640u32.to_be_bytes());
    header[20..24].copy_from_slice(&2_000u32.to_be_bytes());
    let encoded = base64::engine::general_purpose::STANDARD.encode(&header);
    assert_eq!(png_size(&encoded), Some((640, 2_000)));
    let text =
        base64::engine::general_purpose::STANDARD.encode("not a picture at all, not even close");
    assert_eq!(png_size(&text), None);
    assert_eq!(png_size(""), None);
}

// ─── what is said to the lead ──────────────────────────────────────────

#[test]
fn says_why_an_address_wont_open_and_that_the_page_stayed_where_it_was() {
    assert_eq!(
        refusal_words(Refusal::File, Cause::Open, ""),
        "Files on this computer don’t open here: only http and https web pages do, so the page stayed where it was."
    );
    assert_eq!(
        refusal_words(Refusal::Scheme, Cause::Open, "javascript:"),
        "Only http and https web pages open here, not javascript: addresses, so the page stayed where it was."
    );
    assert_eq!(
        refusal_words(Refusal::Address, Cause::Open, ""),
        words::NOT_AN_ADDRESS
    );
    assert_eq!(
        refusal_words(Refusal::File, Cause::Action, ""),
        "That would have taken the page to a file on this computer. Only http and https web pages open here, so the page stayed where it was."
    );
    assert!(refusal_words(Refusal::Scheme, Cause::Action, "").contains("isn’t a web page"));
}

#[test]
fn says_a_sign_in_went_to_the_persons_browser_and_never_happens_in_the_page() {
    for service in [
        SignInService::Claude,
        SignInService::GitHub,
        SignInService::GitLab,
        SignInService::Linear,
    ] {
        let name = service.as_str();
        assert!(
            sign_in_words(service, Cause::Open).contains(&format!("That is {name}’s sign-in."))
        );
        assert!(
            sign_in_words(service, Cause::Action)
                .contains(&format!("That led to {name}’s sign-in."))
        );
    }
    assert!(
        sign_in_words(SignInService::GitHub, Cause::Open)
            .contains("happen in the person’s own browser, never in this page")
    );
}

#[test]
fn says_what_the_pages_guards_did_line_by_line() {
    assert_eq!(line_words(None), None);
    let said = |line: PageLine| line_words(Some(&line)).unwrap();
    assert!(
        said(PageLine::Refused {
            refusal: Refusal::File
        })
        .contains("a file on this computer")
    );
    assert!(
        said(PageLine::SignIn {
            service: SignInService::Linear
        })
        .contains("Linear’s sign-in")
    );
    assert_eq!(
        said(PageLine::Asked {
            asked: "camera".into(),
            host: "meet.example".into()
        }),
        "meet.example asked for the camera, which pages here never get."
    );
    assert_eq!(
        said(PageLine::Asked {
            asked: "location".into(),
            host: String::new()
        }),
        "The page asked for the location, which pages here never get."
    );
    assert_eq!(
        said(PageLine::Download {
            name: "report.pdf".into(),
            offered: true
        }),
        "The page tried to download report.pdf. Downloads are refused here, and offered to the person’s browser instead."
    );
    assert_eq!(
        said(PageLine::Download {
            name: String::new(),
            offered: false
        }),
        "The page tried to download a file. Downloads are refused here."
    );
    assert_eq!(
        said(PageLine::Failed {
            host: "localhost:5173".into()
        }),
        "localhost:5173 didn’t answer."
    );
    assert_eq!(
        said(PageLine::Preview),
        "A worker preview file failed to load. Check page_logs and reload the page."
    );
    assert!(said(PageLine::Gone).contains("page_move with reload"));
}

#[test]
fn says_why_althar_cant_help_plainly() {
    assert_eq!(
        words::no_window(Whose::Task),
        "Althar has no window open, so there is no page beside this task to read or drive. Open Althar’s window and ask again."
    );
    assert!(words::no_window(Whose::Project).contains("beside this project’s conversation"));
    assert_eq!(
        words::nothing_open(Whose::Task),
        "Nothing is open beside this task. page_open opens it at an address."
    );
    assert_eq!(words::QUITTING, "Althar is quitting, so the page is going.");
    assert_eq!(
        words::yielded(""),
        "The person clicked, typed or scrolled in the page while you acted on it, so the action stopped. Take a new snapshot to see where the page is now."
    );
    assert!(words::yielded("the press had been made").contains("(the press had been made)"));
}

#[test]
fn says_what_is_open_beside_a_conversation_where_at_what_size_and_what_it_says() {
    let base = PageFacts {
        whose: Whose::Task,
        window: true,
        open: true,
        address: "http://localhost:5173/refunds".into(),
        title: "Refunds".into(),
        viewport: Viewport::Phone,
        place: Place::Beside,
        loading: false,
        back: true,
        forward: false,
        line: None,
        mark: 12,
        dialog: None,
    };
    assert_eq!(
        state_words(&base),
        [
            "Page beside this task: http://localhost:5173/refunds (“Refunds”)",
            "Shown: beside the conversation, on screen",
            "Viewport: phone (390×844, a touch screen with a mobile browser’s agent)",
            "History: back is possible",
            "Log mark: 12",
        ]
        .join("\n")
    );
    let asleep = PageFacts {
        place: Place::Asleep,
        viewport: Viewport::Fit,
        ..base.clone()
    };
    assert!(
        state_words(&asleep).contains("Shown: asleep; it wakes where it was when a tool needs it")
    );
    let waiting = PageFacts {
        place: Place::Waiting,
        loading: true,
        line: Some(PageLine::Gone),
        window: false,
        ..base.clone()
    };
    assert!(state_words(&waiting).contains("Loading now."));
    assert!(
        state_words(&PageFacts {
            window: false,
            ..base.clone()
        })
        .contains("Althar’s window: not open")
    );
    let dialog = PageDialog {
        r#type: DialogType::Confirm,
        message: "Delete it?".into(),
        default_prompt: String::new(),
    };
    assert!(state_words(&PageFacts { dialog: Some(dialog), ..base.clone() }).contains(
        "The page shows a confirm dialog saying “Delete it?”, and nothing in it runs until it is answered: page_dialog answers it, OK with accept or Cancel without. The person can answer it too."
    ));
    assert_eq!(
        state_words(&PageFacts {
            open: false,
            whose: Whose::Project,
            ..base
        }),
        "Nothing is open beside this project’s conversation. page_open opens it at an address."
    );
    assert_eq!(viewport_words(Viewport::Fit), "fit (the panel’s own size)");
}

#[test]
fn reads_a_dialog_the_debugger_tells_of_and_says_it_and_its_answer() {
    let alert = PageDialog {
        r#type: DialogType::Alert,
        message: "Saved.".into(),
        default_prompt: String::new(),
    };
    assert_eq!(
        dialog_of(&json!({ "type": "alert", "message": "Saved.", "defaultPrompt": "" })),
        Some(alert.clone())
    );
    assert_eq!(
        dialog_of(&json!({ "type": "prompt", "message": "Name?", "defaultPrompt": "Ada" }))
            .unwrap()
            .default_prompt,
        "Ada"
    );
    // A leave-page one never shows here (Electron settles it), and what can't be read is no dialog.
    for params in [
        json!({ "type": "beforeunload", "message": "" }),
        json!({ "type": "other" }),
        Value::Null,
        json!("alert"),
        json!(7),
    ] {
        assert_eq!(dialog_of(&params), None, "{params}");
    }
    assert_eq!(
        dialog_of(&json!({ "type": "alert", "message": "x".repeat(600) }))
            .unwrap()
            .message
            .encode_utf16()
            .count(),
        501
    );
    assert_eq!(
        dialog_of(&json!({ "type": "alert", "message": 7 }))
            .unwrap()
            .message,
        ""
    );

    let confirm = PageDialog {
        r#type: DialogType::Confirm,
        message: "Delete it?".into(),
        default_prompt: String::new(),
    };
    let prompt = PageDialog {
        r#type: DialogType::Prompt,
        message: "Name?".into(),
        default_prompt: "Ada".into(),
    };
    assert_eq!(
        dialog_words(&alert, true),
        "As you acted, the page opened an alert saying “Saved.”, and nothing in it runs until it is answered: page_dialog closes it. The person can answer it too."
    );
    assert!(
        dialog_words(
            &PageDialog {
                message: String::new(),
                ..prompt.clone()
            },
            false
        )
        .contains("The page shows a prompt, and")
    );
    assert_eq!(
        answered_words(&alert, true, None),
        "Closed the alert “Saved.”."
    );
    assert_eq!(
        answered_words(&confirm, true, None),
        "Answered OK to the confirm dialog “Delete it?”."
    );
    assert_eq!(
        answered_words(&confirm, false, None),
        "Answered Cancel to the confirm dialog “Delete it?”."
    );
    assert_eq!(
        answered_words(&prompt, true, Some("Grace")),
        "Answered the prompt “Name?” with “Grace”."
    );
    assert_eq!(
        answered_words(&prompt, true, None),
        "Answered the prompt “Name?” with “Ada”."
    );
    assert_eq!(
        answered_words(&prompt, false, None),
        "Cancelled the prompt “Name?”."
    );
}

#[test]
fn names_what_it_acted_on_with_the_words_a_comment_uses_for_the_element() {
    let found = located_of(&found_json()).unwrap().unwrap();
    assert_eq!(
        acted("Clicked", Some(&found), &["", "Log mark: 3."]),
        [
            "Clicked button “Save”.",
            "On `button.save` (“Save”), 80 × 32",
            "Selector: `button.save`",
            "Log mark: 3."
        ]
        .join("\n")
    );
    assert_eq!(acted("Pressed Enter", None, &[]), "Pressed Enter.");
    assert_eq!(moved_words("http://a/", "http://a/", "A"), "");
    assert_eq!(
        moved_words("http://a/", "http://a/b", "B"),
        "The page is now at http://a/b (“B”)."
    );
}

#[test]
fn gives_a_scripts_answer_as_text_cut_where_it_is_long() {
    assert_eq!(answer_of(None), "undefined");
    assert_eq!(answer_of(Some(&json!("Refunds"))), "Refunds");
    assert_eq!(answer_of(Some(&json!({ "a": 1 }))), "{\n  \"a\": 1\n}");
    assert_eq!(answer_of(Some(&json!(7))), "7");
    assert!(answer_of(Some(&json!("x".repeat(20_050)))).contains("… (cut at 20000 characters)"));
}
