//! The two models (docs/architecture/06, "Code hosts and trackers"): what Althar knows of a code host and of a tracker,
//! whichever product it is. What only some products have is a capability, not a field everyone fills in. Text is Markdown;
//! an adapter converts where its product uses something else.

mod changes;
mod host;
mod hosting;
mod issues;
pub(crate) mod kinds;
mod refusals;
mod repositories;
mod reviews;
mod search;
mod tracker;

use futures_util::future::BoxFuture;

pub use changes::*;
pub use host::*;
pub use hosting::*;
pub use issues::*;
pub(crate) use kinds::words;
pub use kinds::*;
pub use refusals::*;
pub use repositories::*;
pub use reviews::*;
pub(crate) use search::whole_at;
pub use search::*;
pub use tracker::*;

use crate::errors::ConnectorFailed;

/// What is asked of a service: let go of, the call stops where it is, and nothing more is sent.
pub type Asked<'a, T, E = ConnectorFailed> = BoxFuture<'a, Result<T, E>>;
