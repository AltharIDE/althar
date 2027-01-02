//! What the person can connect to from this computer, given to the service of it (packages/runtime/src/runtime.ts;
//! `signInsOf`, packages/runtime/src/store/instance/config.ts): every product there is an adapter for, over the network the
//! agents have, with Althar's own apps at the services, and gh's and glab's sign-ins here. Under test, a fake code host
//! stands in for them ([`crate::testing::connectors`]), or a fake of each ([`crate::testing::demo`]).

use std::ffi::OsString;
use std::sync::Arc;

use althar_agents::system::Variables;
use althar_connectors::code_hosts::branch_copy_git::GitCopies;
use althar_connectors::model::Product;
use althar_connectors::products::{available, takes_a_code};
use althar_git::Git;
use althar_kit::background::{AfterOpen, Background, Scope};
use althar_kit::machine::spawner::Spawner;
use althar_record::Ledger;
use althar_rt_place::connections::{Apps, ClisHere, Connections, Connectors, Parts};
use althar_rt_place::secrets::Secrets;
use althar_rt_read::Reading;
use althar_rt_store::{Instance, Reads};
use althar_web::Web;

#[cfg(feature = "testing")]
use althar_connectors::products::hosted_of;
#[cfg(feature = "testing")]
use althar_rt_place::host_places::STOOD_IN;

#[cfg(feature = "testing")]
use crate::testing::{connectors::FakeCodeHost, demo::Demo};

/// What the app's environment says of the services.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionsGiven {
    /// Althar's own apps there, whose ids are no secret: a developer's, else those this build has.
    pub apps: Apps,
    /// The harness's code host, in place of every service.
    #[cfg(feature = "testing")]
    pub fake: Option<FakeCodeHost>,
    /// Every service, each a fake, on a demo profile.
    #[cfg(feature = "testing")]
    pub demo: bool,
}

/// What the person's connections share with the agents, so there is one keychain and one pool of connections.
pub struct Outside {
    pub secrets: Arc<dyn Secrets>,
    pub web: Web,
    pub spawner: Arc<dyn Spawner>,
    /// What gh and glab are started with.
    pub env: Variables,
}

/// What of the runtime they stand on.
pub struct Ground {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub git: Git,
    pub after_open: AfterOpen,
}

impl ConnectionsGiven {
    /// Reads it, through `variable`.
    pub fn read(variable: impl Fn(&str) -> Option<OsString>) -> Self {
        let text = |name: &str| variable(name).and_then(|value| value.into_string().ok());
        let given = |name: &str, built: Option<&str>| {
            let set = text(name).filter(|value| !value.is_empty());
            set.or(built.filter(|id| !id.is_empty()).map(str::to_owned))
        };
        let client_ids = [
            (
                Product::GitHub,
                given(
                    "ALTHAR_GITHUB_CLIENT_ID",
                    option_env!("ALTHAR_GITHUB_CLIENT_ID"),
                ),
            ),
            (
                Product::GitLab,
                given(
                    "ALTHAR_GITLAB_CLIENT_ID",
                    option_env!("ALTHAR_GITLAB_CLIENT_ID"),
                ),
            ),
            (
                Product::Linear,
                given(
                    "ALTHAR_LINEAR_CLIENT_ID",
                    option_env!("ALTHAR_LINEAR_CLIENT_ID"),
                ),
            ),
            (
                Product::Trello,
                given(
                    "ALTHAR_TRELLO_CLIENT_ID",
                    option_env!("ALTHAR_TRELLO_CLIENT_ID"),
                ),
            ),
        ];
        // A sign-in that comes back to this computer's loopback address is nobody's where their browser is on another
        // (`deviceSignInsOnly`): a workspace's host says so.
        let comes_back = text("ALTHAR_LOOPBACK_SIGN_IN").is_none_or(|on| on != "0");
        let known = client_ids.into_iter();
        Self {
            apps: Apps {
                client_ids: known
                    .filter(|(product, _)| comes_back || takes_a_code(*product))
                    .filter_map(|(product, id)| Some((product, id?)))
                    .collect(),
                github: given("ALTHAR_GITHUB_APP", option_env!("ALTHAR_GITHUB_APP")),
            },
            #[cfg(feature = "testing")]
            fake: FakeCodeHost::read(&text),
            #[cfg(feature = "testing")]
            demo: Demo::is_asked(&text),
        }
    }

    /// The services with a sign-in in the browser that this Althar has no app of its own at, so each takes a pasted token.
    pub fn without_apps(&self) -> impl Iterator<Item = Product> {
        let signs_in = available().filter(|info| info.browser.is_some());
        let missing = signs_in.filter(|info| !self.apps.client_ids.contains_key(&info.product));
        missing.map(|info| info.product)
    }

    /// The person's connections, over what there is to connect to.
    pub async fn begin(
        &self,
        ground: Ground,
        outside: Outside,
        background: &Background,
        scope: &Scope,
    ) -> Connections {
        let connectors = Arc::new(self.connectors(&outside, background));
        let begun = Connections::begin(Parts {
            ledger: ground.ledger,
            reads: ground.reads,
            instance: Arc::new(ground.instance),
            secrets: outside.secrets,
            connectors,
            git: ground.git,
            background: background.clone(),
            scope: Arc::new(scope.child()),
            after_open: ground.after_open,
        });
        begun.await
    }

    /// Has the reads know which connections take pictures: the harness's code host has an address of its own.
    pub fn picture(&self, reading: &mut Reading) {
        #[cfg(feature = "testing")]
        if let Some(fake) = &self.fake {
            reading.takes_pictures = fake.takes_pictures();
        }
        #[cfg(not(feature = "testing"))]
        let _ = reading;
    }

    /// Every service, or the harness's code host.
    fn connectors(&self, outside: &Outside, background: &Background) -> Connectors {
        #[cfg(feature = "testing")]
        if self.demo {
            return Demo::new().connectors(&self.apps);
        }
        #[cfg(feature = "testing")]
        if let Some(fake) = &self.fake {
            let stood_in = fake.connectors(&outside.web);
            // Its host is where it says, wherever a remote is read without asking it.
            let hosts = hosted_of(stood_in.products.iter().map(|one| &one.info));
            let _ = STOOD_IN.set(hosts);
            return stood_in;
        }
        let clock = background.clock().clone();
        let clis = ClisHere::new(outside.spawner.clone(), outside.env.clone(), clock.clone());
        let env = outside.env.iter();
        let env = env.map(|(name, value)| (name.into(), value.into()));
        let merge = Arc::new(GitCopies::new(outside.spawner.clone(), clock, env));
        let web = Arc::new(outside.web.clone());
        Connectors::live(self.apps.clone(), web, Arc::new(clis), merge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_althars_own_apps() {
        let read = ConnectionsGiven::read(|name| match name {
            "ALTHAR_LINEAR_CLIENT_ID" => Some("a-developer's".into()),
            "ALTHAR_GITHUB_APP" => Some("althar-dev".into()),
            _ => None,
        });
        let linear = read.apps.client_ids.get(&Product::Linear);
        assert_eq!(linear.map(String::as_str), Some("a-developer's"));
        assert_eq!(read.apps.github.as_deref(), Some("althar-dev"));
        assert!(
            !read
                .without_apps()
                .any(|product| product == Product::Linear)
        );
    }

    #[test]
    fn a_host_whose_person_is_elsewhere_takes_only_the_sign_ins_by_a_code() {
        let products = |loopback: Option<&str>| {
            let read = ConnectionsGiven::read(|name| {
                let id = name.ends_with("_CLIENT_ID").then(|| "made-up".into());
                id.or_else(|| {
                    loopback
                        .filter(|_| name == "ALTHAR_LOOPBACK_SIGN_IN")
                        .map(Into::into)
                })
            });
            let mut products: Vec<Product> = read.apps.client_ids.into_keys().collect();
            products.sort_by_key(|product| product.as_str());
            products
        };
        let codes = [Product::GitHub, Product::GitLab];
        let all = [codes[0], codes[1], Product::Linear, Product::Trello];
        assert_eq!(products(Some("0")), codes);
        assert_eq!(products(None), all);
    }
}
