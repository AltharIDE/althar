//! Every product Althar connects to (docs/architecture/06, "Signing in"): its name, where its hosted service is, whether it
//! runs on people's own servers, how a person signs in to it, and its adapter; and the links, remotes and servers they are
//! known by.

pub mod escapes;
mod info;
mod links;
mod servers;

pub use info::*;
pub use links::*;
pub use servers::*;
