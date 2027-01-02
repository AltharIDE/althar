//! Reviews posted over a stand-in of a host's network, where the host has no call for the whole of one.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use althar_connectors::code_hosts::host_reviews::{
    Review, post_host_review, review_commit_matches,
};
use althar_connectors::errors::ConnectorFailed;
use althar_connectors::http::Http;
use althar_connectors::model::{Account, NewReview, Product, ReviewEvent};
use althar_kit::clock::SteppedClock;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::adapters::text;
use crate::limits::{Service, json as whole, options};
use crate::replay::{Case, Play, Stage, Step, ended, ok, read};

/// HTTP to the host a review is posted on.
pub struct Reviews(Option<Arc<Http>>);

impl Reviews {
    pub fn new(stage: &Stage, case: &Case) -> Self {
        let options = &case.input.options;
        let posts = case.input.make == "http";
        let http = || Http::new(read(&options["product"]), &stage.options(options));
        Self(posts.then(|| Arc::new(http())))
    }
}

/// Who a review's account was, or why it wasn't learnt.
fn account(kept: &Value) -> Result<Account, ConnectorFailed> {
    match kept.get("ok") {
        Some(account) => Ok(read(account)),
        None => Err(read(&kept["failed"])),
    }
}

impl Play for Reviews {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        let input = &step.input;
        Box::pin(async move {
            let Some(http) = &self.0 else {
                let current = input[1].as_str();
                return ok(review_commit_matches(text(&input[0]), current));
            };
            let graphql = input.get(4).filter(|given| !given.is_null());
            let graphql = graphql.map(|given| {
                let number = given["number"].to_string();
                let change = json!({ "path": given["project"], "iid": number });
                (text(&given["url"]), change)
            });
            let review = Review {
                product: read(&input[0]),
                http,
                at: text(&input[1]),
                graphql,
            };
            let me = Box::pin(std::future::ready(account(&input[3])));
            ended(post_host_review(review, &read(&input[2]), me).await)
        })
    }
}

/// None of the vectors', which are played beside this: one review at a time is posted on a merge request, in the whole program.
const AT: &str = "https://gitlab.test/api/v4/projects/1/merge_requests/90";

/// A merge request on GitLab whose second read never ends: a review of it waits there, its notes staged.
fn stuck_after_staging() -> Arc<Service> {
    let reads = AtomicUsize::new(0);
    Service::new(move |request| {
        let drafts = format!("{AT}/draft_notes");
        let answer = match (request.method.as_str(), request.url.as_str()) {
            ("GET", AT) if reads.fetch_add(1, Ordering::Relaxed) == 1 => return None,
            ("GET", AT) => json!({
                "sha": "a",
                "author": { "id": 1 },
                "diff_refs": { "base_sha": "b", "start_sha": "b", "head_sha": "a" },
            }),
            ("GET", at) if at == drafts => json!([]),
            ("POST", at) if at == drafts => json!({ "id": 5 }),
            _ => json!({}),
        };
        Some(whole(answer.to_string(), &[]))
    })
}

#[tokio::test(start_paused = true)]
async fn a_review_let_go_of_takes_its_drafts_back_and_only_one_is_staged_at_once() {
    let service = stuck_after_staging();
    let http = Http::new(
        Product::GitLab,
        &options(&service, SteppedClock::new().shared()),
    );
    let http = Arc::new(http);
    let review = NewReview {
        event: ReviewEvent::Comment,
        body: "Read".to_owned(),
        commit: None,
        comments: Vec::new(),
        typed: false,
    };
    let post = || {
        let at = Review {
            product: Product::GitLab,
            http: &http,
            at: AT,
            graphql: None,
        };
        let me = json!({ "ok": { "id": "2", "login": "you", "name": null } });
        let me = Box::pin(std::future::ready(account(&me)));
        post_host_review(at, &review, me)
    };
    let said = |method: &str| {
        let asked = service.asked().into_iter();
        let asked = asked.filter(|one| one.method == method);
        asked.map(|one| one.url).collect::<Vec<_>>()
    };

    let mut first = Box::pin(post());
    let waits = tokio::time::timeout(Duration::from_millis(1), &mut first).await;
    assert!(waits.is_err(), "it waits on its second read");
    let second = post().await.expect_err("one at a time");
    assert_eq!(
        second.message,
        "Another review of this merge request is being posted."
    );
    assert_eq!(said("DELETE"), Vec::<String>::new());

    drop(first);
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert_eq!(said("DELETE"), [format!("{AT}/draft_notes/5")]);
    assert_eq!(said("POST"), [format!("{AT}/draft_notes")]);
    let third = post().await.expect_err("GitLab lists no draft it made");
    assert!(third.message.contains("disappeared"), "{}", third.message);
}

/// How a review with only words in it ends, where the answers to these requests, by their place, are larger than Althar reads.
async fn unread(large: impl Fn(usize) -> bool + Send + Sync + 'static) -> (String, Vec<String>) {
    let asked = AtomicUsize::new(0);
    let staged = AtomicUsize::new(0);
    let service = Service::new(move |request| {
        let drafts = format!("{AT}/draft_notes");
        if large(asked.fetch_add(1, Ordering::Relaxed)) {
            return Some(whole(" ".repeat(16 * 1024 * 1024 + 1), &[]));
        }
        let answer = match (request.method.as_str(), request.url.as_str()) {
            ("GET", AT) => json!({
                "sha": "a",
                "author": { "id": 1 },
                "diff_refs": { "base_sha": "b", "start_sha": "b", "head_sha": "a" },
            }),
            ("GET", at) if at == drafts && staged.load(Ordering::Relaxed) == 0 => json!([]),
            ("GET", at) if at == drafts => json!([{ "id": 5 }]),
            ("POST", at) if at == drafts => {
                staged.fetch_add(1, Ordering::Relaxed);
                json!({ "id": 5 })
            }
            _ => json!({}),
        };
        Some(whole(answer.to_string(), &[]))
    });
    let options = options(&service, SteppedClock::new().shared());
    let http = Arc::new(Http::new(Product::GitLab, &options));
    let review = NewReview {
        event: ReviewEvent::Comment,
        body: "Read".to_owned(),
        commit: None,
        comments: Vec::new(),
        typed: false,
    };
    let at = Review {
        product: Product::GitLab,
        http: &http,
        at: AT,
        graphql: None,
    };
    let me = json!({ "ok": { "id": "2", "login": "you", "name": null } });
    let me = Box::pin(std::future::ready(account(&me)));
    let refused = post_host_review(at, &review, me).await;
    let refused = refused.expect_err("an answer too large to read");
    let sent = service.asked().into_iter().map(|one| one.method);
    (refused.message, sent.collect())
}

#[tokio::test]
async fn part_of_a_review_is_said_to_be_posted_only_where_a_writes_answer_was_too_large() {
    let part = |said: &str| said.starts_with("Part of this review was posted");
    let (said, sent) = unread(|at| at == 0).await;
    assert!(!part(&said), "{said}");
    assert_eq!(sent, ["GET"]);
    // Read again once its draft is staged: the draft is taken back, and none of it was posted.
    let (said, sent) = unread(|at| at == 3).await;
    assert!(!part(&said), "{said}");
    assert_eq!(sent, ["GET", "GET", "POST", "GET", "DELETE"]);
    // The drafts are published, and what GitLab says of it can't be read.
    let (said, sent) = unread(|at| at == 5).await;
    assert!(part(&said), "{said}");
    assert_eq!(sent.last().map(String::as_str), Some("POST"));
}
