//! The harness's code host, in place of every service (apps/desktop/src/runtime/fakeConnectors.ts): GitHub, answered by the
//! connectors' fake service in the runtime's own process, on an instance at <https://github.test>, which no network reaches.
//! Its one repository is kestrel/api, with one issue. A pasted token connects it, and so does gh's sign-in, which is signed
//! in to it. What other people do on it as a scenario goes is what the file `ALTHAR_FAKE_HOST_ACTS` names says; where
//! `ALTHAR_FAKE_NO_PICTURES` is set, it takes none in its conversations; a push to it goes to `ALTHAR_FAKE_REMOTE`. What
//! the desktop's end-to-end tests set of it besides isn't read here yet.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use althar_connectors::checks::access::AccessInput;
use althar_connectors::code_hosts::branch_copy::{CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::http::{Fetch, NoReply, Request, Response};
use althar_connectors::model::Product;
use althar_connectors::products::{Hosted, ProductInfo, info_of};
use althar_connectors::testing::{FakeIssue, FakeService, FakeServiceOptions, HostActs, WaitsFor};
use althar_kit::clock::{Clock as _, SystemClock};
use althar_rt_place::connections::{
    Apps, Checks, CliTokens, CliTool, CliUnanswered, Connectors, Makes, Offered,
};
use althar_rt_read::TakesPictures;
use althar_web::Secret;
use futures_util::future::BoxFuture;

/// How soon a call held is looked at again.
const HELD: Duration = Duration::from_millis(20);

/// Where it is.
const HOST: &str = "https://github.test";
/// Its API's root.
const API: &str = "https://github.test/api/v3";

/// The harness's code host, where its environment asks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeCodeHost {
    /// The file that says what other people do on it, where a test says.
    acts: Option<PathBuf>,
    /// Where a push to its repository goes, where a test says.
    remote: Option<String>,
    /// It takes pictures in its conversations, as GitHub's own does.
    pictures: bool,
}

impl FakeCodeHost {
    /// It, where the harness starts the runtime with fakes, or with it alone.
    pub fn read(text: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let is = |name: &str, value: &str| text(name).as_deref() == Some(value);
        let asked = is("ALTHAR_FAKE_AGENTS", "1") || is("ALTHAR_FAKE_CONNECTORS", "github");
        asked.then(|| Self {
            acts: text("ALTHAR_FAKE_HOST_ACTS").map(PathBuf::from),
            remote: text("ALTHAR_FAKE_REMOTE_API").or_else(|| text("ALTHAR_FAKE_REMOTE")),
            pictures: text("ALTHAR_FAKE_NO_PICTURES").is_none(),
        })
    }

    /// Whether its connection takes pictures, for the reads.
    pub fn takes_pictures(&self) -> TakesPictures {
        match self.pictures {
            true => |_, _, _| true,
            false => |_, _, _| false,
        }
    }

    /// It alone, as what there is to connect to.
    pub fn connectors(&self) -> Connectors {
        let itself: Arc<OnceLock<Weak<FakeService>>> = Arc::default();
        let waits_for = self.acts.clone().map(|path| {
            let (acts, itself) = (Arc::new(HostActs::from(path)), itself.clone());
            let waits: WaitsFor = Arc::new(move |method| {
                let host = itself.get().and_then(Weak::upgrade);
                if let Some(host) = &host {
                    acts.take(host);
                }
                let (acts, method) = (acts.clone(), method.to_owned());
                // Held, as by a slow host: what is done on it meanwhile is read again until it lets go.
                Box::pin(async move {
                    while let Some(host) = host.as_ref().filter(|host| host.is_held(&method)) {
                        SystemClock.sleep(HELD).await;
                        acts.take(host);
                    }
                })
            });
            waits
        });
        let remote = self.remote.clone().unwrap_or_default();
        let github = Arc::new(FakeService::new(FakeServiceOptions {
            push_url: Some(Arc::new(move |_| remote.clone())),
            web_url: Some(HOST.to_owned()),
            waits_for,
            pictures: Some(self.pictures),
            ..FakeServiceOptions::of(Product::GitHub)
        }));
        let _ = itself.set(Arc::downgrade(&github));
        github.add_repository(&["kestrel", "api"]);
        github.add_issue(FakeIssue {
            body: "It should retry.".to_owned(),
            ..FakeIssue::new("kestrel/api#12", "Checkout gives up after one try")
        });
        let made = github.clone();
        let make: Makes = Arc::new(move |_| made.adapter());
        let access: Checks = Arc::new(move |input: AccessInput| {
            let github = github.clone();
            Box::pin(async move { github.access(&input).await })
        });
        let hosted = Hosted {
            web_url: HOST,
            api_url: API,
        };
        let only = Offered {
            info: ProductInfo {
                hosted: Some(hosted),
                ..*info_of(Product::GitHub)
            },
            make: Some(make),
            access: Some(access),
        };
        Connectors {
            products: vec![only],
            callback_port: 0,
            ..Connectors::live(
                Apps::default(),
                Arc::new(NoNetwork),
                Arc::new(FakeGh),
                Arc::new(NoCopies),
            )
        }
    }
}

struct NoNetwork;

impl Fetch for NoNetwork {
    fn fetch(&self, _: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        Box::pin(async { Err(NoReply("Error: The end-to-end tests reach no network")) })
    }
}

/// gh, signed in to the fake GitHub alone.
struct FakeGh;

impl CliTokens for FakeGh {
    fn token<'a>(
        &'a self,
        tool: CliTool,
        host: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>> {
        let its = tool == CliTool::Gh && host == "github.test";
        Box::pin(async move { Ok(its.then(|| Secret::new("made-up-for-a-test"))) })
    }
}

struct NoCopies;

impl MergeInCopy for NoCopies {
    fn merge(&self, _: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        let words = "The end-to-end tests merge in no copy".to_owned();
        Box::pin(async { CopyMerged::Refused(words) })
    }
}
