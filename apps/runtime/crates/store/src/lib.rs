//! The runtime's store layer (packages/runtime/src/store; docs/plans/native/runtime.md, 1.2), as far as reads need it:
//! which workspace this is ([`instance`]), what it was started with ([`config`]), reads on the record's lanes
//! ([`reads`]), the bytes it keeps beside the record ([`artifacts`]), what looks like a credential taken out of a text
//! ([`redact`]), and work that takes the processor kept off the threads that answer ([`cpu`]).

pub mod artifacts;
pub mod config;
pub mod cpu;
pub mod instance;
pub mod reads;
pub mod redact;

pub use artifacts::Artifacts;
pub use config::Config;
pub use cpu::Cpu;
pub use instance::Instance;
pub use reads::{Lane, ReadError, Reads};
