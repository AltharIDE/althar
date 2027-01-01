//! The runtime, put together (docs/plans/native/runtime.md, 1.2 to 1.4), as apps/desktop/src/runtime/runtime.ts puts
//! the TypeScript's: what the app starts it with ([`environment`]), its end of the pipe ([`parent`]), what the two say
//! to each other ([`host`]), the layers below made into one service ([`runtime`]) on a clock and randomness ([`ground`]),
//! and its log ([`log`]).

pub mod agents;
pub mod agents_log;
pub mod around;
pub mod asking;
pub mod connections;
pub mod crashes;
mod editors;
pub mod environment;
pub mod going;
pub mod ground;
pub mod hearing;
pub mod host;
mod host_answers;
pub mod kept_failures;
pub mod leads;
pub mod left_behind;
pub mod log;
pub mod log_file;
mod on_device;
pub mod outfit;
pub mod parent;
mod reach;
pub mod runtime;
mod sealing;
pub mod sessions;
pub mod standalone;
#[cfg(feature = "testing")]
pub mod testing;
pub mod threads;
pub mod tools;
pub mod within;
