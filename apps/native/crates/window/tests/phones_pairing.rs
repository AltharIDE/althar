//! Pairing a phone (`features/phones`, tests/renderer/features/phones/pairPhone.test.tsx): this computer lets phones in at a
//! press, its code is asked after until a phone uses it, and what is paired is listed and comes off at once. A code too
//! long for a QR is the kit's own test.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{
    ApiError, ErrorCode, ErrorCodeForbidden, ErrorCodeWorkspaceKeeps, ErrorCodeWorkspaceLacks,
};
use althar_window::features::phones::paired::PairedPhones;
use althar_window::features::phones::pairing::{Pair, Pairing};
use serde_json::{Value, json};
use support::{Opened, opened};

const ONLY_ADMINS: &str =
    "Pair and remove devices from a window over SSH, or on the workspace itself.";

struct Dialog {
    on: Opened,
    phones: Rc<PairedPhones>,
    pairing: Rc<Pairing>,
}

fn device(id: &str, name: &str) -> Value {
    json!({
        "deviceId": id, "name": name, "publicKey": "A".repeat(43), "role": "socket", "revision": 1,
        "createdAt": "2026-10-12T09:00:00.000Z", "revokedAt": null,
    })
}

fn iphone() -> Value {
    device("dev_iphone", "iPhone")
}

fn pixel() -> Value {
    device("dev_pixel", "Pixel 9")
}

fn access(origin: Option<&str>, switchable: bool, on: bool) -> Value {
    json!({ "origin": origin, "switchable": switchable, "on": on })
}

fn made(left: u64) -> Value {
    json!({
        "code": "althar-pairing1.abc", "link": "https://althar.ai/pair#1.abc", "tokenHash": "b".repeat(64),
        "expiresAt": 300_000, "left": left,
    })
}

fn failing(reason: &str, message: &str, code: Option<ErrorCode>) -> Failed {
    let mut error: ApiError =
        serde_json::from_value(json!({ "_tag": "ApiError", "reason": reason, "message": message }))
            .unwrap();
    error.code = code;
    Failed::of(Box::new(error))
}

/// A workspace phones reach, with a code to make, waited on, and `devices` paired.
fn reached(devices: Value) -> Opened {
    let on = opened();
    let open = access(Some("https://studio.example:6769"), false, true);
    on.calls.answer("GetPhoneAccess", move |_| Ok(open.clone()));
    on.calls.answer("CreatePairingCode", |_| Ok(made(300_000)));
    on.calls.answer("GetPairingStatus", |_| {
        Ok(json!({ "state": "waiting", "expiresAt": 300_000 }))
    });
    on.calls.answer("ListClientDevices", move |_| {
        Ok(json!({ "clients": devices, "next": null }))
    });
    on
}

fn shown(on: Opened) -> Dialog {
    let phones = Rc::new(PairedPhones::new(on.workspace.clone(), &on.scope));
    let paired = phones.clone();
    let pairing = Pairing::new(
        on.workspace.clone(),
        &on.scope,
        Rc::new(move |id| paired.paired(id)),
    );
    on.runtime.run();
    Dialog {
        on,
        phones,
        pairing,
    }
}

impl Dialog {
    fn names(&self) -> Vec<String> {
        let list = self.phones.list().unwrap_or_default();
        list.into_iter().map(|phone| phone.name).collect()
    }

    fn removes(&self, id: &str) {
        self.phones.remove(id);
        self.on.runtime.run();
    }

    fn refused(&self) -> (String, bool) {
        match self.pairing.state() {
            Pair::Failed { problem, again } => (problem, again),
            other => panic!("it isn't refused: {other:?}"),
        }
    }
}

#[test]
fn lets_phones_in_to_this_mac_shows_the_code_and_hears_the_phone_pair() {
    let on = reached(json!([]));
    on.calls
        .answer("GetPhoneAccess", |_| Ok(access(None, true, false)));
    on.calls.answer("SetPhoneAccess", |_| {
        Ok(access(Some("https://studio-mac.local:6769"), true, true))
    });
    let paired = Rc::new(Cell::new(false));
    let (says, lists) = (paired.clone(), paired.clone());
    on.calls.answer("GetPairingStatus", move |_| {
        Ok(match says.get() {
            true => json!({ "state": "paired", "device": iphone() }),
            false => json!({ "state": "waiting", "expiresAt": 300_000 }),
        })
    });
    on.calls.answer("ListClientDevices", move |_| {
        let mut clients = vec![pixel()];
        if lists.get() {
            clients.insert(0, iphone());
        }
        Ok(json!({ "clients": clients, "next": null }))
    });
    let dialog = shown(on);
    let closed = |letting| Pair::Closed {
        switchable: true,
        letting,
        problem: None,
    };
    assert_eq!(dialog.pairing.state(), closed(false));
    dialog.pairing.let_in();
    assert_eq!(dialog.pairing.state(), closed(true));
    dialog.on.runtime.run();
    assert_eq!(dialog.on.calls.made_of("SetPhoneAccess")[0]["on"], true);
    let Pair::Waiting { code, left, .. } = dialog.pairing.state() else {
        panic!("no code shows");
    };
    assert_eq!((code.as_str(), left), ("althar-pairing1.abc", 300_000));
    assert_eq!(
        dialog.pairing.reach(false).as_deref(),
        Some("Phones on the same Wi-Fi reach it, at studio-mac.local.")
    );
    assert_eq!(dialog.names(), ["Pixel 9"]);
    paired.set(true);
    dialog.on.runtime.adjust(1_600);
    let Pair::Paired { device, .. } = dialog.pairing.state() else {
        panic!("it isn't paired");
    };
    assert_eq!(device, "iPhone");
    let list = dialog.phones.list().unwrap();
    assert_eq!(dialog.names(), ["iPhone", "Pixel 9"]);
    assert_eq!((list[0].fresh, list[1].fresh), (true, false));
    // One code a round, and nothing asked after once it is used.
    let asked = dialog.on.calls.made_of("GetPairingStatus").len();
    dialog.on.runtime.adjust(5_000);
    assert_eq!(dialog.on.calls.made_of("GetPairingStatus").len(), asked);
    assert_eq!(dialog.on.calls.made_of("CreatePairingCode").len(), 1);
}

#[test]
fn takes_a_phone_off_at_once_and_puts_it_back_with_the_workspaces_reason_when_it_refuses() {
    let on = reached(json!([pixel()]));
    let why = "Choose a connection device registered on this workspace.";
    on.calls.answer("RevokeConnectionDevice", move |_| {
        Err(failing("ClientNotFound", why, None))
    });
    let dialog = shown(on);
    dialog.phones.remove("dev_pixel");
    assert_eq!(dialog.names(), Vec::<String>::new());
    dialog.on.runtime.run();
    let asked = dialog.on.calls.made_of("RevokeConnectionDevice");
    assert_eq!(asked[0]["deviceId"], "dev_pixel");
    assert_eq!(dialog.names(), ["Pixel 9"]);
    assert_eq!(dialog.phones.problem().as_deref(), Some(why));
}

#[test]
fn says_a_refusal_by_its_code_in_the_windows_words_and_one_that_says_nothing_as_the_workspace_not_answering()
 {
    let admin: ErrorCode =
        serde_json::from_value(json!({ "_tag": "Forbidden", "why": "admin" })).unwrap();
    assert!(matches!(
        &admin,
        ErrorCode::Forbidden(ErrorCodeForbidden { .. })
    ));
    for (reason, message, code, said) in [
        ("Forbidden", "Admins only.", Some(admin), ONLY_ADMINS),
        (
            "Unavailable",
            "",
            None,
            "The workspace didn’t answer. Try again.",
        ),
    ] {
        let on = reached(json!([pixel()]));
        on.calls.answer("RevokeConnectionDevice", move |_| {
            Err(failing(reason, message, code.clone()))
        });
        let dialog = shown(on);
        dialog.removes("dev_pixel");
        assert_eq!(dialog.phones.problem().as_deref(), Some(said));
    }
}

#[test]
fn says_why_a_window_an_older_workspace_refuses_codes_cant_with_nothing_to_try_again() {
    let on = reached(json!([]));
    on.calls.answer("GetPhoneAccess", |_| {
        Err(failing("Forbidden", ONLY_ADMINS, None))
    });
    let dialog = shown(on);
    assert_eq!(dialog.refused(), (ONLY_ADMINS.to_owned(), false));
}

#[test]
fn offers_nothing_to_try_again_where_a_code_is_kept_from_its_workspace_or_its_workspace_has_none() {
    let coded = |tag: &str| {
        serde_json::from_value::<ErrorCode>(json!({ "_tag": tag, "call": "CreatePairingCode" }))
            .unwrap()
    };
    let (keeps, lacks) = (coded("WorkspaceKeeps"), coded("WorkspaceLacks"));
    assert!(matches!(
        &keeps,
        ErrorCode::WorkspaceKeeps(ErrorCodeWorkspaceKeeps { .. })
    ));
    assert!(matches!(
        &lacks,
        ErrorCode::WorkspaceLacks(ErrorCodeWorkspaceLacks { .. })
    ));
    for (code, said) in [
        (
            keeps,
            "This workspace doesn’t take that from a window on another computer yet.",
        ),
        (
            lacks,
            "This workspace runs an older Althar, without this yet. Update Althar on the workspace to use it.",
        ),
    ] {
        let on = reached(json!([]));
        on.calls.answer("CreatePairingCode", move |_| {
            Err(failing("Unavailable", "", Some(code.clone())))
        });
        assert_eq!(shown(on).refused(), (said.to_owned(), false));
    }
}

#[test]
fn makes_no_code_where_a_remote_workspaces_host_doesnt_take_phones() {
    let on = reached(json!([]));
    on.calls
        .answer("GetPhoneAccess", |_| Ok(access(None, false, false)));
    let dialog = shown(on);
    let closed = Pair::Closed {
        switchable: false,
        letting: false,
        problem: None,
    };
    assert_eq!(dialog.pairing.state(), closed);
    assert!(!dialog.pairing.stoppable());
    assert!(dialog.on.calls.made_of("CreatePairingCode").is_empty());
}

#[test]
fn puts_back_each_device_whose_removal_the_workspace_refused_however_the_answers_cross() {
    let on = reached(json!([iphone(), pixel()]));
    on.calls.answer("RevokeConnectionDevice", |_| {
        Err(failing(
            "Unavailable",
            "The workspace is busy. Try again.",
            None,
        ))
    });
    on.calls.hold("RevokeConnectionDevice");
    let dialog = shown(on);
    dialog.removes("dev_iphone");
    dialog.removes("dev_pixel");
    assert_eq!(dialog.names(), Vec::<String>::new());
    assert!(dialog.on.calls.let_go("RevokeConnectionDevice"));
    assert!(dialog.on.calls.let_go("RevokeConnectionDevice"));
    dialog.on.runtime.run();
    assert_eq!(dialog.names(), ["iPhone", "Pixel 9"]);
}

#[test]
fn keeps_a_removed_device_hidden_when_the_list_cant_be_read_again_after() {
    let on = reached(json!([]));
    let reads = Rc::new(Cell::new(0));
    let counted = reads.clone();
    on.calls.answer("ListClientDevices", move |_| {
        counted.set(counted.get() + 1);
        match counted.get() {
            1 => Ok(json!({ "clients": [pixel()], "next": null })),
            _ => Err(failing("Unavailable", "The workspace didn’t answer.", None)),
        }
    });
    on.calls.accept("RevokeConnectionDevice");
    let dialog = shown(on);
    assert_eq!(dialog.names(), ["Pixel 9"]);
    dialog.removes("dev_pixel");
    assert!(reads.get() > 1);
    assert_eq!(dialog.names(), Vec::<String>::new());
}

#[test]
fn offers_stop_letting_phones_in_where_phones_are_kept_let_in_but_the_listener_didnt_open() {
    let on = reached(json!([]));
    on.calls
        .answer("GetPhoneAccess", |_| Ok(access(None, true, true)));
    let why = "Althar couldn’t save that. Try again.";
    on.calls.answer("SetPhoneAccess", move |_| {
        Err(failing("PhonesCantReach", why, None))
    });
    let dialog = shown(on);
    assert!(dialog.pairing.stoppable());
    dialog.pairing.shut_out();
    dialog.on.runtime.run();
    assert_eq!(dialog.on.calls.made_of("SetPhoneAccess")[0]["on"], false);
    assert_eq!(dialog.pairing.shut_problem().as_deref(), Some(why));
    assert!(dialog.pairing.stoppable());
}

#[test]
fn asks_the_workspace_once_more_when_its_count_reaches_0_and_hears_a_phone_that_paired_in_the_last_second()
 {
    let on = reached(json!([]));
    on.calls.answer("CreatePairingCode", |_| Ok(made(200)));
    let asked = Rc::new(Cell::new(0));
    let counted = asked.clone();
    on.calls.answer("GetPairingStatus", move |_| {
        counted.set(counted.get() + 1);
        Ok(match counted.get() {
            1 => json!({ "state": "waiting", "expiresAt": 100 }),
            _ => json!({ "state": "paired", "device": iphone() }),
        })
    });
    let dialog = shown(on);
    assert_eq!(asked.get(), 1);
    dialog.on.runtime.adjust(1_000);
    assert!(matches!(
        dialog.pairing.state(),
        Pair::Waiting { left: 0, .. }
    ));
    dialog.on.runtime.adjust(600);
    assert!(matches!(dialog.pairing.state(), Pair::Paired { .. }));
}

#[test]
fn says_a_code_ran_out_only_once_the_workspace_does() {
    let on = reached(json!([]));
    on.calls.answer("CreatePairingCode", |_| Ok(made(0)));
    let expired = Rc::new(RefCell::new("waiting"));
    let says = expired.clone();
    on.calls.answer("GetPairingStatus", move |_| {
        Ok(json!({ "state": *says.borrow(), "expiresAt": 0 }))
    });
    let dialog = shown(on);
    assert!(matches!(
        dialog.pairing.state(),
        Pair::Waiting { left: 0, .. }
    ));
    *expired.borrow_mut() = "expired";
    dialog.on.runtime.adjust(1_600);
    assert!(matches!(dialog.pairing.state(), Pair::Expired { .. }));
    // New code: another round, asked for once more.
    dialog.pairing.again();
    dialog.on.runtime.run();
    assert_eq!(dialog.on.calls.made_of("CreatePairingCode").len(), 2);
}

#[test]
fn stops_letting_phones_in_to_this_mac_at_once() {
    let on = reached(json!([]));
    let open = Rc::new(Cell::new(true));
    let (says, sets) = (open.clone(), open.clone());
    let now = |on: bool| access(on.then_some("https://studio-mac.local:6769"), true, on);
    on.calls
        .answer("GetPhoneAccess", move |_| Ok(now(says.get())));
    on.calls.answer("SetPhoneAccess", move |sent| {
        sets.set(sent["on"] == true);
        Ok(now(sets.get()))
    });
    let dialog = shown(on);
    assert!(matches!(dialog.pairing.state(), Pair::Waiting { .. }));
    dialog.pairing.shut_out();
    let closed = Pair::Closed {
        switchable: true,
        letting: false,
        problem: None,
    };
    assert_eq!(dialog.pairing.state(), closed);
    dialog.on.runtime.run();
    assert_eq!(dialog.pairing.state(), closed);
    assert_eq!(dialog.on.calls.made_of("SetPhoneAccess")[0]["on"], false);
}
