//! The person's window enrolled as the workspace's owner, by its key (`enrollOwner`,
//! packages/runtime/src/{api/clients/identities,host}.ts): a paired device, which is the person on the workspace, as its
//! window on this computer would be (docs/decisions/foundations.md, "A paired window is the person on its workspace"). Only
//! a host does it, while the workspace's service is stopped and no agent runs: never through the API, which an agent's
//! socket reaches.

use std::sync::Arc;

use althar_domain::MovePolicy;
use althar_kit::clock::SharedClock;
use althar_record::{Ledger, Making, OpenError, Options, Store};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_wire::generated::RegisteredClientRole;

use crate::ReachError;
use crate::identities::{Registration, added, checked};

/// Why a window's key isn't enrolled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerRefusedWhy {
    /// The workspace has an owner, by another key.
    Owned,
    /// The key is another device's, or one revoked.
    KeyTaken,
    /// The key or its name isn't one.
    BadKey,
    /// The store holds no workspace yet.
    Unset,
}

/// Why an owner wasn't enrolled.
#[derive(Debug, thiserror::Error)]
pub enum EnrollError {
    #[error("the owner is refused: {0:?}")]
    Refused(OwnerRefusedWhy),
    /// The store didn't open: a workspace's service has it, or an update holds it.
    #[error(transparent)]
    Open(#[from] OpenError),
    /// The store failed.
    #[error(transparent)]
    Reach(#[from] ReachError),
}

impl From<ActError> for EnrollError {
    fn from(error: ActError) -> Self {
        Self::Reach(error.into())
    }
}

impl From<althar_record::WriteError> for EnrollError {
    fn from(error: althar_record::WriteError) -> Self {
        Self::Reach(error.into())
    }
}

/// The workspace, its owner's device, and whether that is new.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enrolled {
    pub workspace_id: String,
    pub device_id: String,
    pub enrolled: bool,
}

/// Enrolls the window as the owner with no runtime started: the store opened as a launch opens it, so one a workspace's
/// service has open, or an update holds, refuses it, and closed again before this answers.
pub async fn enroll_stopped(
    store: Options,
    clock: SharedClock,
    name: &str,
    public_key: &str,
) -> Result<Enrolled, EnrollError> {
    // It takes the lock, copies and migrates, all of which block.
    let opened = tokio::task::spawn_blocking(move || Store::open(store));
    let store = match opened.await {
        Ok(opened) => opened?,
        Err(failed) => std::panic::resume_unwind(failed.into_panic()),
    };
    // A release logs a move its lifecycle forbids and makes it; an enrollment moves nothing.
    let making = Making::new(
        Arc::new(move || clock.now_millis()),
        MovePolicy::for_runtime(true),
    );
    enroll(&Ledger::new(store, making, || {}), name, public_key).await
}

/// Enrolls the window on a store held open. Once: the same key again is the same device, and a workspace with an owner
/// refuses another's.
pub async fn enroll(
    ledger: &Ledger,
    name: &str,
    public_key: &str,
) -> Result<Enrolled, EnrollError> {
    let given = Registration {
        name: name.to_owned(),
        public_key: public_key.to_owned(),
        role: RegisteredClientRole::PairedDevice,
    };
    let refused = |why| Err(EnrollError::Refused(why));
    let Ok(device) = checked(&given) else {
        return refused(OwnerRefusedWhy::BadKey);
    };
    let enrolled = ledger.write(None, move |writing| {
        let workspace: Option<(String, String)> = writing.read(|connection| {
            let sql = "SELECT id, person_id FROM runtime_workspaces WHERE singleton = 1";
            first(connection, sql, [], |row| Ok((row.get(0)?, row.get(1)?))).map_err(ActError::from)
        })?;
        let Some((workspace_id, person_id)) = workspace else {
            return refused(OwnerRefusedWhy::Unset);
        };
        let key = device.public_key.as_str();
        let taken: Option<(String, bool)> = writing.read(|connection| {
            let sql = "SELECT device_id, role = 'paired_device' AND revoked_at IS NULL FROM client_devices WHERE public_key = ?1";
            first(connection, sql, [key], |row| Ok((row.get(0)?, row.get(1)?))).map_err(ActError::from)
        })?;
        match taken {
            Some((device_id, true)) => {
                return Ok(Enrolled {
                    workspace_id,
                    device_id,
                    enrolled: false,
                });
            }
            Some(_) => return refused(OwnerRefusedWhy::KeyTaken),
            None => {}
        }
        let owned: Option<String> = writing.read(|connection| {
            let sql =
                "SELECT device_id FROM client_devices WHERE role = 'paired_device' AND revoked_at IS NULL LIMIT 1";
            first(connection, sql, [], |row| row.get(0)).map_err(ActError::from)
        })?;
        if owned.is_some() {
            return refused(OwnerRefusedWhy::Owned);
        }
        let added = added(writing, &person_id, device)?;
        Ok(Enrolled {
            workspace_id,
            device_id: added.device_id,
            enrolled: true,
        })
    });
    enrolled.await
}
