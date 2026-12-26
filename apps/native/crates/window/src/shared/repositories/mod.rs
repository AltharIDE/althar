//! The renderer's `shared/repositories`: where repositories are (found on this computer, read from a remote, listed by a
//! code host), and the branch a project's tasks work toward.

pub mod folders;
pub mod found;
pub mod host_lists;
pub mod host_repositories;
pub mod projects_here;
pub mod remotes;
pub mod work_toward;
