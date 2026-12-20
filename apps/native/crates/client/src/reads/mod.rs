//! What a workspace's screens read beside its store (the renderer's `data/reads.ts` and `data/feed.ts`): each read by its
//! key in one cache for the workspace's life ([`Reads`]), the reads the window makes ([`keys`], as the renderer's `keys`
//! and `reads(client)`), and how the feed keeps them current.

pub mod cache;
pub mod keys;

pub use cache::{Again, KEPT_FOR, Read, ReadEvent, ReadKey, Reads, Standing, Watch};
