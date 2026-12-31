//! Reach this computer from anywhere, as the workspace tells its windows (`RelayReaches`, packages/runtime/src/api/clients/
//! relayReach.ts): whether it is wanted, how it stands, and the last paired device that couldn't reach the workspace away from
//! its network. What runs the relay gives it a control to switch it, and tells it how it stands as that changes.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_wire::generated::{RelayMissed, RelayReachState, RelayStoppedWhy};
use futures_util::future::BoxFuture;

use crate::ReachError;
use crate::identities::ClientIdentities;
use crate::pairings::set_on_the_host;

/// What stands in the relay's way, which the workspace has the words of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    CloudUnreached,
    RelayUnreached,
    Refused,
    AnotherAccount,
    TooManyComputers,
    TooManyKeys,
    KeysPaused,
    /// The certificate phones check couldn't be made or kept, as the listener for phones says it.
    Certificate,
    /// This computer's relay key couldn't be kept.
    Key,
    /// Why the workspace won't serve the relay, in its own words.
    Said(String),
}

/// How the relay stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub on: bool,
    pub state: RelayReachState,
    pub why: Option<RelayStoppedWhy>,
    pub problem: Option<Problem>,
}

impl Standing {
    pub fn off() -> Self {
        Self {
            on: false,
            ..Self::of(RelayReachState::Off)
        }
    }

    pub(crate) fn of(state: RelayReachState) -> Self {
        Self {
            on: true,
            state,
            why: None,
            problem: None,
        }
    }
}

/// What a window is told of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    pub switchable: bool,
    pub standing: Standing,
    pub missed: Option<RelayMissed>,
}

/// What runs the relay does as a window asks.
pub trait RelayControl: Send + Sync + 'static {
    fn set(&self, on: bool) -> BoxFuture<'_, Result<(), ReachError>>;
    fn new_key(&self) -> BoxFuture<'_, Result<(), ReachError>>;
}

/// Whether the relay may be switched now: asked as a switch's turn comes.
pub type Allowed = Arc<dyn Fn() -> bool + Send + Sync>;

struct Kept {
    control: Option<Arc<dyn RelayControl>>,
    standing: Standing,
    missed: Option<RelayMissed>,
}

struct Shared {
    identities: ClientIdentities,
    allowed: Allowed,
    one: tokio::sync::Mutex<()>,
    kept: Mutex<Kept>,
}

/// How the relay stands. Cloning it shares it.
#[derive(Clone)]
pub struct RelayReaches(Arc<Shared>);

impl RelayReaches {
    /// Off, and switched by nobody yet. `allowed`, whether the person's Althar account is on, which the relay is behind.
    pub fn new(identities: ClientIdentities, allowed: Allowed) -> Self {
        Self(Arc::new(Shared {
            identities,
            allowed,
            one: tokio::sync::Mutex::default(),
            kept: Mutex::new(Kept {
                control: None,
                standing: Standing::off(),
                missed: None,
            }),
        }))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        // Each change of it is whole before the lock is let go of.
        self.0.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How it stands: as one no window can switch, where the account it is behind is off.
    pub fn read(&self) -> Reach {
        if !(self.0.allowed)() {
            return Reach {
                switchable: false,
                standing: Standing::off(),
                missed: None,
            };
        }
        self.stood()
    }

    fn stood(&self) -> Reach {
        let kept = self.kept();
        Reach {
            switchable: kept.control.is_some(),
            standing: kept.standing.clone(),
            missed: kept.missed.clone(),
        }
    }

    /// The control, where a switch may go; asked once the switches before it are made.
    fn control(&self) -> Result<Arc<dyn RelayControl>, ReachError> {
        let control = self.kept().control.clone();
        control
            .filter(|_| (self.0.allowed)())
            .ok_or_else(set_on_the_host)
    }

    /// A window's switch.
    pub async fn set(&self, on: bool) -> Result<Reach, ReachError> {
        let _one = self.0.one.lock().await;
        self.control()?.set(on).await?;
        Ok(self.stood())
    }

    /// A new relay key, which shuts out another computer that has a copy of this one's.
    pub async fn new_key(&self) -> Result<Reach, ReachError> {
        let _one = self.0.one.lock().await;
        self.control()?.new_key().await?;
        Ok(self.stood())
    }

    /// A paired device back on the workspace's network couldn't reach it from away at `at`, with no relay to try. Only the
    /// latest try is said, and none while the relay is on.
    pub async fn missed(&self, device_id: &str, at: i64) -> Result<(), ReachError> {
        if self.kept().standing.state == RelayReachState::On {
            return Ok(());
        }
        let device = self.0.identities.lookup(device_id).await?;
        let Some(device) = device.filter(|device| device.revoked_at.is_none()) else {
            return Ok(());
        };
        let mut kept = self.kept();
        let news = kept.missed.as_ref().is_none_or(|missed| missed.at < at);
        // Looked at again, as it may have come on meanwhile.
        if news && kept.standing.state != RelayReachState::On {
            kept.missed = Some(RelayMissed {
                device_id: device_id.to_owned(),
                name: device.name,
                at,
                extra: Default::default(),
            });
        }
        Ok(())
    }

    /// Lets a window switch it with `control`.
    pub fn switchable(&self, control: Arc<dyn RelayControl>) {
        self.kept().control = Some(control);
    }

    /// How it stands from now on. On, a device's try from away is answered.
    pub fn stands(&self, standing: Standing) {
        let mut kept = self.kept();
        if standing.state == RelayReachState::On {
            kept.missed = None;
        }
        kept.standing = standing;
    }
}
