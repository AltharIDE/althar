//! What a call may take, hold and say: how long, how big, how much is kept, and that nothing it was signed in with is in
//! what it says of itself. The TypeScript's own cases of these are too long to be kept as vectors.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_connectors::code_hosts::branch_copy::{CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::credentials::sign_in::SignIn;
use althar_connectors::credentials::{AdapterOptions, Credential};
use althar_connectors::errors::Reason;
use althar_connectors::http::{
    ETAG_TEXT_KEPT, ETAGS_KEPT, Fetch, Headers, Http, NoReply, PAGES_FOLLOWED, Page, Redirects,
    Request, Response, paged, without_trailing_slashes,
};
use althar_connectors::model::Product;
use althar_connectors::secret::Secret;
use althar_kit::clock::{SharedClock, SteppedClock};
use bytes::Bytes;
use futures_util::future::BoxFuture;
use futures_util::{StreamExt as _, stream};
use serde_json::Value;

const TOKEN: &str = "made-up-for-a-test";

type Answer = Box<dyn Fn(&Request) -> Option<Response> + Send + Sync>;

/// A service that answers by what it is asked, or never where that is none, and keeps what was asked.
pub struct Service {
    answer: Answer,
    asked: Mutex<Vec<Request>>,
}

impl Service {
    pub fn new(answer: impl Fn(&Request) -> Option<Response> + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            answer: Box::new(answer),
            asked: Mutex::default(),
        })
    }

    pub fn asked(&self) -> Vec<Request> {
        self.asked.lock().expect("what was asked").clone()
    }
}

impl Fetch for Service {
    fn fetch(&self, request: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        self.asked
            .lock()
            .expect("what was asked")
            .push(request.clone());
        let answer = (self.answer)(&request);
        Box::pin(async move {
            match answer {
                Some(answer) => Ok(answer),
                None => std::future::pending().await,
            }
        })
    }
}

struct NoMerge;

impl MergeInCopy for NoMerge {
    fn merge(&self, _: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        Box::pin(std::future::ready(CopyMerged::Current))
    }
}

pub fn options(service: &Arc<Service>, clock: SharedClock) -> AdapterOptions {
    AdapterOptions {
        fetch: Arc::clone(service) as Arc<dyn Fetch>,
        api_url: "https://api.test".to_owned(),
        web_url: "https://test".to_owned(),
        credentials: Arc::new(Credential::Bearer {
            token: Secret::new(TOKEN),
        }),
        clock,
        merge: Arc::new(NoMerge),
    }
}

fn http(service: &Arc<Service>) -> Http {
    let clock = SteppedClock::new().shared();
    Http::new(Product::GitHub, &options(service, clock))
}

pub fn json(text: impl Into<Bytes>, headers: &[(&str, &str)]) -> Response {
    Response::whole(200, headers.iter().copied().collect(), text)
}

#[tokio::test]
async fn an_answer_that_never_comes_or_never_ends_is_given_half_a_minute() {
    let service = Service::new(|request| {
        request.url.ends_with("/drips").then(|| Response {
            status: 200,
            headers: Headers::new(),
            body: stream::iter([Ok(Bytes::from_static(b"{"))])
                .chain(stream::pending())
                .boxed(),
        })
    });
    for url in ["https://api.test/never", "https://api.test/drips"] {
        let clock = SteppedClock::new();
        let http = Http::new(Product::GitHub, &options(&service, clock.shared()));
        let mut call = std::pin::pin!(http.get::<Value>(url));
        tokio::select! {
            biased;
            _ = &mut call => panic!("answered early"),
            () = clock.advance(Duration::from_millis(29_999)) => {}
        }
        let (failed, ()) = tokio::join!(call, clock.advance(Duration::from_millis(1)));
        let failed = failed.expect_err("too late");
        assert_eq!(failed.reason, Reason::Unreachable);
        assert_eq!(failed.message, "The service did not answer in time");
    }
}

#[tokio::test]
async fn an_answer_past_its_size_is_stopped_and_a_write_with_one_is_uncertain() {
    let endless = |_: &Request| {
        let piece = Bytes::from(vec![b'1'; 1024 * 1024]);
        Some(Response {
            status: 200,
            headers: Headers::new(),
            body: stream::repeat_with(move || Ok(piece.clone())).boxed(),
        })
    };
    let service = Service::new(endless);
    let http = http(&service);
    let failed = http
        .bytes("https://api.test/file", 4)
        .await
        .expect_err("too big");
    assert_eq!(
        (failed.reason, failed.size_limit),
        (Reason::Rejected, Some(4))
    );
    assert!(failed.message.contains("size cap"), "{}", failed.message);
    let read = http.get::<Value>("https://api.test/json").await;
    assert_eq!(
        read.expect_err("too big").size_limit,
        Some(16 * 1024 * 1024)
    );
    let read = http.request("GET", "https://api.test/any", None).await;
    let read = read.expect_err("too big");
    assert_eq!(
        (read.reason, read.size_limit),
        (Reason::Rejected, Some(4 * 1024 * 1024))
    );
    for write in [
        http.request("POST", "https://api.test/any", Some(&Value::Null))
            .await
            .err(),
        http.upload::<Value>("https://api.test/up", b"a picture", "image/png")
            .await
            .err(),
    ] {
        let write = write.expect("too big");
        assert_eq!(write.reason, Reason::InvalidResponse);
        assert!(write.message.contains("its outcome is uncertain"));
    }
}

#[tokio::test]
async fn binary_answers_stay_as_they_are() {
    let service = Service::new(|_| Some(json(vec![0, 255, 80], &[])));
    let read = http(&service).bytes("https://api.test/file", 4).await;
    assert_eq!(read, Ok(vec![0, 255, 80]));
}

/// How many of these addresses are asked for with an ETag.
async fn known(http: &Http, service: &Service, urls: &[String]) -> usize {
    let before = service.asked().len();
    for url in urls {
        http.cached::<Value>(url).await.expect("an answer");
    }
    let asked = service.asked().split_off(before);
    asked
        .iter()
        .filter(|request| request.headers.has("if-none-match"))
        .count()
}

#[tokio::test]
async fn the_answers_asked_for_most_lately_are_kept() {
    let service = Service::new(|request| {
        let known = request.headers.has("if-none-match");
        Some(if known {
            Response::whole(304, Headers::new(), "")
        } else {
            json("1", &[("etag", "\"v1\"")])
        })
    });
    let http = http(&service);
    let urls: Vec<String> = (0..=ETAGS_KEPT)
        .map(|at| format!("https://api.test/{at}"))
        .collect();
    let (first, rest) = urls.split_at(1);
    assert_eq!(known(&http, &service, &urls[..ETAGS_KEPT]).await, 0);
    // Asked for again, the first is the latest; one more puts out the second.
    assert_eq!(known(&http, &service, first).await, 1);
    assert_eq!(known(&http, &service, &urls[ETAGS_KEPT..]).await, 0);
    assert_eq!(known(&http, &service, first).await, 1);
    assert_eq!(known(&http, &service, &rest[..1]).await, 0);
}

#[tokio::test]
async fn no_more_of_the_answers_text_is_kept_than_its_bound() {
    let service = Service::new(|request| {
        if request.headers.has("if-none-match") {
            return Some(Response::whole(304, Headers::new(), ""));
        }
        let size = if request.url.ends_with("/whole") {
            ETAG_TEXT_KEPT + 1
        } else {
            ETAG_TEXT_KEPT * 2 / 5
        };
        let text = format!("\"{}\"", "x".repeat(size - 2));
        Some(json(text, &[("etag", "\"v1\"")]))
    });
    let http = http(&service);
    let url = |name: &str| vec![format!("https://api.test/{name}")];
    assert_eq!(
        known(&http, &service, &[url("a"), url("b"), url("c")].concat()).await,
        0
    );
    assert_eq!(
        known(&http, &service, &[url("b"), url("c")].concat()).await,
        2
    );
    assert_eq!(known(&http, &service, &url("a")).await, 0);
    assert_eq!(known(&http, &service, &url("whole")).await, 0);
    assert_eq!(known(&http, &service, &url("whole")).await, 0);
}

#[tokio::test]
async fn pages_are_followed_to_a_bound() {
    for (last, read) in [
        (PAGES_FOLLOWED, PAGES_FOLLOWED),
        (PAGES_FOLLOWED + 1, PAGES_FOLLOWED),
    ] {
        let page = |at: usize| async move {
            Ok(Page {
                items: vec![at],
                next: (at < last).then_some(at + 1),
            })
        };
        let all: Result<_, althar_connectors::errors::ConnectorFailed> = paged(1, page).await;
        assert_eq!(all.expect("the pages").len(), read);
    }
}

#[test]
fn an_address_is_trimmed_however_long_its_slashes_run() {
    let inside = format!("https://host.test/{}x", "/".repeat(100_000));
    assert_eq!(without_trailing_slashes(&inside), inside);
    let ended = format!("{inside}{}", "/".repeat(100_000));
    assert_eq!(without_trailing_slashes(&ended), inside);
}

#[tokio::test]
async fn what_signs_a_request_in_is_in_nothing_it_says() {
    // The worst a service can do: say back all it was sent.
    let service = Service::new(|request| {
        let sent = request.authorization.as_ref().expect("signed in").told();
        assert!(sent.contains(TOKEN));
        Some(Response::whole(
            200,
            Headers::from_iter([("x-back", sent)]),
            "not JSON",
        ))
    });
    let options = options(&service, SteppedClock::new().shared());
    let credential = Credential::App {
        key: Secret::new(TOKEN),
        token: Secret::new(TOKEN),
    };
    let http = Http::new(Product::Trello, &options);
    let failed = http
        .get::<Value>("https://api.test/x")
        .await
        .expect_err("not JSON");
    let answered = http.headers("https://api.test/x").await.expect("headers");
    let said = format!(
        "{credential:?} {failed:?} {failed} {answered:?} {:?}",
        service.asked()
    );
    assert!(!said.contains(TOKEN), "{said}");
}

#[tokio::test]
async fn a_sign_in_that_cant_be_read_says_nothing_of_what_it_holds() {
    let answers = [
        // An answer of another shape, a failing server's, and a page of a proxy's: each with what must stay in it.
        (
            200,
            format!("{{\"access_token\":\"{TOKEN}\",\"expires_in\":\"soon\"}}"),
            Reason::InvalidResponse,
        ),
        (500, format!("access_token={TOKEN}"), Reason::Unreachable),
        (401, format!("refused code {TOKEN}"), Reason::Unauthorized),
    ];
    for (status, body, reason) in answers {
        let service =
            Service::new(move |_| Some(Response::whole(status, Headers::new(), body.clone())));
        let sign_in = SignIn {
            product: Product::GitHub,
            fetch: Arc::clone(&service) as Arc<dyn Fetch>,
            clock: SteppedClock::new().shared(),
            client_id: "app".to_owned(),
        };
        let spent = Secret::new(TOKEN);
        let failed = sign_in.refresh_token("https://test/token", &spent).await;
        let failed = failed.expect_err("no token to read");
        assert_eq!((failed.reason, failed.status), (reason, Some(status)));
        assert!(!format!("{failed:?} {failed} {:?}", service.asked()).contains(TOKEN));
        // Its form carries the refresh token: a redirect of it is no place to send that.
        assert!(
            service
                .asked()
                .iter()
                .all(|asked| asked.redirects == Redirects::Manual)
        );
    }
}
