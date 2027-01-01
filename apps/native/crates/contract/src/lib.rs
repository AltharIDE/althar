//! The native app's side of the contract between Althar's runtime and its clients (packages/contracts): the API's types
//! as the wire has them (`althar-wire`, packages/contracts/rust, generated from `api.schema.json` by
//! packages/contracts/scripts/rust.ts, and re-exported here as they were), and the client that makes its calls over a
//! byte stream, the profile's private socket first.
//!
//! ```ignore
//! let client = Client::connect_local(&profile, None, |driver| executor.spawn(driver).detach()).await?;
//! let thread = client.get_thread(GetThreadPayload { thread_id, limit: Some(100), ..Default::default() }).await?;
//! let mut changes = client.watch_from(payload);
//! while let Some(chunk) = changes.next_chunk().await { … }
//! ```

pub mod client;
// A method on the client for each call, written by packages/contracts/scripts/rust.ts, which `--check` holds it to, so
// rustfmt leaves it as it's written.
#[rustfmt::skip]
mod methods;
pub mod snapshots;
pub mod subscription;
pub mod transport;

pub use althar_wire::{generated, rpc, wire};

pub use client::{Answer, Client};
pub use generated::calls::API_VERSION;
pub use generated::*;
pub use rpc::{Call, CallKind, CallRules, Lane, NoPayload, StreamCall};
pub use subscription::Subscription;
pub use transport::{Connection, Driver, Handshake};
