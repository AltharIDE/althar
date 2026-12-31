//! A change goes back, or is said yes to, only from what its settings were as they were looked at, looked at again in the
//! transaction that makes it. What each call does and says is held by the harness
//! (packages/runtime-conformance/scenarios/coordinatorsSettings.ts).

#[allow(dead_code, reason = "a store's own tests use the rest")]
#[path = "../../../store/tests/support/home.rs"]
mod home;

use althar_record::fields;
use althar_rt_place::settings::set_review_seal_style;
use althar_wire::SealStyle;

use super::*;
use home::{Home, PERSON, PROJECT};

/// Puts the seal's look back to wax, looked at as it `stood`, over one that is a colophon by the time it is written.
async fn puts_back(home: &Home, stood: &str) -> Result<Json, Unmade> {
    let planned = Planned {
        section: section_of("althar/pull-requests").unwrap(),
        project_id: PROJECT.to_owned(),
        change: fields! { "reviewSealStyle" => "wax" },
        stood: Some(fields! { "reviewSealStyle" => stood }),
        ready: Ready::default(),
        steps: Vec::new(),
    };
    let instance = Instance {
        workspace_id: String::new(),
        device_id: String::new(),
        person_id: PERSON.to_owned(),
        system_id: String::new(),
        coordinator_id: String::new(),
    };
    let make = move |writing: &Writing<'_>| {
        set_review_seal_style(writing, SealStyle::Colophon)?;
        Ok(planned.make(writing, PERSON, &instance)?.decided.after)
    };
    home.ledger.write(None, make).await
}

#[tokio::test]
async fn a_change_is_made_only_over_what_was_looked_at() {
    let home = Home::of(&Json::Null);
    assert!(matches!(puts_back(&home, "ring").await, Err(Unmade::Moot)));
    let Ok(made) = puts_back(&home, "colophon").await else {
        panic!("nothing was made");
    };
    assert_eq!(made.text(), r#"{"reviewSealStyle":"wax"}"#);
}
