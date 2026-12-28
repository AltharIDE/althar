//! What the vectors can't hold of the fake: a call held until a test lets it on, and several fakes told apart by their token.

use std::sync::Arc;

use althar_connectors::credentials::Credential;
use althar_connectors::model::{
    ChosenField, CodeHost as _, Container, IssueChange, IssueQuery, IssueState, Mine, NewIssue,
    NewLink, Product, Tracker as _,
};
use althar_connectors::secret::Secret;
use althar_connectors::testing::{FakeIssue, FakeService, FakeServiceOptions, by_token, routed};
use tokio::sync::Semaphore;

fn linear() -> Arc<FakeService> {
    let fake = FakeService::new(FakeServiceOptions::of(Product::Linear));
    fake.add_issue(FakeIssue::new("MER-1", "Refunds"));
    fake.add_container(Container {
        id: "team-1".to_owned(),
        key: Some("MER".to_owned()),
        name: "Meridian".to_owned(),
    });
    Arc::new(fake)
}

fn signed_in(token: &str) -> Arc<Credential> {
    Arc::new(Credential::Key {
        token: Secret::new(token),
    })
}

#[tokio::test]
async fn a_call_waits_for_what_a_test_says_recorded_as_it_began() {
    let gate = Arc::new(Semaphore::new(0));
    let opens = Arc::clone(&gate);
    let fake = FakeService::new(FakeServiceOptions {
        waits_for: Some(Arc::new(move |method| {
            let (gate, held) = (Arc::clone(&gate), method == "account");
            Box::pin(async move {
                if held {
                    let _open = gate.acquire().await;
                }
            })
        })),
        ..FakeServiceOptions::default()
    });
    let host = Arc::new(fake).adapter().host.expect("GitHub is a host");
    let mut asked = host.account();
    assert!(futures_util::poll!(&mut asked).is_pending());
    assert_eq!(host.repositories().await, Ok(Vec::new()));
    opens.add_permits(1);
    assert_eq!(asked.await.expect("it signs in").login, "you");
}

#[tokio::test]
async fn several_are_each_reached_by_their_own_token_and_the_first_by_any_other() {
    let (first, second) = (linear(), linear());
    let services = by_token(
        ("one", Arc::clone(&first)),
        vec![("two", Arc::clone(&second))],
    );
    let theirs = services.tracker(signed_in("two"));
    let issue = theirs.issue("MER-1").await.expect("an issue");
    theirs.account().await.expect("an account");
    theirs.mine(&Mine::default()).await.expect("issues");
    let open = IssueQuery::of(IssueState::Open, 5);
    theirs.find(&open).await.expect("a page");
    theirs.comment(&issue, "Said.").await.expect("a comment");
    let said = theirs.comments(&issue, 5).await.expect("comments");
    assert_eq!(said.len(), 1);
    let link = NewLink {
        url: "https://example.com".to_owned(),
        title: "Example".to_owned(),
    };
    theirs.link(&issue, &link).await.expect("a link");
    theirs.start(&issue).await.expect("it starts");
    theirs.containers().await.expect("containers");
    let new = NewIssue {
        title: "New".to_owned(),
        body: String::new(),
        labels: Vec::new(),
        priority: None,
        fields: None,
    };
    theirs.create("team-1", &new).await.expect("an issue");
    let status = ChosenField::Status;
    theirs.choices(&issue, status, None).await.expect("choices");
    let within = theirs.choices_in("team-1", status, None).await;
    assert_eq!(within.expect("choices").len(), 6);
    let renamed = IssueChange {
        title: Some("Renamed".to_owned()),
        ..IssueChange::default()
    };
    theirs.update(&issue, &renamed).await.expect("an issue");
    assert_eq!((first.calls().len(), second.calls().len()), (0, 13));

    for token in ["one", "three"] {
        let account = services.tracker(signed_in(token));
        account.account().await.expect("an account");
    }
    assert_eq!(first.calls(), ["account", "account"]);
    let always = Arc::clone(&second);
    let one = routed(move |_| Arc::clone(&always)).tracker(signed_in("any"));
    assert_eq!(one.product(), Product::Linear);
    let own = second.adapter().tracker.expect("Linear is a tracker");
    assert_eq!(one.capabilities(), own.capabilities());
}

#[test]
#[should_panic(expected = "Linear is a tracker, with no hosting")]
fn a_trackers_is_never_read_as_a_hosts() {
    linear().hosting();
}
