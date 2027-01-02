//! What Althar reads of a project's repositories on their code hosts, and what it says of them (packages/runtime/src/
//! connections/codeHosts).

pub mod check_logs;
pub mod checks;
pub mod checks_words;
pub mod credit;
pub mod credit_branch;
pub mod descriptions;
pub mod pull_request_list;
pub mod pull_request_places;
pub mod pull_request_words;
pub mod push_failure;
pub mod queue_tests;
pub mod queue_words;
pub mod read_checks;
pub mod read_reviewed;
pub mod recorded_remotes;
pub mod said_words;
mod saved_ci;
pub mod unread;
