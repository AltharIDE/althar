//! Settings › Your account's view model, as its screen drives it (`shared/account/useCloudAccount.ts`): each change shows
//! at once and comes back with the cloud's words where it is refused; removing a way in and deleting the account wait on
//! the person proving it is them, and go on only for the account they were asked of.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Failed;
use althar_client::reads::keys;
use althar_contract::{
    ApiError, CloudAccount, CloudPerson, CloudPlace, CloudSignInWays, ErrorCode,
};
use althar_window::shared::account::cloud_account::{
    By, CloudAccountModel, DeletingStage, Picture, PlaceKind, WayKind, day_of, place_rows, way_rows,
};
use althar_window::shared::account::cloud_sign_in::CloudSignInPort;
use althar_window::shared::words::device;
use jiff::Timestamp;
use serde_json::{Value, json};

use support::{Opened, opened};

fn person(id: Option<&str>, name: &str, email: &str, handle: &str) -> CloudPerson {
    serde_json::from_value(json!({ "id": id, "name": name, "email": email, "handle": handle, "picture": if id == Some("act_1") { json!("https://althar.ai/p/mara.png") } else { Value::Null } })).unwrap()
}

fn mara() -> CloudPerson {
    person(Some("act_1"), "Mara Okafor", "mara@kestrel.dev", "mara")
}

fn lena() -> CloudPerson {
    person(Some("act_2"), "Lena Brandt", "lena@kestrel.dev", "lena")
}

fn ways() -> Value {
    json!({
        "email": "mara@kestrel.dev",
        "passkeys": [{ "id": "cred_1", "name": "iCloud Keychain", "addedAt": "2026-12-02T09:00:00.000Z" }],
        "providers": [{ "provider": "github", "linkedAt": "2026-12-02T09:00:00.000Z" }],
        "addPasskey": "https://althar.ai/passkeys/new"
    })
}

fn places() -> Value {
    json!([
        { "id": "ses_1", "via": "app", "device": "Mara’s MacBook Pro", "signedInAt": "2026-12-02T09:00:00.000Z", "lastSeenAt": "2026-12-02T09:00:00.000Z", "here": true },
        { "id": "ses_2", "via": "browser", "method": "github", "signedInAt": "2026-12-03T09:00:00.000Z", "lastSeenAt": "2026-12-03T09:00:00.000Z", "here": false }
    ])
}

const UNREACHABLE_WORDS: &str =
    "Althar couldn’t reach Althar Cloud. Check your connection, and try again.";

fn refused(why: &str) -> Failed {
    let code: ErrorCode =
        serde_json::from_value(json!({ "_tag": "CloudRefused", "why": why })).unwrap();
    Failed::of(ApiError::coded(code, "Refused."))
}

fn refuse_with(opened: &Opened, tag: &str, why: &'static str) {
    opened.calls.answer(tag, move |_| Err(refused(why)));
}

/// Signing in, as the account's screen is given it: signed in as `person`, and done with the sign-in it started as `done`.
struct FakeSignIn {
    account: RefCell<CloudAccount>,
    done: RefCell<Option<CloudPerson>>,
    signed: Cell<u32>,
    cancelled: Cell<u32>,
}

impl FakeSignIn {
    fn of(person: CloudPerson) -> Rc<FakeSignIn> {
        Rc::new(FakeSignIn {
            account: RefCell::new(CloudAccount {
                person: Some(person),
                ..Default::default()
            }),
            done: RefCell::new(None),
            signed: Cell::new(0),
            cancelled: Cell::new(0),
        })
    }
}

impl CloudSignInPort for FakeSignIn {
    fn account(&self) -> Option<CloudAccount> {
        Some(self.account.borrow().clone())
    }
    fn done(&self) -> Option<CloudPerson> {
        self.done.borrow().clone()
    }
    fn sign_in(&self) {
        self.signed.set(self.signed.get() + 1);
    }
    fn cancel(&self) {
        self.cancelled.set(self.cancelled.get() + 1);
    }
}

struct Mounted {
    opened: Opened,
    model: Rc<CloudAccountModel>,
    sign_in: Rc<FakeSignIn>,
}

/// The view model over a cloud that answers as given, with the account kept where every screen reads it.
fn mount_with(sign_in: Rc<FakeSignIn>, prepare: impl FnOnce(&Opened)) -> Mounted {
    let opened = opened();
    opened.calls.answer("GetCloudAccount", |_| {
        Ok(serde_json::to_value(CloudAccount {
            person: Some(mara()),
            ..Default::default()
        })
        .unwrap())
    });
    opened.calls.answer("GetCloudSignInWays", |_| Ok(ways()));
    opened.calls.answer("GetCloudPlaces", |_| Ok(places()));
    prepare(&opened);
    opened
        .workspace
        .reads()
        .set::<CloudAccount>(&keys::cloud_account().key, |_| {
            Some(CloudAccount {
                person: Some(mara()),
                ..Default::default()
            })
        });
    let model = CloudAccountModel::new(
        opened.workspace.clone(),
        &opened.scope,
        sign_in.clone(),
        "2026-12-06T12:00:00Z".parse().unwrap(),
    );
    opened.runtime.run();
    Mounted {
        opened,
        model,
        sign_in,
    }
}

fn mount(prepare: impl FnOnce(&Opened)) -> Mounted {
    mount_with(FakeSignIn::of(mara()), prepare)
}

impl Mounted {
    fn kept(&self) -> CloudPerson {
        self.opened
            .workspace
            .reads()
            .get::<CloudAccount>(&keys::cloud_account().key)
            .unwrap()
            .person
            .clone()
            .unwrap()
    }

    fn run(&self) {
        self.opened.runtime.run();
    }
}

#[test]
fn shows_a_new_name_at_once_then_as_the_cloud_kept_it() {
    let m = mount(|opened| {
        opened.calls.hold("ChangeCloudProfile");
        opened.calls.answer("ChangeCloudProfile", |_| {
            Ok(
                serde_json::to_value(person(Some("act_1"), "Mara O", "mara@kestrel.dev", "mara"))
                    .unwrap(),
            )
        });
    });
    m.model.set_name("Mara O.");
    assert_eq!(m.kept().name, "Mara O.");
    m.run();
    let made = m.opened.calls.made_of("ChangeCloudProfile");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["name"], "Mara O.");
    assert!(made[0].get("handle").is_none());
    assert!(m.opened.calls.let_go("ChangeCloudProfile"));
    m.run();
    assert_eq!(m.kept().name, "Mara O");
}

#[test]
fn an_answer_to_an_earlier_change_puts_nothing_back_over_a_later_one() {
    let m = mount(|opened| {
        opened.calls.hold("ChangeCloudProfile");
        opened.calls.answer("ChangeCloudProfile", |_| {
            Ok(
                serde_json::to_value(person(Some("act_1"), "Mara O.", "mara@kestrel.dev", "mara"))
                    .unwrap(),
            )
        });
    });
    m.model.set_name("Mara O.");
    m.model.set_handle("mara-o");
    m.run();
    assert!(m.opened.calls.let_go("ChangeCloudProfile"));
    m.run();
    assert_eq!(m.kept().handle.as_deref(), Some("mara-o"));
    // Refused, the first name says nothing of the second.
    refuse_with(&m.opened, "ChangeCloudProfile", "unreachable");
    m.model.set_name("Mara");
    m.model.set_name("Mara Jr");
    m.run();
    assert!(m.opened.calls.let_go("ChangeCloudProfile"));
    assert!(m.opened.calls.let_go("ChangeCloudProfile"));
    m.run();
    assert_eq!(m.kept().name, "Mara Jr");
    assert_eq!(m.model.problems().name, None);
    // The last of them, refused, says why.
    assert!(m.opened.calls.let_go("ChangeCloudProfile"));
    m.run();
    assert!(m.model.problems().name.is_some());
}

#[test]
fn refuses_a_picture_it_cant_send_and_sends_nothing() {
    let m = mount(|_| ());
    let file = |media_type: &str, size: usize| Picture {
        media_type: media_type.into(),
        size,
        body_base64: "R0lGODlh".into(),
        shown: "blob:x".into(),
    };
    m.model.choose_picture(file("image/gif", 6));
    assert_eq!(
        m.model.problems().picture.as_deref(),
        Some("That isn’t a picture Althar can use. Choose a PNG, JPEG or WebP.")
    );
    m.model.choose_picture(file("image/png", 6 * 1024 * 1024));
    assert!(
        m.model
            .problems()
            .picture
            .unwrap()
            .starts_with("That picture is too large")
    );
    m.run();
    assert!(m.opened.calls.made_of("SetCloudPicture").is_empty());
}

#[test]
fn takes_the_picture_away_at_once_and_puts_it_back_with_the_clouds_words_where_it_is_refused() {
    let m = mount(|opened| refuse_with(opened, "RemoveCloudPicture", "unreachable"));
    m.model.remove_picture();
    assert_eq!(m.kept().picture, None);
    m.run();
    assert_eq!(
        m.model.problems().picture.as_deref(),
        Some(UNREACHABLE_WORDS)
    );
    assert_eq!(m.opened.calls.made_of("RemoveCloudPicture").len(), 1);
    // To be read again, as the cloud has it, wherever the account is shown.
    let standing = m
        .opened
        .workspace
        .reads()
        .standing(&keys::cloud_account().key)
        .unwrap();
    assert!(standing.stale);
}

#[test]
fn signs_a_place_out_at_once_and_puts_it_back_with_the_clouds_words_where_it_is_refused() {
    let m = mount(|opened| {
        opened.calls.hold("EndCloudPlace");
        refuse_with(opened, "EndCloudPlace", "unreachable");
    });
    let rows = m.model.places().rows.unwrap();
    assert_eq!(rows.len(), 2);
    let browser = rows[1].clone();
    assert_eq!(
        (browser.kind, browser.title.as_str()),
        (PlaceKind::Browser, "In a browser")
    );
    m.model.sign_out_place(&browser);
    let kept: Vec<String> = m
        .opened
        .workspace
        .reads()
        .get::<Vec<CloudPlace>>(&keys::cloud_places().key)
        .unwrap()
        .iter()
        .map(|place| place.id.clone())
        .collect();
    assert_eq!(kept, ["ses_1"]);
    m.run();
    assert_eq!(
        m.opened.calls.made_of("EndCloudPlace")[0]["placeId"],
        "ses_2"
    );
    assert!(m.opened.calls.let_go("EndCloudPlace"));
    m.run();
    assert_eq!(m.model.places().said.as_deref(), Some(UNREACHABLE_WORDS));
    assert_eq!(m.model.places().rows.unwrap().len(), 2);
}

#[test]
fn says_why_where_they_cant_be_read() {
    let m = mount(|opened| {
        refuse_with(opened, "GetCloudPlaces", "unreachable");
        refuse_with(opened, "GetCloudSignInWays", "unreachable");
    });
    assert_eq!(m.model.places().failed.as_deref(), Some(UNREACHABLE_WORDS));
    assert_eq!(m.model.ways().failed.as_deref(), Some(UNREACHABLE_WORDS));
}

#[test]
fn unlinks_an_account_elsewhere_at_once_for_this_account_and_reads_the_ways_again_once_done() {
    let m = mount(|opened| opened.calls.accept("UnlinkCloudProvider"));
    let rows = m.model.ways().rows.unwrap();
    assert_eq!(rows.len(), 3);
    let github = rows
        .iter()
        .find(|way| way.kind == WayKind::Github)
        .unwrap()
        .clone();
    m.model.remove_way(&github);
    let kinds: Vec<WayKind> = m
        .model
        .ways()
        .rows
        .unwrap()
        .iter()
        .map(|way| way.kind)
        .collect();
    assert_eq!(kinds, [WayKind::Passkey, WayKind::Email]);
    m.run();
    let made = m.opened.calls.made_of("UnlinkCloudProvider");
    assert_eq!(
        (made[0]["provider"].clone(), made[0]["account"].clone()),
        (json!("github"), json!("act_1"))
    );
    assert_eq!(m.opened.calls.made_of("GetCloudSignInWays").len(), 2);
}

#[test]
fn never_removes_the_code_by_email() {
    let m = mount(|_| ());
    let rows = m.model.ways().rows.unwrap();
    assert_eq!(rows.len(), 3);
    let email = rows
        .iter()
        .find(|way| way.kind == WayKind::Email)
        .unwrap()
        .clone();
    m.model.remove_way(&email);
    m.run();
    assert_eq!(m.model.ways().rows.unwrap().len(), 3);
    assert!(m.opened.calls.made_of("RemoveCloudPasskey").is_empty());
    assert!(m.opened.calls.made_of("UnlinkCloudProvider").is_empty());
}

#[test]
fn puts_a_way_back_with_the_clouds_words_where_it_is_refused_for_want_of_anything_but_proof() {
    let m = mount(|opened| refuse_with(opened, "RemoveCloudPasskey", "unreachable"));
    let first = m.model.ways().rows.unwrap()[0].clone();
    m.model.remove_way(&first);
    m.run();
    assert_eq!(m.model.ways().said.as_deref(), Some(UNREACHABLE_WORDS));
    assert_eq!(m.model.proving(), None);
}

#[test]
fn opens_the_page_to_add_a_passkey_in_the_browser() {
    let m = mount(|_| ());
    assert_eq!(
        m.model.add_passkey().as_deref(),
        Some("https://althar.ai/passkeys/new")
    );
}

#[test]
fn opens_the_passkeys_page_at_once_says_where_it_couldnt_and_asks_again_when_told() {
    let m = mount(|opened| {
        refuse_with(opened, "RemoveCloudPasskey", "confirm");
        refuse_with(opened, "ConfirmCloudIdentity", "unreachable");
    });
    let first = m.model.ways().rows.unwrap()[0].clone();
    m.model.remove_way(&first);
    m.run();
    assert_eq!(m.model.proving().unwrap().by, By::Passkey);
    assert_eq!(m.opened.calls.made_of("ConfirmCloudIdentity").len(), 1);
    assert_eq!(
        m.model.proving().unwrap().problem.as_deref(),
        Some(UNREACHABLE_WORDS)
    );
    // Asked again, and refused again: the cloud's words, and the page isn't opened a second time.
    m.model.prove_again();
    assert!(m.model.proving().unwrap().busy);
    m.run();
    assert!(!m.model.proving().unwrap().busy);
    assert_eq!(
        m.model.proving().unwrap().problem.as_deref(),
        Some("Confirm it’s you with your passkey first.")
    );
    assert_eq!(m.opened.calls.made_of("RemoveCloudPasskey").len(), 2);
    assert_eq!(m.opened.calls.made_of("ConfirmCloudIdentity").len(), 1);
    m.model.stop_proving();
    assert_eq!(m.model.proving(), None);
}

#[test]
fn leaves_a_sign_in_started_for_it_when_they_stop() {
    let m = mount(|opened| refuse_with(opened, "RemoveCloudPasskey", "sign_in_again"));
    let first = m.model.ways().rows.unwrap()[0].clone();
    m.model.remove_way(&first);
    m.run();
    assert_eq!(m.model.proving().unwrap().by, By::SignIn);
    m.model.sign_in_to_prove();
    assert_eq!(m.sign_in.signed.get(), 1);
    assert!(m.model.proving().unwrap().started);
    m.model.stop_proving();
    assert_eq!(m.sign_in.cancelled.get(), 1);
    assert_eq!(m.model.proving(), None);
}

#[test]
fn removes_nothing_where_the_sign_in_for_it_was_another_accounts_and_says_so() {
    let m = mount(|opened| refuse_with(opened, "RemoveCloudPasskey", "sign_in_again"));
    let first = m.model.ways().rows.unwrap()[0].clone();
    m.model.remove_way(&first);
    m.run();
    assert_eq!(m.model.proving().unwrap().by, By::SignIn);
    m.model.sign_in_to_prove();
    *m.sign_in.done.borrow_mut() = Some(lena());
    m.model.sign_in_moved();
    m.run();
    let words = althar_words::words().kit.screens.your_account(
        &althar_words::args::KitScreensYourAccountOn {
            this: device().this,
            This: device().This,
        },
    );
    assert_eq!(
        m.model.ways().said.as_deref(),
        Some(words.another_account.as_str())
    );
    assert!(m.sign_in.cancelled.get() >= 1);
    assert_eq!(m.model.proving(), None);
    assert_eq!(m.opened.calls.made_of("RemoveCloudPasskey").len(), 1);
}

#[test]
fn asks_nothing_of_a_way_in_until_it_knows_which_account_this_is() {
    let unnamed = person(None, "Mara Okafor", "mara@kestrel.dev", "mara");
    let m = mount_with(FakeSignIn::of(unnamed), |_| ());
    let first = m.model.ways().rows.unwrap()[0].clone();
    m.model.remove_way(&first);
    let words = althar_words::words().kit.screens.your_account(
        &althar_words::args::KitScreensYourAccountOn {
            this: device().this,
            This: device().This,
        },
    );
    assert_eq!(
        m.model.ways().said.as_deref(),
        Some(words.account_unread.as_str())
    );
    m.run();
    assert!(m.opened.calls.made_of("RemoveCloudPasskey").is_empty());
}

#[test]
fn stays_open_with_the_clouds_words_where_it_is_refused_for_want_of_anything_but_proof_and_closes()
{
    let m = mount(|opened| {
        opened.calls.hold("ScheduleCloudDeletion");
        refuse_with(opened, "ScheduleCloudDeletion", "unreachable");
    });
    m.model.ask_delete();
    assert_eq!(m.model.deleting().stage, Some(DeletingStage::Ask));
    m.model.delete_account();
    assert_eq!(m.model.deleting().stage, Some(DeletingStage::Busy));
    m.run();
    assert_eq!(
        m.opened.calls.made_of("ScheduleCloudDeletion")[0]["account"],
        "act_1"
    );
    assert!(m.opened.calls.let_go("ScheduleCloudDeletion"));
    m.run();
    let deleting = m.model.deleting();
    assert_eq!(
        (deleting.stage, deleting.problem.as_deref()),
        (Some(DeletingStage::Ask), Some(UNREACHABLE_WORDS))
    );
    m.model.close_delete();
    assert_eq!(m.model.deleting().stage, None);
}

#[test]
fn confirms_with_a_passkey_its_page_opened_once_and_goes_on_as_they_come_back_to_the_window() {
    let proved = Rc::new(Cell::new(false));
    let m = mount(|opened| {
        let proved = proved.clone();
        opened.calls.answer("ScheduleCloudDeletion", move |_| {
            if proved.get() {
                Ok(json!({ "dueAt": "2026-11-05T10:00:00.000Z" }))
            } else {
                Err(refused("confirm"))
            }
        });
        opened.calls.answer("ConfirmCloudIdentity", |_| {
            Ok(json!({ "page": "https://althar.ai/confirm?ceremony=cer_1" }))
        });
    });
    m.model.ask_delete();
    m.model.delete_account();
    m.run();
    assert_eq!(m.model.deleting().stage, Some(DeletingStage::Confirm));
    // Pressed again from the dialog before the browser was done: still waiting on it.
    m.model.delete_account();
    assert_eq!(m.model.deleting().stage, Some(DeletingStage::Confirming));
    m.run();
    assert_eq!(m.model.deleting().stage, Some(DeletingStage::Confirm));
    proved.set(true);
    m.model.window_focused();
    m.run();
    assert_eq!(m.model.deleting().stage, None);
    assert_eq!(
        m.kept().deletion.unwrap().due_at,
        "2026-11-05T10:00:00.000Z"
    );
    assert_eq!(m.opened.calls.made_of("ConfirmCloudIdentity").len(), 1);
}

#[test]
fn closes_cancelling_the_sign_in_started_to_prove_it() {
    let m = mount(|opened| refuse_with(opened, "ScheduleCloudDeletion", "sign_in_again"));
    m.model.ask_delete();
    m.model.delete_account();
    m.run();
    assert_eq!(m.model.deleting().stage, Some(DeletingStage::SignIn));
    m.model.sign_in_to_prove();
    m.model.close_delete();
    assert_eq!(m.sign_in.cancelled.get(), 1);
    assert_eq!(m.model.deleting().stage, None);
}

fn now() -> Timestamp {
    "2026-12-06T12:00:00.000Z".parse().unwrap()
}

#[test]
fn says_when_a_passkey_was_last_used_and_leaves_out_what_it_cant_name() {
    let ways: CloudSignInWays = serde_json::from_value(json!({
        "email": null,
        "passkeys": [{ "id": "cred_1", "name": "iCloud Keychain", "addedAt": "2026-12-02T09:00:00.000Z", "lastUsedAt": "2026-12-06T11:00:00.000Z" }],
        "providers": [
            { "provider": "unknown", "linkedAt": "2026-12-02T09:00:00.000Z" },
            { "provider": "google", "linkedAt": "2025-03-02T09:00:00.000Z" }
        ],
        "addPasskey": "https://althar.ai/passkeys/new"
    }))
    .unwrap();
    let rows = way_rows(&ways, now());
    assert_eq!(
        rows.iter()
            .map(|row| (row.kind, row.title.as_str()))
            .collect::<Vec<_>>(),
        [
            (WayKind::Passkey, "iCloud Keychain"),
            (WayKind::Google, "Google")
        ]
    );
    assert!(rows[0].note.starts_with("Last used "));
    // Another year's day says its year.
    assert!(rows[1].note.contains("2025"));
}

#[test]
fn names_a_place_by_what_it_is_where_its_device_isnt_said_and_how_it_signed_in_only_where_it_is_known()
 {
    let places: Vec<CloudPlace> = serde_json::from_value(json!([
        { "id": "ses_1", "via": "app", "signedInAt": "2026-12-02T09:00:00.000Z", "lastSeenAt": "2026-12-02T09:00:00.000Z", "here": false, "method": "unknown" },
        { "id": "ses_2", "via": "app", "signedInAt": "2026-12-02T09:00:00.000Z", "lastSeenAt": "2026-12-02T09:00:00.000Z", "here": true }
    ]))
    .unwrap();
    let rows = place_rows(&places, now());
    assert_eq!(
        rows.iter()
            .map(|row| (row.kind, row.title.as_str()))
            .collect::<Vec<_>>(),
        [
            (PlaceKind::Here, device().This),
            (PlaceKind::App, "A computer")
        ]
    );
    assert!(!rows[1].note.contains("signed in"));
}

#[test]
fn says_no_day_for_one_it_cant_read() {
    assert_eq!(day_of("not a day", false, now()), "");
}

#[test]
fn a_name_and_a_handle_refused_are_there_again_to_send() {
    let m = mount(|opened| refuse_with(opened, "ChangeCloudProfile", "unreachable"));
    m.model.set_name("Mara O.");
    m.run();
    m.model.set_handle("taken");
    m.run();
    assert_eq!(m.model.profile_unsent("name").as_deref(), Some("Mara O."));
    assert_eq!(m.model.profile_unsent("handle").as_deref(), Some("taken"));
}
