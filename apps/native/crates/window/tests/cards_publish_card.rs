//! A repository put on a code host from a task's card (`shared/cards/publishCard.test.tsx`): the form waits for the host's
//! owners, publishes once and keeps busy until the host has answered, keeps a refusal on the card, and offers the code
//! hosts connected first.

mod cards_fixtures;
mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Failed, Read, ReadKey};
use althar_contract::{
    ApiError, ErrorCode, ErrorCodePublishRefused, ErrorCodePublishRefusedWhy, Product,
    RepositoryOwner,
};
use althar_window::shared::cards::put_on_host::{ErrorAt, HostConnection, PutOnHost, host_choices};
use futures_lite::future::FutureExt;
use serde_json::{Value, json};

use support::{Opened, opened};

fn owner() -> Value {
    json!({ "id": "ada", "name": "ada", "kind": "user" })
}

fn organisation() -> Value {
    json!({ "id": "northwind", "name": "Northwind", "kind": "organization" })
}

struct At {
    card: PutOnHost,
    done: Rc<Cell<u32>>,
    back: Rc<Cell<u32>>,
}

fn card(opened: &Opened) -> At {
    let (done, back) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (finished, returned) = (done.clone(), back.clone());
    At {
        card: PutOnHost::new(
            opened.workspace.clone(),
            &opened.scope,
            "p1",
            "app",
            "kestrel",
            "trunk",
            HostConnection {
                id: "conn1".into(),
                name: "GitHub".into(),
                product: Product::Github,
                thing: "repository".into(),
            },
            move || finished.set(finished.get() + 1),
            move || returned.set(returned.get() + 1),
        ),
        done,
        back,
    }
}

fn published() -> Value {
    json!({ "remote": "ada/kestrel", "webUrl": "https://github.com/ada/kestrel", "branch": "trunk" })
}

fn refused(taken: bool) -> Failed {
    Failed::of(ApiError::coded(
        ErrorCode::PublishRefused(ErrorCodePublishRefused {
            remote: "ada/kestrel".into(),
            why: if taken {
                ErrorCodePublishRefusedWhy::Taken
            } else {
                ErrorCodePublishRefusedWhy::PushFailed
            },
            ..serde_json::from_value(
                json!({ "_tag": "PublishRefused", "remote": "ada/kestrel", "why": "taken" }),
            )
            .unwrap()
        }),
        "Refused.",
    ))
}

#[test]
fn waits_for_the_hosts_owners_and_keeps_an_empty_name_or_empty_owner_list_from_being_published() {
    let opened = opened();
    opened.calls.hold("ListRepositoryOwners");
    opened
        .calls
        .answer("ListRepositoryOwners", |_| Ok(json!([])));
    opened.calls.accept("PublishRepository");
    let at = card(&opened);
    opened.runtime.run();
    assert!(
        !at.card.can_create(),
        "Create and push is disabled while the owners are read"
    );
    assert_eq!(at.card.owners(), None);
    // The host has no owners to offer.
    assert!(opened.calls.let_go("ListRepositoryOwners"));
    opened.runtime.run();
    assert_eq!(at.card.owners(), Some(Vec::new()));
    assert!(!at.card.can_create());
    // Owners come in.
    let owners: Vec<RepositoryOwner> = vec![serde_json::from_value(owner()).unwrap()];
    opened
        .workspace
        .reads()
        .set::<Vec<RepositoryOwner>>(&keys::repository_owners("conn1").key, |_| Some(owners));
    assert!(at.card.can_create());
    at.card.set_name("");
    assert!(!at.card.can_create());
    at.card.create();
    opened.runtime.run();
    assert!(opened.calls.made_of("PublishRepository").is_empty());
    at.card.back();
    assert_eq!(at.back.get(), 1);
}

/// A read the renderer's own screens keep, counted as it is read: what the card reads again once it published.
fn counted(key: ReadKey, count: &Rc<Cell<u32>>) -> Read<u32> {
    let count = count.clone();
    Read::new(key, move |_, _| {
        count.set(count.get() + 1);
        let now = count.get();
        async move { Ok(now) }.boxed_local()
    })
}

#[test]
fn publishes_privately_once_keeps_the_form_busy_until_confirmed_then_refreshes_repository_and_thread_reads()
 {
    let opened = opened();
    opened
        .calls
        .answer("ListRepositoryOwners", |_| Ok(json!([owner()])));
    opened.calls.hold("PublishRepository");
    opened
        .calls
        .answer("PublishRepository", |_| Ok(published()));
    let (repositories, threads) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let _repositories = opened.workspace.reads().watch(
        &counted(ReadKey::new("repositories").and("p1"), &repositories),
        true,
        || {},
    );
    let _thread = opened.workspace.reads().watch(
        &counted(ReadKey::new("thread").and("th1"), &threads),
        true,
        || {},
    );
    let at = card(&opened);
    opened.runtime.run();
    assert!(at.card.can_create());
    at.card.create();
    at.card.create();
    opened.runtime.run();
    assert_eq!(
        opened.calls.made_of("PublishRepository").len(),
        1,
        "once, while it is busy"
    );
    let made = &opened.calls.made_of("PublishRepository")[0];
    assert_eq!(
        made["at"],
        json!({ "projectId": "p1", "repositoryId": "app" })
    );
    assert_eq!(made["connectionId"], json!("conn1"));
    assert_eq!(made["owner"], owner());
    assert_eq!(
        (&made["name"], &made["private"]),
        (&json!("kestrel"), &json!(true))
    );
    assert!(at.card.busy());
    at.card.back();
    assert_eq!(at.back.get(), 0, "Back is held while it is busy");
    assert_eq!(at.done.get(), 0);
    assert!(opened.calls.let_go("PublishRepository"));
    opened.runtime.run();
    assert_eq!(at.done.get(), 1);
    assert_eq!((repositories.get(), threads.get()), (2, 2), "read again");
}

#[test]
fn uses_the_organisation_and_visibility_explicitly_chosen_by_the_person() {
    let opened = opened();
    opened.calls.answer("ListRepositoryOwners", |_| {
        Ok(json!([owner(), organisation()]))
    });
    opened
        .calls
        .answer("PublishRepository", |_| Ok(published()));
    let at = card(&opened);
    opened.runtime.run();
    assert_eq!(at.card.owner().map(|owner| owner.id), Some("ada".into()));
    at.card.choose_owner("northwind");
    at.card.set_private(false);
    at.card.create();
    opened.runtime.run();
    assert_eq!(at.done.get(), 1);
    let made = &opened.calls.made_of("PublishRepository")[0];
    assert_eq!(made["owner"], organisation());
    assert_eq!(made["private"], json!(false));
}

#[test]
fn keeps_a_refused_publication_on_the_card_and_retries_only_after_another_explicit_press() {
    // (the refusal, whether it is at the name)
    let cases: Vec<(Box<dyn Fn() -> Failed>, bool)> = vec![
        (Box::new(|| refused(true)), true),
        (Box::new(|| refused(false)), false),
        (
            Box::new(|| Failed::unsent(ApiError::connection_closed())),
            false,
        ),
    ];
    for (failure, at_name) in cases {
        let opened = opened();
        opened
            .calls
            .answer("ListRepositoryOwners", |_| Ok(json!([owner()])));
        let attempts = Rc::new(RefCell::new(0));
        let counting = attempts.clone();
        opened.calls.answer("PublishRepository", move |_| {
            *counting.borrow_mut() += 1;
            if *counting.borrow() == 1 {
                Err(failure())
            } else {
                Ok(json!({ "remote": "ada/other", "webUrl": "https://github.com/ada/other", "branch": "trunk" }))
            }
        });
        let at = card(&opened);
        opened.runtime.run();
        at.card.create();
        opened.runtime.run();
        let error = at.card.error().expect("it says why");
        assert_eq!(
            error.at,
            if at_name {
                ErrorAt::Name
            } else {
                ErrorAt::Card
            }
        );
        assert!(!error.said.is_empty());
        assert!(!at.card.busy(), "editable again");
        assert_eq!(at.done.get(), 0);
        at.card.set_name("other");
        assert_eq!(
            at.card.error().is_some(),
            !at_name,
            "typing a new name takes the name's error back, not the card's"
        );
        assert_eq!(*attempts.borrow(), 1);
        at.card.create();
        opened.runtime.run();
        assert_eq!(at.done.get(), 1);
        assert_eq!(
            opened.calls.made_of("PublishRepository")[1]["name"],
            json!("other")
        );
    }
}

fn connection(over: Value) -> Value {
    let mut base = json!({
        "id": "conn1", "product": "github", "name": "GitHub", "webUrl": "https://github.com",
        "account": { "login": "you", "name": "You" }, "auth": "device_flow", "state": "ready",
    });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

#[test]
fn offers_connected_code_hosts_first_leaving_trackers_and_unavailable_credentials_out_of_publishing()
 {
    let ids = |choices: &althar_window::shared::cards::put_on_host::HostChoices| -> Vec<String> {
        choices.hosts.iter().map(|host| host.id.clone()).collect()
    };
    assert_eq!(ids(&host_choices(None)), ["github", "gitlab", "bitbucket"]);
    let list = serde_json::from_value(json!({
        "cursor": 2, "products": [], "places": [],
        "connections": [
            connection(json!({})),
            connection(json!({ "id": "expired", "state": "reauth_required" })),
            connection(json!({ "id": "tracker", "product": "linear" })),
            connection(json!({ "id": "gitlab", "product": "gitlab", "name": "My GitLab" })),
        ],
    }))
    .unwrap();
    let chosen = host_choices(Some(&list));
    assert_eq!(
        chosen
            .ready
            .iter()
            .map(|host| host.id.as_str())
            .collect::<Vec<_>>(),
        ["conn1", "gitlab"]
    );
    assert_eq!(
        chosen
            .hosts
            .iter()
            .map(|host| (host.id.as_str(), host.connected, host.thing))
            .collect::<Vec<_>>(),
        [
            ("conn1", true, "repository"),
            ("gitlab", true, "project"),
            ("bitbucket", false, "repository"),
        ]
    );
}
