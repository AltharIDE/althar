//! A project's repository put on a code host (`shared/cards/putOnHost.test.tsx`): published privately, its host read again
//! before the card closes; a refusal keeps the form editable, with feedback at the name where it is taken.

mod support;

use std::cell::Cell;
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::{ApiError, ErrorCode, ErrorCodePublishRefused, Product};
use althar_window::shared::cards::put_on_host::{ErrorAt, HostConnection, PutOnHost};
use serde_json::{Value, json};

use support::{Opened, opened};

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
            "repo",
            "project",
            "main",
            HostConnection {
                id: "github".into(),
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

fn owners() -> Value {
    json!([{ "id": "ada", "name": "ada", "kind": "user" }])
}

#[test]
fn publishes_an_existing_projects_repository_privately_then_refreshes_its_host_before_closing() {
    let opened = opened();
    opened
        .calls
        .answer("ListRepositoryOwners", |_| Ok(owners()));
    opened.calls.hold("PublishRepository");
    opened.calls.answer("PublishRepository", |_| {
        Ok(json!({ "remote": "ada/project", "webUrl": "https://github.com/ada/project", "branch": "main" }))
    });
    let at = card(&opened);
    opened.runtime.run();
    assert!(at.card.can_create());
    at.card.create();
    opened.runtime.run();
    let made = opened.calls.made_of("PublishRepository");
    assert_eq!(made.len(), 1);
    assert_eq!(
        made[0]["at"],
        json!({ "projectId": "p1", "repositoryId": "repo" })
    );
    assert_eq!(made[0]["connectionId"], json!("github"));
    assert_eq!(
        made[0]["owner"],
        json!({ "id": "ada", "name": "ada", "kind": "user" })
    );
    assert_eq!(
        (&made[0]["name"], &made[0]["private"]),
        (&json!("project"), &json!(true))
    );
    assert_eq!(at.done.get(), 0);
    assert!(at.card.busy(), "Back is held while the host answers");
    opened.calls.let_go("PublishRepository");
    opened.runtime.run();
    assert_eq!(at.done.get(), 1);
}

#[test]
fn keeps_a_refused_publication_editable_with_name_specific_feedback_when_taken() {
    for taken in [true, false] {
        let opened = opened();
        opened
            .calls
            .answer("ListRepositoryOwners", |_| Ok(owners()));
        let attempts = Rc::new(Cell::new(0));
        let counting = attempts.clone();
        opened.calls.answer("PublishRepository", move |_| {
            counting.set(counting.get() + 1);
            if counting.get() > 1 {
                return Ok(json!({ "remote": "ada/next", "webUrl": "https://github.com/ada/next", "branch": "main" }));
            }
            Err(if taken {
                Failed::of(ApiError::coded(
                    ErrorCode::PublishRefused(
                        serde_json::from_value::<ErrorCodePublishRefused>(
                            json!({ "_tag": "PublishRefused", "remote": "ada/project", "why": "taken" }),
                        )
                        .unwrap(),
                    ),
                    "That name is taken.",
                ))
            } else {
                Failed::unsent(ApiError::connection_closed())
            })
        });
        let at = card(&opened);
        opened.runtime.run();
        at.card.create();
        opened.runtime.run();
        let error = at.card.error().expect("it says why");
        assert_eq!(error.at, if taken { ErrorAt::Name } else { ErrorAt::Card });
        if !taken {
            assert_eq!(
                error.said,
                "Althar's runtime didn't answer. If it keeps happening, restart Althar."
            );
        }
        at.card.set_name("");
        assert!(!at.card.can_create(), "Create and push is disabled");
        at.card.set_name(" next ");
        if taken {
            assert!(
                at.card.error().is_none(),
                "the name's error goes as it is edited"
            );
        }
        at.card.create();
        opened.runtime.run();
        assert_eq!(at.done.get(), 1);
        assert_eq!(
            opened.calls.made_of("PublishRepository")[1]["name"],
            json!("next")
        );
        assert_eq!(at.back.get(), 0);
    }
}
