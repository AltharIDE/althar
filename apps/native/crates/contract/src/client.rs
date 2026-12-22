//! The API's client: a method for each call (generated, `client.get_thread(payload)`), over a [`Connection`]. A client
//! of a workspace on another computer, or of another release, first asks what the workspace has (`GetConnectionInfo`),
//! and then refuses a call the workspace lacks before it goes, as `refusingCalls` does: a screen that needs one says
//! the Althar there is older.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures_lite::FutureExt as _;

use crate::generated::{ClientIdentity, ClientRole, ConnectionInfo, calls};
use crate::rpc::{Call, Lane, StreamCall};
use crate::subscription::Subscription;
use crate::transport::{Connection, Driver, local};
use crate::{API_VERSION, ApiError};

pub use crate::transport::Answer;

/// A client of one workspace's API. Clones share the connection.
#[derive(Clone)]
pub struct Client {
    connection: Connection,
    info: Option<Arc<ConnectionInfo>>,
}

/// How long a workspace has to say what it is and has, as the TypeScript client gives it.
const INFO_TIME: Duration = Duration::from_secs(10);

impl Client {
    /// A client of the workspace the connection reaches, once it has said who it took the connection for, that it
    /// speaks this client's API, and what calls it has, within ten seconds. `identity` is who the handshake said, where
    /// it said.
    pub async fn new(
        connection: Connection,
        identity: Option<&ClientIdentity>,
    ) -> Result<Client, Box<ApiError>> {
        Client::new_within(connection, identity, Some(INFO_TIME)).await
    }

    /// A client as [`Client::new`] makes one, giving the workspace until the deadline to say what it is and has, or as
    /// long as the connection lasts where there is none.
    pub async fn new_within(
        connection: Connection,
        identity: Option<&ClientIdentity>,
        deadline: Option<Duration>,
    ) -> Result<Client, Box<ApiError>> {
        let unchecked = Client {
            connection,
            info: None,
        };
        let asking = unchecked.call::<calls::GetConnectionInfo>(crate::rpc::NoPayload);
        let info = match deadline {
            None => asking.await?,
            Some(deadline) => {
                asking
                    .or(async {
                        async_io::Timer::after(deadline).await;
                        Err(ApiError::unanswered_check())
                    })
                    .await?
            }
        };
        if info.api_version != API_VERSION {
            return Err(ApiError::version_mismatch(info.api_version));
        }
        if let Some(identity) = identity {
            let said = &info.identity;
            if said.workspace_id != identity.workspace_id
                || said.actor_id != identity.actor_id
                || said.device_id != identity.device_id
                || said.role != identity.role
            {
                return Err(ApiError::authentication_failed()
                    .with_detail("the workspace changed who it took the connection for"));
            }
        }
        if info.positions.workspace_id != info.identity.workspace_id {
            return Err(ApiError::home_mismatch()
                .with_detail("the workspace sent another workspace's history"));
        }
        Ok(Client {
            info: Some(Arc::new(info)),
            ..unchecked
        })
    }

    /// A client that doesn't ask what the workspace has, and makes every call it knows: for a window on its own
    /// computer's runtime, of its own release.
    pub fn unchecked(connection: Connection) -> Client {
        Client {
            connection,
            info: None,
        }
    }

    /// The client with what its workspace has, as the workspace would have said it: for one a test makes.
    pub fn with_info(self, info: ConnectionInfo) -> Client {
        Client {
            info: Some(Arc::new(info)),
            ..self
        }
    }

    /// Connects to a profile's workspace through its private socket: `spawn` runs the connection's driver, on the
    /// app's executor or a thread ([`Driver::run_on_thread`]).
    pub async fn connect_local(
        profile: &Path,
        expected_home: Option<&str>,
        spawn: impl FnOnce(Driver),
    ) -> Result<Client, Box<ApiError>> {
        let (connection, driver, identity) = local::open(profile, expected_home).await?;
        spawn(driver);
        Client::new(connection, Some(&identity)).await
    }

    /// What the workspace said as the client connected, where it was asked.
    pub fn info(&self) -> Option<&ConnectionInfo> {
        self.info.as_deref()
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// Makes a call; it goes as this is called, whether or not its answer is waited on.
    pub fn call<C: Call>(&self, payload: C::Payload) -> Answer<C::Success> {
        self.call_in::<C>(payload, Lane::Immediate)
    }

    /// Makes a call in a lane: `Background` for a read nobody waits on, as one the change feed starts, where its rules
    /// let it go there; the workspace runs those behind everything else.
    pub fn call_in<C: Call>(&self, payload: C::Payload, lane: Lane) -> Answer<C::Success> {
        if let Some(refusal) = self.refusal(C::RULES.tag) {
            return Answer::refused(refusal);
        }
        let lane = if C::RULES.lane == Lane::Background {
            lane
        } else {
            Lane::Immediate
        };
        self.connection.request(C::RULES.tag, payload, lane)
    }

    /// Starts a stream; dropping what it gives stops it.
    pub fn subscribe<S: StreamCall>(&self, payload: S::Payload) -> Subscription<S::Chunk> {
        if let Some(refusal) = self.refusal(S::RULES.tag) {
            return Subscription::refused(refusal);
        }
        match self.connection.stream(S::RULES.tag, payload) {
            Ok(chunks) => Subscription::live(chunks),
            Err(error) => Subscription::refused(error),
        }
    }

    /// Why a call is refused before it goes: the workspace lacks it, being of an older release.
    fn refusal(&self, tag: &str) -> Option<Box<ApiError>> {
        let info = self.info.as_deref()?;
        workspace_too_old_for(info, tag).then(|| ApiError::workspace_lacks(tag))
    }
}

/// Whether a workspace lacks a call this connection could make there, being of an older release (`workspaceTooOldFor`):
/// one it doesn't have, or, for a socket, one a socket may make by this client's contract that the workspace doesn't list
/// for it. One a socket may not make couldn't be made on a newer workspace either, so the workspace's age isn't why.
pub fn workspace_too_old_for(info: &ConnectionInfo, tag: &str) -> bool {
    let has = info
        .has
        .as_ref()
        .is_none_or(|has| has.iter().any(|call| call == tag));
    if info.identity.role != ClientRole::Socket {
        return !has;
    }
    let Some(rules) = crate::rpc::rules(tag) else {
        return !has;
    };
    let listed = info
        .calls
        .as_ref()
        .is_none_or(|calls| calls.iter().any(|call| call == tag));
    rules.socket && (!has || (!rules.admin && !listed))
}
