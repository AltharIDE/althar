//! The layers below, made into one service over an open profile (docs/plans/native/runtime.md, 1.4), as `startHost` makes
//! the TypeScript's: read only, for now. It opens the store as any launch does, so it holds the profile against another
//! runtime, says what stopped it, and brings an earlier store up to date; from then on it writes nothing.

use std::path::PathBuf;
use std::sync::Arc;

use althar_kit::background::AfterOpen;
use althar_kit::clock::SystemClock;
use althar_protocol::frames::{Incoming, Outgoing};
use althar_protocol::pipe::Role;
use althar_protocol::{Behind, Connection, Ended, Workspace, serve_frames};
use althar_record::{OpenError, Options, Store};
use althar_rt_api::{Api, Services};
use althar_rt_read::{Queries, Reading};
use althar_rt_store::{Artifacts, Config, Instance, Lane, ReadError, Reads};
use althar_wire::generated::{ClientIdentity, ClientRole};
use tokio::sync::watch;

use crate::environment::Environment;

/// Why the runtime didn't start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The store didn't open.
    #[error(transparent)]
    Store(#[from] OpenError),
    /// No runtime that makes a profile ever opened this one, and this one makes none.
    #[error("Nothing of Althar's is kept in {}: open the profile with a released Althar first", .0.display())]
    NoProfile(PathBuf),
    /// Who the workspace is couldn't be read.
    #[error("The profile's workspace couldn't be read: {0}")]
    Instance(ReadError),
}

/// A runtime over an open profile: what its clients are served from. Dropped, the profile is let go of.
pub struct Runtime {
    api: Arc<Api>,
    instance: Arc<Instance>,
    behind: Behind,
    /// Held so a watch waits on it rather than hear that nothing will ever grow the feed.
    _grown: watch::Sender<u64>,
}

impl Runtime {
    /// Opens the profile and makes the services over it.
    pub async fn start(
        environment: &Environment,
        after_open: AfterOpen,
    ) -> Result<Self, StartError> {
        let database = environment.database();
        if !database.exists() {
            return Err(StartError::NoProfile(environment.profile.clone()));
        }
        let options = Options::file(&database).backups(environment.backups());
        // It takes the lock, copies and migrates, all of which block. Not background work: the start waits for it.
        let opened = tokio::task::spawn_blocking(move || Store::open(options)).await;
        let store = match opened {
            Ok(opened) => opened?,
            Err(failed) => std::panic::resume_unwind(failed.into_panic()),
        };
        let reads = Reads::new(store);
        let instance = reads
            .run(Lane::Interactive, Instance::read)
            .await
            .map_err(|error| match error {
                ReadError::NotFound { .. } => StartError::NoProfile(environment.profile.clone()),
                error => StartError::Instance(error),
            })?;
        let instance = Arc::new(instance);
        let config = Config {
            worktree_root: environment.worktrees.clone(),
            artifacts: Artifacts::new(environment.artifacts()),
            app_version: environment.app_version.clone(),
        };
        let reading = Reading {
            instance: instance.clone(),
            config: Arc::new(config),
            clock: SystemClock::shared(),
        };
        let (grown, growing) = watch::channel(0);
        let services = Services {
            queries: Queries::new(reading, reads),
            after_open,
            grown: growing,
        };
        Ok(Self {
            api: Arc::new(Api(Arc::new(services))),
            instance,
            behind: Behind::default(),
            _grown: grown,
        })
    }

    /// The workspace this is.
    pub fn instance(&self) -> &Instance {
        &self.instance
    }

    /// The API over one of the app's connections, until it closes: a window's, or the app's own, each the person's.
    pub fn serve(
        &self,
        role: Role,
        incoming: impl Incoming,
        outgoing: impl Outgoing,
    ) -> impl Future<Output = Ended> {
        let Instance {
            workspace_id,
            device_id,
            person_id,
            ..
        } = &*self.instance;
        let connection = Connection {
            identity: ClientIdentity {
                workspace_id: workspace_id.clone(),
                actor_id: person_id.clone(),
                device_id: device_id.clone(),
                role: match role {
                    Role::Window => ClientRole::Window,
                    Role::Internal => ClientRole::Internal,
                },
                extra: Default::default(),
            },
            workspace: Workspace {
                person_id: person_id.clone(),
                device_id: device_id.clone(),
            },
            admin_listener: true,
            behind: self.behind.clone(),
        };
        serve_frames(incoming, outgoing, connection, self.api.clone())
    }
}
