//! What workspaces elsewhere need from outside the client, each a port a test fakes: the keys the shell keeps sealed
//! ([`Keys`]), the contract's transports ([`Transports`]), and the system around the app ([`System`]). Every failure
//! said through a port is in words the window shows, or an `ApiError` the client says by its code.

use std::rc::Rc;

use althar_contract::ApiError;
use althar_contract::transport::device::Sign;
use althar_contract::transport::https::HttpsTarget;
use althar_contract::transport::pairing::PairingCode;
use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::stdio::HostStatus;
use althar_contract::transport::wsl::WslTarget;
use althar_contract::{Client, ClientIdentity};
use futures_lite::future::BoxedLocal;

use super::model::SetupTarget;

/// What signs as a device, wherever its key is kept: a connection is handed only this, never the key.
pub type Signer = Rc<dyn Sign>;

/// A key made for a pairing code before its exchange, sealed and kept first so a lost answer retries with the same key:
/// the saved id the workspace will be kept by, the key's public half, and what signs with it.
pub struct PendingKey {
    pub id: String,
    pub public_key: String,
    pub signer: Signer,
}

/// The person's window as a workspace's owner over SSH, where the workspace took its key: its device there, and what
/// signs as it.
pub struct OwnerKey {
    pub device_id: String,
    pub signer: Signer,
}

/// Puts back a key forgotten a moment ago: held by whoever forgot it, for as long as Undo is offered.
pub type Restore = Box<dyn FnOnce() -> BoxedLocal<Result<(), String>>>;

/// Where a workspace's keys are kept: sealed with the keyring, by the shell (Electron's `credentials.ts`). Each call is
/// done in order, one at a time; every failure is in words the window shows.
pub trait Keys {
    /// The key for a pairing code, by the code's hash (`sha256` of `["althar.client.pairing", workspaceId, tlsKeyPin,
    /// token]`, in hex): the one made for it before, or one made and sealed now. Keys of codes run out are let go unless
    /// their id is one of `used`, a workspace saved.
    fn pending(
        &self,
        pairing_hash: &str,
        expires_at: i64,
        used: Vec<String>,
    ) -> BoxedLocal<Result<PendingKey, String>>;
    /// What a paired workspace's connection signs with, by its saved id.
    fn device(&self, id: &str) -> BoxedLocal<Result<Signer, String>>;
    /// Forgets a paired workspace's key, by its saved id: what puts it back, where there was one.
    fn forget(&self, id: &str) -> BoxedLocal<Result<Option<Restore>, String>>;
    /// How this computer's window signs in to a workspace as its owner, over SSH, where the workspace took its key.
    fn owner(&self, workspace_id: &str) -> BoxedLocal<Option<OwnerKey>>;
}

/// How a saved workspace is dialed: the transport, and what it signs in with.
pub enum Dial {
    /// Over SSH: as the person, where the workspace took this window as its owner, else as the SSH account's socket.
    Ssh {
        target: SshTarget,
        workspace_id: String,
        owner: Option<OwnerKey>,
    },
    /// In a WSL distro on this PC.
    Wsl {
        target: WslTarget,
        workspace_id: String,
    },
    /// Paired over HTTPS, at its own address first and then through each relay name it has (none where the relay is
    /// off), as a device signing with its key.
    Https { target: HttpsTarget, signer: Signer },
}

/// A connection open to a workspace elsewhere: its client, who the workspace took it for, and what says it ended.
pub struct Link {
    pub client: Client,
    pub identity: ClientIdentity,
    /// The workspace's relay names, as it says them now; none where it says nothing of them.
    pub relays: Option<Vec<String>>,
    /// Done once the connection ends, from either end.
    pub ended: BoxedLocal<()>,
}

/// A security-key confirmation opened in the browser: its page, and what waits for the person's answer there.
pub struct ApprovalPage {
    pub url: String,
    pub wait: Option<BoxedLocal<Result<(), Box<ApiError>>>>,
}

/// What reaches a workspace: the contract's transports, or a test's.
pub trait Transports {
    /// What a server's or a distro's `althar-host status --json` says: read-only, nothing trusted or paired.
    fn inspect(&self, target: &SetupTarget) -> BoxedLocal<Result<HostStatus, Box<ApiError>>>;
    /// A pairing code exchanged for this device's place on its workspace, then a connection opened with it once to show
    /// it works: the target it is reached by.
    fn pair(
        &self,
        code: &PairingCode,
        public_key: &str,
        signer: Signer,
        name: &str,
    ) -> BoxedLocal<Result<HttpsTarget, Box<ApiError>>>;
    /// A connection to a saved workspace, as dialed: its client once the workspace said who it took it for and what
    /// calls it has, its connection run off the thread that answers the person.
    fn open(&self, dial: Dial) -> BoxedLocal<Result<Link, Box<ApiError>>>;
    /// A security-key confirmation of a permission answer, prepared on a paired workspace (`/v1/permission-approvals`).
    fn approve_permission(
        &self,
        target: &HttpsTarget,
        signer: Signer,
        action: serde_json::Value,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>>;
    /// A security key's enrollment, prepared on a paired workspace (`/v1/approval-keys`).
    fn enroll_approval_key(
        &self,
        target: &HttpsTarget,
        signer: Signer,
    ) -> BoxedLocal<Result<ApprovalPage, Box<ApiError>>>;
}

/// The system around the app, as workspaces elsewhere use it.
pub trait System {
    /// Now, in milliseconds since the epoch: a code's expiry, a check's, when a workspace was last opened.
    fn now(&self) -> i64;
    /// This computer's name, as a workspace it pairs with lists the device.
    fn computer_name(&self) -> String;
    /// Opens a link in the system's browser, or the app it names: whether it went.
    fn open_external(&self, url: &str) -> BoxedLocal<bool>;
}
