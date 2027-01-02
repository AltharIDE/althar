//! The runtime within another program, which has no app beside it: `althar` on the command line, for a task of its own
//! (`startLocal`, apps/cli/src/local/local.ts). It has no keychain, no window for screenshots and no picker: the program
//! gives the folder the person named, and is served the API over a stream as any client is.

use std::sync::Arc;

use althar_kit::background::{AfterOpen, Background, Scope};
use althar_protocol::frames::{Frames, FramesOut};
use althar_protocol::pipe::Role;
use althar_rt_place::projects::grants::GrantKind;
use althar_rt_place::secrets::{Sealed, Sealer, SecretsUnavailable};
use althar_rt_store::ReadError;
use althar_web::Secret;
use futures_util::future::BoxFuture;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::environment::Environment;
use crate::ground::Ground;
use crate::runtime::{App, Runtime, StartError, UnderWay};

/// The command line has no key to seal a secret by, so it keeps none: what the person connected in the app stays the app's.
struct NoKeychain;

impl NoKeychain {
    fn refused<T>() -> Result<T, SecretsUnavailable> {
        Err(SecretsUnavailable {
            reason: "Althar keeps sign-ins in the app; it can open them, and this can’t."
                .to_owned(),
            keyring: true,
            unreadable: false,
        })
    }
}

impl Sealer for NoKeychain {
    fn seal(&self, _: Secret) -> BoxFuture<'_, Result<String, SecretsUnavailable>> {
        Box::pin(async { Self::refused() })
    }

    fn open(&self, _: String) -> BoxFuture<'_, Result<Secret, SecretsUnavailable>> {
        Box::pin(async { Self::refused() })
    }
}

/// A runtime in this process, until it is stopped.
pub struct Within {
    runtime: Arc<Runtime>,
    background: Background,
    scope: Scope,
    /// Where it is served, closed before anything else is.
    clients: Scope,
}

impl Within {
    /// Starts it, or none where `until` is over first: what had begun is then put away.
    pub async fn start(
        environment: &Environment,
        ground: Ground,
        until: impl Future<Output = ()>,
    ) -> Result<Option<Self>, StartError> {
        let background = Background::new(ground.clock.clone());
        let (scope, under_way) = (Scope::new(), UnderWay::default());
        let secrets = environment.profile.join("secrets");
        let app = App {
            secrets: Arc::new(Sealed::new(
                secrets,
                Arc::new(NoKeychain),
                ground.clock.clone(),
            )),
            stderr: None,
            permit: None,
            draws: None,
            agents: None,
        };
        let started = {
            let asks = (app, &under_way);
            let immediate = AfterOpen::immediate();
            let starting =
                Runtime::start(environment, ground, asks, immediate, &background, &scope);
            tokio::select! {
                biased;
                () = until => None,
                started = Box::pin(starting) => Some(started?),
            }
        };
        let Some(runtime) = started else {
            under_way.quit().await;
            scope.close().await;
            under_way.stop().await;
            return Ok(None);
        };
        Ok(Some(Self {
            runtime: Arc::new(runtime),
            background,
            clients: scope.child(),
            scope,
        }))
    }

    /// A folder the person named, allowed: its grant, which the client opens it by.
    pub async fn allow_folder(&self, path: &str) -> Result<String, ReadError> {
        let grants = &self.runtime.services().folders.grants;
        grants.allow(path, GrantKind::Chosen).await
    }

    /// Serves the command line's own task over a stream, until it closes, or this stops.
    pub fn serve<S>(&self, stream: S)
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (reads, writes) = tokio::io::split(stream);
        let person = self.runtime.person(Role::Window);
        let (incoming, outgoing) = (Frames(reads), FramesOut(writes));
        let served = self.runtime.serve_command_line(person, incoming, outgoing);
        self.background
            .run("Within.serve", &self.clients, move |_| async move {
                served.await;
            });
    }

    /// Stops its agents, whose turns end and are recorded, and lets go of the profile.
    pub async fn stop(self) {
        self.clients.close().await;
        self.runtime.quit().await;
        self.scope.close().await;
        self.runtime.stop().await;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::agents::AgentsGiven;

    /// What goes on as the sessions stop: what they run on, and what has nothing to do with them. Work that hears or reads how
    /// sessions stand runs in the runtime's `above`, never here: it would take their stop, as the app quits, for an end of theirs,
    /// and act on it.
    const GOES_ON: [&str; 14] = [
        // Theirs, beside what they name so (`Sessions.`).
        "Reserve.take",
        "the agents' tools",
        // The agents' programs, sign-ins, models and plans, whoever runs.
        "AgentCatalog.outgrown",
        "AgentCatalog.workerPrograms",
        "ModelFacts.fetch",
        "Models.signedIn",
        "PlanUsage.read",
        "SetupHealth.ask",
        // What followed from an end done a week ago, swept.
        "FollowUps.sweep",
        // The store's search, and the person: their account, their devices, and whether they are there.
        "CloudAccount.refresh",
        "Finder.index",
        "Phones.certificate",
        "Presence.lapse",
        "Relay.account",
    ];

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_that_stands_on_the_sessions_is_left_as_they_stop() {
        let root = tempfile::tempdir().unwrap();
        let at = |name: &str| root.path().join(name);
        // No agent of this computer's is found, and none of its settings read.
        let none = |name: &str| (name == "ALTHAR_AGENT_HOME").then(|| at("home").into_os_string());
        let (agents, proxies) = (AgentsGiven::read(none), althar_web::Proxies::none());
        let environment =
            Environment::of_command_line(at("profile"), at("worktrees"), agents, proxies, |_| None);
        let ground = Ground::computer();
        ground.connectivity.set(false);
        let within = Within::start(&environment, ground, std::future::pending());
        let within = Box::pin(within).await.unwrap().unwrap();
        let names = || -> BTreeSet<String> {
            let running = within.background.running();
            running.into_iter().map(|work| work.name).collect()
        };
        let all = names();
        let _over = within.runtime.stands_down().await;
        let left = names();
        assert!(all.len() > left.len());
        let known: BTreeSet<String> = GOES_ON.map(str::to_owned).into();
        let new: Vec<&String> = left
            .difference(&known)
            .filter(|name| !name.starts_with("Sessions."))
            .collect();
        assert!(
            new.is_empty(),
            "Work that goes on as the sessions stop, and isn't said to: {new:#?}"
        );
        within.stop().await;
    }
}
