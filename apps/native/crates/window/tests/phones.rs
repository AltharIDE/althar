//! Pairing a phone (`usePairing.test.ts`): letting phones in, the code counted down and asked after, and the phones paired,
//! each taken off at once.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::code_words;
use althar_client::reads::{Heard, Touching};
use althar_contract::{ErrorCode, ErrorCodeNotFound};
use althar_window::features::phones::model::{PairedPhones, Pairing, PairingModel, paired_words};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use support::{Opened, opened};

fn refusal() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

fn device(id: &str, name: &str) -> Value {
    json!({
        "deviceId": id, "name": name, "publicKey": "key", "revision": 1, "role": "socket",
        "createdAt": "2026-06-18T09:00:00.000Z", "revokedAt": null,
    })
}

fn lists(on: &Opened, devices: &[Value]) {
    let page = json!({ "clients": devices, "next": null });
    on.calls
        .answer("ListClientDevices", move |_| Ok(page.clone()));
}

fn access(on: &Opened, tag: &str, open: bool) {
    let answer = json!({ "on": open, "switchable": true, "origin": open.then_some("https://mac.local:4443") });
    on.calls.answer(tag, move |_| Ok(answer.clone()));
}

fn code(on: &Opened) {
    on.calls.answer("CreatePairingCode", |_| {
        Ok(json!({ "code": "althar-pairing1.x", "link": "https://althar.ai/pair#1.x", "tokenHash": "hash", "expiresAt": 0, "left": 300_000 }))
    });
    on.calls.answer("GetPairingStatus", |_| {
        Ok(json!({ "state": "waiting", "expiresAt": 0 }))
    });
}

fn names(phones: &PairedPhones) -> Vec<String> {
    phones
        .devices()
        .unwrap_or_default()
        .into_iter()
        .map(|device| device.name)
        .collect()
}

#[test]
fn says_the_day_a_phone_paired() {
    let now = "2026-06-18T12:00:00Z".parse().unwrap();
    let said = |at: &str| paired_words(at, now, &TimeZone::UTC);
    assert_eq!(said("2026-06-18T01:00:00Z"), "Today");
    assert_eq!(said("2026-06-17T23:00:00Z"), "Yesterday");
    assert_eq!(said("2026-06-02T09:00:00Z"), "2 Jun");
}

#[test]
fn lets_phones_in_then_counts_a_code_down_until_one_uses_it() {
    let on = opened();
    access(&on, "GetPhoneAccess", false);
    code(&on);
    let paired: Rc<RefCell<Vec<String>>> = Rc::default();
    let hears = paired.clone();
    let model = PairingModel::new(
        on.workspace.clone(),
        move |id| hears.borrow_mut().push(id.to_owned()),
        &on.scope,
    );
    assert_eq!(model.shows(), Pairing::Making);
    on.runtime.run();
    let closed = |letting| Pairing::Closed {
        switchable: true,
        letting,
        problem: None,
    };
    assert_eq!(model.shows(), closed(false));
    assert!(on.calls.made_of("CreatePairingCode").is_empty());

    access(&on, "SetPhoneAccess", true);
    model.let_in();
    assert_eq!(model.shows(), closed(true));
    on.runtime.run();
    let left = |model: &PairingModel| match model.shows() {
        Pairing::Waiting { left, .. } => left,
        other => panic!("not waiting: {other:?}"),
    };
    assert_eq!(left(&model), 300_000);
    assert!(model.shuts_out() && model.reach(false).unwrap().contains("mac.local"));
    on.runtime.adjust(10_000);
    assert_eq!(left(&model), 290_000);

    let phone = device("d1", "iPhone");
    on.calls.answer("GetPairingStatus", move |_| {
        Ok(json!({ "state": "paired", "device": phone }))
    });
    on.runtime.adjust(1_500);
    assert!(matches!(model.shows(), Pairing::Paired { device, .. } if device == "iPhone"));
    assert_eq!(*paired.borrow(), ["d1"]);
    // Used, it isn't asked after again.
    let asked = on.calls.made_of("GetPairingStatus").len();
    on.runtime.adjust(10_000);
    assert_eq!(on.calls.made_of("GetPairingStatus").len(), asked);
}

#[test]
fn a_code_run_out_gives_way_to_a_new_one() {
    let on = opened();
    access(&on, "GetPhoneAccess", true);
    code(&on);
    let model = PairingModel::new(on.workspace.clone(), |_| {}, &on.scope);
    on.runtime.run();
    on.calls
        .answer("GetPairingStatus", |_| Ok(json!({ "state": "expired" })));
    on.runtime.adjust(1_500);
    assert!(matches!(model.shows(), Pairing::Expired { .. }));
    code(&on);
    model.again();
    on.runtime.run();
    assert!(matches!(model.shows(), Pairing::Waiting { .. }));
    assert_eq!(on.calls.made_of("CreatePairingCode").len(), 2);
}

#[test]
fn shuts_phones_out_at_once_and_opens_again_where_the_workspace_refuses() {
    let on = opened();
    access(&on, "GetPhoneAccess", true);
    code(&on);
    let model = PairingModel::new(on.workspace.clone(), |_| {}, &on.scope);
    on.runtime.run();
    on.calls.refuse("SetPhoneAccess", refusal());
    model.shut_out();
    assert!(matches!(model.shows(), Pairing::Closed { .. }));
    on.runtime.run();
    assert!(matches!(model.shows(), Pairing::Waiting { .. }));
    assert_eq!(model.shut_problem(), code_words(&refusal()));
    access(&on, "SetPhoneAccess", false);
    model.shut_out();
    on.runtime.run();
    assert!(matches!(model.shows(), Pairing::Closed { .. }) && !model.shuts_out());
}

#[test]
fn takes_a_phone_off_at_once_and_puts_it_back_where_it_was_kept() {
    let on = opened();
    lists(&on, &[device("d1", "iPhone"), device("d2", "Pixel")]);
    let phones = PairedPhones::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    assert_eq!(names(&phones), ["iPhone", "Pixel"]);
    on.calls.refuse("RevokeConnectionDevice", refusal());
    phones.remove("d1");
    assert_eq!(names(&phones), ["Pixel"]);
    on.runtime.run();
    assert_eq!(names(&phones), ["iPhone", "Pixel"]);
    assert_eq!(phones.problem(), code_words(&refusal()));

    // Taken off, but not read again: the list in hand still has it, so it stays hidden.
    on.calls
        .answer("RevokeConnectionDevice", |_| Ok(Value::Null));
    on.calls.refuse("ListClientDevices", refusal());
    phones.remove("d1");
    on.runtime.run();
    assert_eq!(
        (names(&phones), phones.problem()),
        (vec!["Pixel".to_owned()], None)
    );
}

#[test]
fn reads_them_again_as_the_workspaces_devices_change() {
    let on = opened();
    lists(&on, &[]);
    let phones = PairedPhones::new(on.workspace.clone(), &on.scope);
    assert_eq!(phones.devices(), None);
    on.runtime.run();
    assert!(names(&phones).is_empty());
    lists(&on, &[device("d1", "iPhone")]);
    let feed = on.workspace.feed();
    feed.heard(&Heard::changed(Touching::new(
        "task",
        "t1",
        None,
        Some("p1"),
    )));
    on.runtime.run();
    assert!(names(&phones).is_empty());
    feed.heard(&Heard::changed(Touching::new(
        "client_device",
        "d1",
        None,
        None,
    )));
    on.runtime.run();
    assert_eq!(names(&phones), ["iPhone"]);
    // Read afresh, after a while away, whatever it missed.
    lists(&on, &[device("d1", "iPhone"), device("d2", "Pixel")]);
    feed.heard(&Heard::SnapshotRequired { log: String::new() });
    on.runtime.run();
    assert_eq!(names(&phones), ["iPhone", "Pixel"]);
}
