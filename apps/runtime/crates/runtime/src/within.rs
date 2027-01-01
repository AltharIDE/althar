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
