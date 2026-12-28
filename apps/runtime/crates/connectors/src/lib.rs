//! Code hosts and trackers (packages/connectors; docs/architecture/06, "Code hosts and trackers"): one model of a code host
//! and one of a tracker (`model`), an adapter for each product, and the network they go over (`http`, `web`).
//!
//! What signs a request in is a `Secret` from where it is read to where it is sent: it is in no log, no `Debug` and no
//! failure, and it goes nowhere but to the service it is for.

pub mod checks;
pub mod code_hosts;
pub mod credentials;
pub mod dates;
pub mod errors;
pub mod http;
pub mod json;
pub mod model;
pub mod products;
pub mod secret;
pub mod service_api;
pub mod shape;
#[cfg(feature = "testing")]
pub mod testing;
pub mod trackers;
pub mod web;
