//! The runtime's kit in Rust (packages/runtime/src/kit, but git; docs/plans/native/runtime.md, 1.2): tools that know
//! nothing of Althar's records, which every layer above stands on.
//!
//! - `clock`: what time it is, and a sleep on it; the computer's, or a stepped one for tests and the harness.
//! - `background`: background work started by name (`every`, `run`, `fork`), its rounds marked, so a test settles it.
//! - `machine`: processes started in lanes off the threads that answer, their groups and staged stop, and the reader.
//! - `time`: an automation's slots, by the computer's zone of the moment.
//! - `errors`: the codes of the errors the runtime tells a client of, generated from the TypeScript.
//! - `attachments`: the person's files and folders sent with a message, measured and copied.
//! - `delimited`: CSV and TSV, a row at a time.
//! - `files`: where a path really is, a file opened beneath a folder others change, and the disk a folder is on.
//! - `js`: JavaScript's rules, where what the TypeScript kept or shows was made by them.

pub mod attachments;
pub mod background;
pub mod clock;
pub mod delimited;
pub mod errors;
pub mod files;
pub mod js;
pub mod machine;
pub mod time;
