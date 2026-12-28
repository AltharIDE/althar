//! The code hosts, each its own adapter, and what they share.

pub mod bitbucket;
pub(crate) mod boxed;
pub mod branch_copy;
pub mod branch_copy_git;
mod branch_update;
pub mod github;
pub mod gitlab;
pub mod host_reviews;
pub mod mentions;
pub mod releases;
