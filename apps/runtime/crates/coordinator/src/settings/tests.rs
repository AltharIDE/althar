//! A change goes back, or is said yes to, only from what its settings were as they were looked at, looked at again in the
//! transaction that makes it. What each call does and says is held by the harness
//! (packages/runtime-conformance/scenarios/coordinatorsSettings.ts).

#[allow(dead_code, reason = "a store's own tests use the rest")]
#[path = "../../../store/tests/support/home.rs"]
pub(crate) mod home;

use althar_record::fields;
use althar_rt_place::projects::setup::{Recorded, Tidy};
use althar_rt_place::settings::set_review_seal_style;
use althar_wire::SealStyle;

use super::*;
use home::{Home, PERSON, PROJECT};

/// Puts the seal's look back to wax, looked at as it `stood`, over one that is a colophon by the time it is written.
async fn puts_back(home: &Home, stood: &str) -> Result<Json, Unmade> {
    let made = made(home, stood, None).await?;
    Ok(made.decided.after)
}

/// The same, waiting for the person as `waits` says, whatever it moves.
async fn made(home: &Home, stood: &str, waits: Option<&'static str>) -> Result<Made, Unmade> {
    let planned = Planned {
        section: section_of("althar/pull-requests").unwrap(),
        project_id: PROJECT.to_owned(),
        change: fields! { "reviewSealStyle" => "wax" },
        stood: Some(fields! { "reviewSealStyle" => stood }),
        ready: Ready::default(),
        steps: Vec::new(),
        waits,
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
        planned.make(writing, PERSON, &instance)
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

#[tokio::test]
async fn a_change_that_lets_agents_do_no_more_waits_only_where_it_is_told_to() {
    let home = Home::of(&Json::Null);
    let waits = |made: Result<Made, Unmade>| {
        let Ok(made) = made else {
            panic!("nothing was made");
        };
        let waits = made.waits.into_iter().map(|one| one.words);
        waits.collect::<Vec<_>>()
    };
    assert!(waits(made(&home, "colophon", None).await).is_empty());
    let told = made(&home, "colophon", Some("it is theirs")).await;
    assert_eq!(waits(told), ["it is theirs"]);
}

#[test]
fn a_setup_waits_where_it_gives_a_folder_more_or_takes_the_place_of_the_persons() {
    let tidy = |copy: &[&str], commands: &[&str], teardown: &[&str]| {
        let all = |lines: &[&str]| lines.iter().map(|&line| line.to_owned()).collect();
        Tidy {
            copy: all(copy),
            commands: all(commands),
            teardown: all(teardown),
        }
    };
    let kept = |task_id: Option<&str>| Recorded {
        copy: vec![".env".to_owned()],
        commands: vec!["one".to_owned(), "two".to_owned()],
        teardown: Some(vec!["undo".to_owned()]),
        at: String::new(),
        task_id: task_id.map(str::to_owned),
    };
    let leads = kept(Some("task_1"));
    for (before, after, waits) in [
        (None, tidy(&[], &[], &[]), false),
        (None, tidy(&[], &["one"], &[]), true),
        (None, tidy(&[".env"], &[], &[]), true),
        (None, tidy(&[], &[], &["undo"]), true),
        (
            Some(&leads),
            tidy(&[".env"], &["one", "two"], &["undo"]),
            false,
        ),
        (Some(&leads), tidy(&[], &["two"], &[]), false),
        (Some(&leads), tidy(&[], &["two", "one"], &[]), true),
        (Some(&leads), tidy(&[], &["one; two"], &[]), true),
        (Some(&kept(None)), tidy(&[], &[], &[]), true),
    ] {
        assert_eq!(setup_waits(before, &after), waits, "{after:?}");
    }
}
