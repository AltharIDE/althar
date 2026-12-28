//! Althar's domain for the runtime in Rust (`@althar/domain`; docs/plans/native/runtime.md, 1.2): the ids, the time
//! format, the vocabularies and the lifecycles the store, the wire and every layer above share, and the edge checks of
//! the store's `move` and `make`. It is pure, as the TypeScript is: no clock of its own and no store, so callers pass
//! the time and the state a row stood in.
//!
//! What the TypeScript holds as data is generated from it by packages/domain/scripts/rust.ts, into `generated/`: each
//! vocabulary as an enum, each lifecycle as a static `Lifecycle`, each kind of id with its prefix. Its `--check` runs
//! in `bun run check`, so a word, an edge or a prefix can't change on one side only; what the TypeScript does with
//! them is written here by hand and held to the same answers by vectors the TypeScript writes (`tests/vectors/`).
//!
//! - `vocabulary`: what a vocabulary is, `Vocabulary`, and the words a vocabulary doesn't have.
//! - `lifecycle`: `Lifecycle`, with `can_transition`, `is_terminal`, `transition` and `drawn`.
//! - `moves`: the edge checks of `move` and `make`, refusing under the tests and said in the log in a release.
//! - `ids`: `Id`, typed by its kind, and `IdGenerator`, which makes them as Effect's `SecureRandom` does.
//! - `uuid`: UUIDv7s byte for byte as Effect makes them, and where their random bytes come from.
//! - `time`: `Timestamp`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod generated;
pub mod ids;
pub mod lifecycle;
pub mod moves;
pub mod time;
pub mod uuid;
pub mod vocabulary;

pub use generated::*;
pub use ids::{Id, IdGenerator, InvalidId, Kind};
pub use lifecycle::{InvalidTransition, Lifecycle};
pub use moves::{ForbiddenMove, Heard, MovePolicy, take_refused};
pub use time::{InvalidTimestamp, Timestamp, TimestampOutOfRange};
pub use uuid::{OsRandom, Random, RandomUnavailable, ReplayRandom, SeededRandom, UuidV7};
pub use vocabulary::{UnknownWord, Vocabulary};
