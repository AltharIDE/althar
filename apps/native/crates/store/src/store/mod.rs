//! The store itself: the objects as the workspace said them, the collections held, the presses held, and each snapshot.

mod collections;
mod objects;
mod presses;
mod snapshot;
#[allow(clippy::module_inception)]
mod store;

pub use collections::{Held, Placed, Placement, Start, further_back};
pub use objects::{Entry, Moved, Parent, Synced};
pub use presses::{
    Edit, Holding, Made, Press, Said, ShowAs, Standing, Test, WAITS, Waits, caught_up, shown,
    waited_out,
};
pub use snapshot::{CollectionView, Shown, ShownById, Snapshot};
pub use store::{
    KeptChanges, KeptCollection, KeptEntry, KeptState, ListenerId, Need, Projections, Store, Want,
};
