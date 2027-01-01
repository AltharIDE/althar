//! How devices reach the workspace (apps/host/src/network): its own HTTPS listener and Althar's relay, as its operator sets
//! them up ([`configuration`], [`relay`]); the devices it pairs ([`pairing`]) and the window that owns it ([`owner`]); and the
//! bridge a window over SSH comes in by ([`stdio`]).

pub mod configuration;
pub mod owner;
pub mod pairing;
pub mod relay;
pub mod stdio;
