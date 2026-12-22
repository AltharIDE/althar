//! Whether each paired phone approves (`approvals.test.tsx`, ADR-119): Let it approve, waiting for the phone to finish in
//! Althar, its key to confirm by the print the phone shows too, and Stop approvals. Each press shows at once, and the
//! approvers are read again as the workspace says its devices changed.

mod support;

use althar_client::reads::{Heard, Touching};
use althar_contract::{
    Approver, ErrorCode, ErrorCodeForbidden, ErrorCodeForbiddenWhy, ErrorCodeNotFound,
};
use althar_window::features::phones::approvals::{
    Approval, Approvals, ENROLLMENT_LIFETIME, Held, approval_of,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use support::{Opened, opened};

const PHONE: &str = "dev_1a2b3c4d5e6f708192a3b4c5d6e7f809";
const NOW: u64 = 1_000_000;

fn enrolled(more: Value) -> Value {
    let mut approver = json!({
        "approverId": format!("apr_{}", "1".repeat(32)), "deviceId": PHONE,
        "fingerprint": format!("3f2a91c07b4ed215{}", "0".repeat(48)), "platform": "ios",
        "protection": "secure_enclave", "unlock": "biometric", "enrolledAt": "2026-12-20T11:00:00Z",
        "confirmedAt": null, "revokedAt": null,
    });
    for (key, value) in more.as_object().unwrap() {
        approver[key] = value.clone();
    }
    approver
}

fn of(approvers: &[Value], held: &Held, now: u64) -> Approval {
    let approvers: Vec<Approver> = (approvers.iter())
        .map(|one| serde_json::from_value(one.clone()).unwrap())
        .collect();
    let today: Timestamp = "2026-12-20T12:00:00Z".parse().unwrap();
    approval_of(PHONE, &approvers, held, now, today, &TimeZone::UTC)
}

#[test]
fn offers_to_let_a_phone_approve_and_counts_down_one_asked_until_its_enrollment_runs_out() {
    assert_eq!(of(&[], &Held::default(), NOW), Approval::Off);
    let mut asked = Held::default();
    asked.waiting.insert(PHONE.into(), NOW + 90_000);
    assert_eq!(of(&[], &asked, NOW), Approval::Waiting { left: 90_000 });
    assert_eq!(of(&[], &asked, NOW + 90_000), Approval::Off);
}

#[test]
fn shows_a_key_to_confirm_by_its_print_where_it_is_kept_and_what_unlocks_it_on_its_phone() {
    let confirm = |more: Value| match of(&[enrolled(more)], &Held::default(), NOW) {
        Approval::Confirm {
            print,
            place,
            unlock,
        } => (print, place, unlock),
        other => panic!("nothing to confirm: {other:?}"),
    };
    let (print, place, unlock) = confirm(json!({}));
    assert_eq!(print, "3F2A 91C0 7B4E D215");
    assert_eq!(place, "the Secure Enclave");
    assert_eq!(unlock, "Face ID or Touch ID");
    let (_, place, unlock) = confirm(json!({ "platform": "android", "protection": "strongbox" }));
    assert_eq!(place, "StrongBox");
    assert_eq!(unlock, "a fingerprint or face");
    assert_eq!(confirm(json!({ "unlock": "passcode" })).2, "its passcode");
}

#[test]
fn says_since_when_a_confirmed_one_approves_holds_one_confirmed_here_and_none_taken_off_here() {
    let id = format!("apr_{}", "1".repeat(32));
    let on = Approval::On {
        since: "Today".into(),
        place: "the Secure Enclave".into(),
    };
    let confirmed = enrolled(json!({ "confirmedAt": "2026-12-20T12:00:00Z" }));
    assert_eq!(
        of(std::slice::from_ref(&confirmed), &Held::default(), NOW),
        on
    );
    let mut held = Held::default();
    held.confirmed.insert(id.clone());
    assert_eq!(of(&[enrolled(json!({}))], &held, NOW), on);
    let mut held = Held::default();
    held.stopped.insert(id);
    assert_eq!(of(&[confirmed], &held, NOW), Approval::Off);
}

fn lists(on: &Opened, approvers: &[Value]) {
    let answer = json!({ "approvers": approvers });
    on.calls
        .answer("ListApprovers", move |_| Ok(answer.clone()));
}

fn devices_changed(on: &Opened) {
    on.workspace.feed().heard(&Heard::changed(Touching::new(
        "client_device",
        PHONE,
        None,
        None,
    )));
    on.runtime.run();
}

#[test]
fn lets_a_phone_approve_waits_for_it_confirms_its_key_and_stops_it_each_at_once() {
    let on = opened();
    lists(&on, &[]);
    let approvals = Approvals::new(on.workspace.clone(), &on.scope);
    assert_eq!(approvals.of(PHONE), None);
    on.runtime.run();
    assert_eq!(approvals.of(PHONE), Some(Approval::Off));

    // The workspace hasn't answered yet: the row says what to do at once.
    on.calls.hold("CreateApproverEnrollment");
    approvals.let_approve(PHONE);
    let left = ENROLLMENT_LIFETIME;
    assert_eq!(approvals.of(PHONE), Some(Approval::Waiting { left }));
    on.runtime.adjust(1_000);
    let left = left - 1_000;
    assert_eq!(approvals.of(PHONE), Some(Approval::Waiting { left }));

    // The phone enrolled its key: the workspace says its device changed, and the key shows to confirm.
    lists(&on, &[enrolled(json!({}))]);
    devices_changed(&on);
    assert!(matches!(
        approvals.of(PHONE),
        Some(Approval::Confirm { .. })
    ));
    let confirmed = enrolled(json!({ "confirmedAt": "2026-12-20T12:00:00Z" }));
    on.calls
        .answer("ConfirmApprover", move |_| Ok(confirmed.clone()));
    approvals.confirm(PHONE);
    assert!(matches!(approvals.of(PHONE), Some(Approval::On { .. })));
    on.runtime.run();
    assert_eq!(on.calls.made_of("ConfirmApprover").len(), 1);

    on.calls.accept("RevokeApprover");
    approvals.stop(PHONE);
    assert_eq!(approvals.of(PHONE), Some(Approval::Off));
    on.runtime.run();
    assert_eq!(approvals.of(PHONE), Some(Approval::Off));
}

#[test]
fn lets_go_of_one_whose_enrollment_ran_out() {
    let on = opened();
    lists(&on, &[]);
    let approvals = Approvals::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    on.calls.hold("CreateApproverEnrollment");
    approvals.let_approve(PHONE);
    on.runtime.adjust(ENROLLMENT_LIFETIME);
    assert_eq!(approvals.of(PHONE), Some(Approval::Off));
}

#[test]
fn puts_a_key_back_to_confirm_with_why_where_the_workspace_refuses() {
    let on = opened();
    lists(&on, &[enrolled(json!({}))]);
    let approvals = Approvals::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    on.calls.refuse(
        "ConfirmApprover",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    approvals.confirm(PHONE);
    on.runtime.run();
    assert!(matches!(
        approvals.of(PHONE),
        Some(Approval::Confirm { .. })
    ));
    assert!(approvals.problem().is_some_and(|why| !why.is_empty()));
}

#[test]
fn says_nothing_of_approving_where_the_window_cant_let_a_phone_approve() {
    let on = opened();
    on.calls.refuse(
        "ListApprovers",
        ErrorCode::Forbidden(ErrorCodeForbidden {
            tag: Default::default(),
            why: ErrorCodeForbiddenWhy::Admin,
            extra: Default::default(),
        }),
    );
    let approvals = Approvals::new(on.workspace.clone(), &on.scope);
    on.runtime.run();
    assert!(!approvals.shows());
    assert_eq!(approvals.of(PHONE), None);
}
