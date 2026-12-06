//! Who may do what in a shared project, and which setup reaches whom: the permission catalog, roles, the signed access
//! list a home enforces, and the rules agents keep when they talk across a team. Althar Cloud links it as a library and
//! every home runs it as WebAssembly through `@althar/access`, so both give the same answer from the same code.
//!
//! It is pure: no I/O and no clock of its own (callers pass the time). The rules were written in TypeScript first, and
//! where JavaScript has a meaning of its own (a string's length, the order of a sorted list, what counts as a space, how
//! a number is written) they keep JavaScript's, so a home answers as it did.

pub mod authorize;
pub mod canonical;
pub mod catalog;
pub mod decode;
pub mod js;
pub mod list;
pub mod ops;
pub mod overlap;
pub mod roles;
pub mod setup;
pub mod sign;
pub mod time;
pub mod wakes;

#[cfg(target_arch = "wasm32")]
mod wasm;

pub use authorize::{
    Actor, Decision, Index, Reach, Refusal, Repositories, Request, authorize, holds_seat, reach_of,
    teams_of, visible_projects,
};
pub use canonical::canonical;
pub use catalog::{CATALOG_VERSION, Permission, PermissionInfo, Scope};
pub use list::{AccessList, decode_list};
pub use roles::{OrganizationRole, ProjectAccess};
pub use sign::{Expected, Key, ListRefusal, SignedAccessList, sign, verify};
