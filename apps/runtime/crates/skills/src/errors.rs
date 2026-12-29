//! The two ways a skills operation fails (ADR-047): one the person caused or can put right, shown to them and never
//! reported; and one Althar didn't expect, of its own side (the store, a run's copy), which the runtime logs and reports
//! where it is kept.

/// Althar's own side of skills didn't work: a file it couldn't read or write, a damaged store, a run laid out wrong.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct StoreFailed(pub String);

/// Why a skills operation failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SkillError {
    /// A refusal in words for the person: a skill that won't install, a repository GitHub won't give, a version that isn't
    /// the one reviewed.
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Store(#[from] StoreFailed),
}

pub(crate) fn refused(message: impl Into<String>) -> SkillError {
    SkillError::Refused(message.into())
}

/// A file call's failure, said with what was being done.
pub(crate) fn doing(what: impl std::fmt::Display) -> impl FnOnce(std::io::Error) -> StoreFailed {
    move |error| StoreFailed(format!("{what}: {error}"))
}
