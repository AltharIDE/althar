//! How a call that fails says so: the one place a layer's error becomes the contract's `ApiError`, its code with the
//! facts its words need and those words for clients already released (`words`, packages/runtime/src/store/words/words.ts;
//! `codeOf`, packages/runtime/src/kit/errors/errorCodes.ts), and where a call not served yet is refused.

use althar_kit::errors::{Gone, gone};
use althar_rt_store::ReadError;
use althar_wire::generated::{
    ApiError, ErrorCode, ErrorCodeNotFound, ErrorCodeNotFoundWhat, ErrorCodeSnapshotRequired,
    ErrorCodeSnapshotRequiredWhy,
};
use althar_wire::server::Failure;

/// The reason a call not served yet is refused with.
pub const NOT_YET_SERVED: &str = "NotYetServed";

/// A call this runtime doesn't serve yet: refused, never answered with less than the TypeScript would. It has no code,
/// as the contract's codes are the finished runtime's: a client shows its words, and the call it names is its detail.
pub fn not_yet_served(tag: &str) -> Failure {
    ApiError::new(NOT_YET_SERVED, "Althar’s new runtime doesn’t do this yet.")
        .with_detail(tag)
        .into()
}

/// Why a client's saved place can't be gone on from, or a snapshot can't be given one.
pub fn snapshot_required(why: ErrorCodeSnapshotRequiredWhy) -> Failure {
    let words = match why {
        ErrorCodeSnapshotRequiredWhy::Elsewhere => {
            "This saved position belongs to another workspace or a newer database. Read a fresh snapshot before watching again."
        }
        ErrorCodeSnapshotRequiredWhy::Moved => {
            "The change history moved while this snapshot was read. Read it again."
        }
        _ => "Althar could not confirm this snapshot’s history position.",
    };
    let code = ErrorCodeSnapshotRequired {
        tag: Default::default(),
        why,
        extra: Default::default(),
    };
    ApiError::coded(ErrorCode::SnapshotRequired(code), words).into()
}

/// A read's failure, as the window gets it. One the person can't put right is in the log too, by the call it failed.
pub fn read_failed(tag: &'static str) -> impl Fn(ReadError) -> Failure {
    move |error| match error {
        ReadError::NotFound { kind, .. } => not_found(kind),
        ReadError::Refused { by, words } => ApiError::new(by, &words).into(),
        ReadError::Owed(part) => {
            tracing::warn!(
                call = tag,
                part,
                "A call reached what this runtime doesn't read yet"
            );
            not_yet_served(tag)
        }
        error => {
            tracing::warn!(call = tag, error = %error, "A call failed");
            // As the TypeScript names SQLite's error, and says one it has no words for.
            let reason = match error {
                ReadError::Store(_) => "SqlError",
                _ => "Unknown",
            };
            ApiError::new(
                reason,
                "Althar's runtime couldn't do that. Its log has the details.",
            )
            .into()
        }
    }
}

/// Something the call named isn't there any more (`NotFound`), by the runtime's kind for it.
fn not_found(kind: &str) -> Failure {
    let what = gone(kind);
    let (what, words) = match what {
        None => (None, "That thing isn't there any more.".to_owned()),
        Some(what) => {
            let own = own_way(what).map(str::to_owned);
            let words = own.unwrap_or_else(|| {
                let noun = match what {
                    Gone::Worktree => "task’s worktree",
                    other => other.as_str(),
                };
                format!("That {noun} isn't there any more.")
            });
            // The contract's word for it, which reads from any text: one it doesn't know is kept as it came.
            let word = serde_json::from_value::<ErrorCodeNotFoundWhat>(what.as_str().into());
            (word.ok(), words)
        }
    };
    let code = ErrorCodeNotFound {
        tag: Default::default(),
        what,
        name: None,
        extra: Default::default(),
    };
    ApiError::coded(ErrorCode::NotFound(code), words).into()
}

/// What is said its own way (`goneOwnWay`, packages/words/src/en/errors/general.ts), of what a kind of the runtime's
/// can be.
fn own_way(what: Gone) -> Option<&'static str> {
    match what {
        Gone::Remote => {
            Some("Its repositories have no remote to push to. Add one with git, then push again.")
        }
        Gone::OfferedModel => Some(
            "No account this project uses offers that model. Allow the account that does in the project’s settings, or pick another model.",
        ),
        _ => None,
    }
}
