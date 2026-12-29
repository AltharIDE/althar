//! The code hosts and trackers the runtime connects to (`Connectors`, packages/runtime/src/store/instance/config.ts): each
//! product it has an adapter for, how it calls their APIs, the public ids of Althar's own apps registered with them, and how
//! a command-line tool's sign-in is read. A test puts fakes here.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::system::Variables;
use althar_connectors::checks::access::{AccessInput, AccessReport};
use althar_connectors::code_hosts::branch_copy::MergeInCopy;
use althar_connectors::credentials::AdapterOptions;
use althar_connectors::http::Fetch;
use althar_connectors::model::{Product, Service};
use althar_connectors::products::{Adapter, ProductInfo, available};
use althar_kit::clock::SharedClock;
use althar_kit::js::patterns;
use althar_kit::machine::spawner::{Command, Spawner};
use althar_web::Secret;
use futures_util::future::BoxFuture;

/// Makes a product's adapter.
pub type Makes = Arc<dyn Fn(AdapterOptions) -> Adapter + Send + Sync>;

/// Asks a product what a connection to it can do.
pub type Checks = Arc<dyn Fn(AccessInput) -> BoxFuture<'static, AccessReport> + Send + Sync>;

/// A product a person can connect: what Althar knows of it, and what stands behind it, which a test's is its own.
#[derive(Clone)]
pub struct Offered {
    /// What is known of it.
    pub info: ProductInfo,
    /// Its adapter; none for one not built yet.
    pub make: Option<Makes>,
    /// Its check; none where nothing is asked beyond who it signs in as.
    pub access: Option<Checks>,
}

impl From<&ProductInfo> for Offered {
    fn from(info: &ProductInfo) -> Self {
        let access = info.access.map(|access| {
            Arc::new(move |input: AccessInput| {
                Box::pin(async move { access(&input).await }) as BoxFuture<'static, AccessReport>
            }) as Checks
        });
        Self {
            info: *info,
            make: info.make.map(|make| Arc::new(make) as Makes),
            access,
        }
    }
}

/// The port a browser sign-in comes back to, which Althar's apps are registered with.
const CALLBACK_PORT: u16 = 47821;

/// The code hosts and trackers, and the way to them.
#[derive(Clone)]
pub struct Connectors {
    /// Each product, in the order they are shown.
    pub products: Vec<Offered>,
    /// The way to the network.
    pub fetch: Arc<dyn Fetch>,
    /// The public ids of Althar's own apps: a product without one takes a pasted token.
    pub client_ids: HashMap<Product, String>,
    /// The loopback port a browser sign-in comes back to; 0 for any that is free.
    pub callback_port: u16,
    /// Althar's GitHub App, by its slug, for where it is installed.
    pub app_slug: Option<String>,
    /// How a command-line tool's sign-in is read.
    pub clis: Arc<dyn CliTokens>,
    /// How a branch is brought up to date in a copy, where the host has no call for it.
    pub merge: Arc<dyn MergeInCopy>,
}

impl Connectors {
    /// The products with adapters, over the network, with these of Althar's own apps.
    pub fn live(
        apps: Apps,
        fetch: Arc<dyn Fetch>,
        clis: Arc<dyn CliTokens>,
        merge: Arc<dyn MergeInCopy>,
    ) -> Self {
        Self {
            products: available().map(Offered::from).collect(),
            fetch,
            client_ids: apps.client_ids,
            callback_port: CALLBACK_PORT,
            app_slug: apps.github,
            clis,
            merge,
        }
    }

    /// One of the products.
    pub fn of(&self, product: Product) -> Option<&Offered> {
        self.products.iter().find(|one| one.info.product == product)
    }

    /// Those of a service.
    pub(super) fn of_service(&self, service: Service) -> impl Iterator<Item = &Offered> {
        (self.products.iter()).filter(move |one| one.info.service == service)
    }

    /// Whether a product is signed in to in the browser here: it has such a sign-in, and Althar's app is registered with it.
    pub fn browser_sign_in(&self, info: &ProductInfo) -> bool {
        info.browser.is_some() && self.client_ids.contains_key(&info.product)
    }
}

/// Althar's own apps at the services, by their public ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apps {
    /// Each product's.
    pub client_ids: HashMap<Product, String>,
    /// Its GitHub App's slug.
    pub github: Option<String>,
}

/// A command-line tool for a code host, whose sign-in on this device Althar can take a copy of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliTool {
    /// GitHub's.
    Gh,
    /// GitLab's.
    Glab,
}

impl CliTool {
    /// Its command.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gh => "gh",
            Self::Glab => "glab",
        }
    }

    /// The one of a command's name.
    pub fn from_text(text: &str) -> Option<Self> {
        [Self::Gh, Self::Glab]
            .into_iter()
            .find(|tool| tool.as_str() == text)
    }
}

impl fmt::Display for CliTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A command-line tool that didn't get to say whether it is signed in: timed out, or never started.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{tool} didn’t answer ({why})")]
pub struct CliUnanswered {
    /// The tool.
    pub tool: CliTool,
    /// What ended it.
    pub why: String,
}

/// How a command-line tool's sign-in is read.
pub trait CliTokens: Send + Sync {
    /// The token a tool is signed in to a host with, or none where it isn't there or says it isn't signed in.
    fn token<'a>(
        &'a self,
        tool: CliTool,
        host: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>>;
}

/// The tools on this device, asked the way each hands its token out (from its config or the keychain it keeps it in). Only
/// the runtime reads one; it goes to Althar's own keychain and never to an agent.
pub struct ClisHere {
    spawner: Arc<dyn Spawner>,
    env: Variables,
    clock: SharedClock,
    within: Duration,
}

/// How long a tool has to answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

patterns! {
    /// What a tool's token looks like, and nothing else it may print.
    TOKEN = new(r"^\S{20,400}$");
}

impl ClisHere {
    /// Those found through this environment.
    pub fn new(spawner: Arc<dyn Spawner>, env: Variables, clock: SharedClock) -> Self {
        Self {
            spawner,
            env,
            clock,
            within: ANSWERS_WITHIN,
        }
    }

    fn command(&self, tool: CliTool, host: &str) -> Command {
        let args: &[&str] = match tool {
            CliTool::Gh => &["auth", "token", "--hostname", host],
            CliTool::Glab => &["config", "get", "token", "--host", host],
        };
        // An app opened from the Finder has a short PATH: where Homebrew puts the tools is looked in too.
        let between = if cfg!(windows) { ";" } else { ":" };
        let own = self.env.said("PATH").into_iter();
        let path: Vec<&str> = own.chain(["/opt/homebrew/bin", "/usr/local/bin"]).collect();
        let mut env = self.env.clone();
        env.set("PATH", path.join(between));
        env.set("GH_PROMPT_DISABLED", "1");
        env.set("NO_COLOR", "1");
        let env = env.iter().map(|(name, value)| (name.into(), value.into()));
        Command {
            env: env.collect(),
            first: true,
            ..Command::new(tool.as_str()).args(args)
        }
    }

    async fn asked(&self, tool: CliTool, host: &str) -> Result<Option<Secret>, CliUnanswered> {
        let started = self.spawner.start(self.command(tool, host));
        let stopper = started.stopper();
        let unanswered = |why: String| CliUnanswered { tool, why };
        let ended = tokio::select! {
            biased;
            ended = started.ended() => ended,
            () = self.clock.sleep(self.within) => {
                stopper.stop();
                return Err(unanswered("SIGTERM".to_owned()));
            }
        };
        if let Some(error) = ended.error {
            // Not installed, it has no sign-in to give.
            return match error.code.as_deref() {
                Some("ENOENT") => Ok(None),
                code => Err(unanswered(code.unwrap_or("no reason given").to_owned())),
            };
        }
        match (ended.over, ended.code, ended.signal) {
            (false, Some(0), _) => {
                let token = althar_kit::js::trim(&ended.stdout);
                Ok(TOKEN.test(token).then(|| Secret::new(token)))
            }
            // It ran and said no.
            (false, Some(_), _) => Ok(None),
            (_, _, signal) => Err(unanswered(
                signal.unwrap_or_else(|| "no reason given".to_owned()),
            )),
        }
    }
}

impl CliTokens for ClisHere {
    fn token<'a>(
        &'a self,
        tool: CliTool,
        host: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>> {
        Box::pin(self.asked(tool, host))
    }
}
