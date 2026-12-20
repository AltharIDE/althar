//! The native app's side of the contract between Althar's runtime and its clients (packages/contracts): the API's types
//! as the wire has them, generated from `api.schema.json` (apps/native/scripts/contract.ts), and the client that makes
//! its calls over a byte stream, the profile's private socket first.
//!
//! ```ignore
//! let client = Client::connect_local(&profile, None, |driver| executor.spawn(driver).detach()).await?;
//! let thread = client.get_thread(GetThreadPayload { thread_id, limit: Some(100), ..Default::default() }).await?;
//! let mut changes = client.watch_from(payload);
//! while let Some(chunk) = changes.next_chunk().await { … }
//! ```

#[macro_use]
mod macros;

pub mod client;
mod error;
// Written by apps/native/scripts/contract.ts, which `--check` holds it to, so rustfmt leaves it as it's written.
#[rustfmt::skip]
pub mod generated;
pub mod rpc;
pub mod subscription;
pub mod transport;
pub mod wire;

pub use client::{Answer, Client};
pub use generated::calls::API_VERSION;
pub use generated::*;
pub use rpc::{Call, CallKind, CallRules, Lane, NoPayload, StreamCall};
pub use subscription::Subscription;
pub use transport::{Connection, Driver, Handshake};
