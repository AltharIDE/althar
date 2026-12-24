//! What a client says went wrong, and what it decides by (the contract's `errorWords.ts`, the window's `messageOf`): a
//! refusal is said by its code, in the person's language, never by its reason or its words, and decided by its code too
//! (`refusal_of`). A code this client has no words for, or a fact of one it doesn't know, is said by the workspace's
//! message, which a workspace makes from the same words; and a failure that isn't the workspace's word at all (the
//! connection closed under it, or there was none) is said as the window says one: Althar's runtime didn't answer.

use althar_contract::{ApiError, ErrorCode};
use althar_store::wire::{Failure, Refusal};
use althar_words::words;
use serde_json::Value;

use crate::code_words::code_words;

/// Why a call failed: the workspace's refusal, by its code; or no answer, the client's own word of its connection.
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    error: Box<ApiError>,
    came: Came,
    /// The disk its workspace keeps everything on had no room left as it failed.
    full: bool,
}

/// Where a failure came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    /// The workspace answered, and refused it.
    Answered,
    /// No answer came back: the connection closed under the call, or the answer didn't read. It may have run.
    Unanswered,
    /// It never left this client: there was no connection, or it couldn't be written. It took nothing.
    Unsent,
}

impl Failed {
    /// A call's failure, as its client gave it: no answer where the client made it of its connection (it closed under
    /// the call, or the answer didn't read), else the workspace's refusal.
    pub fn of(error: Box<ApiError>) -> Failed {
        let unanswered = matches!(
            error.code,
            Some(ErrorCode::ConnectionClosed(_) | ErrorCode::RequestFailed(_))
        );
        Failed {
            error,
            came: if unanswered {
                Came::Unanswered
            } else {
                Came::Answered
            },
            full: false,
        }
    }

    /// A command that never left this client: no connection was open to send it on. The workspace took nothing, as
    /// one refused before it goes takes nothing, so what its press showed is taken back.
    pub fn not_sent() -> Failed {
        Failed::unsent(ApiError::not_listening())
    }

    /// A command refused before it went, as one whose payload can't be written.
    pub fn unsent(error: Box<ApiError>) -> Failed {
        Failed {
            error,
            came: Came::Unsent,
            full: false,
        }
    }

    /// What the window itself says of a press the workspace answered without doing it, in its own words.
    pub fn said(words: &str) -> Failed {
        Failed {
            error: ApiError::request_failed(words.to_owned()),
            came: Came::Answered,
            full: false,
        }
    }

    /// The same, where its workspace's disk was `full` as it failed. Said only of what the workspace has no reason of its
    /// own for: a refusal it can name is that, whatever room there is.
    pub fn on_a_disk(mut self, full: impl FnOnce() -> bool) -> Failed {
        self.full = self.came == Came::Answered && self.error.code.is_none() && full();
        self
    }

    pub fn error(&self) -> &ApiError {
        &self.error
    }

    /// Whether the workspace answered: a refusal, rather than no answer at all.
    pub fn answered(&self) -> bool {
        self.came == Came::Answered
    }

    /// What a screen says of it (`messageOf`): a refusal by its code's words, and no answer as no answer.
    pub fn words(&self) -> String {
        if self.full {
            return words().app.shared.client.disk_full.to_owned();
        }
        match self.came {
            Came::Answered => error_words(&self.error),
            Came::Unanswered | Came::Unsent => words().app.shared.client.no_answer.to_owned(),
        }
    }
}

impl Failure for Failed {
    fn refusal(&self) -> Option<Refusal> {
        refusal_of(&self.error)
    }
}

/// What a client decides an error by (the contract's `refusalOf`): its code's name, and its why where the code says one;
/// from a workspace that sends no code, or one this client doesn't know, its reason and why as sent.
pub fn refusal_of(error: &ApiError) -> Option<Refusal> {
    let named = error.code_name().filter(|name| name != "Unknown");
    if let Some(name) = named {
        let why = error
            .code
            .as_ref()
            .and_then(|code| serde_json::to_value(code).ok())
            .and_then(|code| code.get("why").and_then(Value::as_str).map(str::to_owned));
        return Some(Refusal { name, why });
    }
    Some(Refusal {
        name: error.reason.clone(),
        why: error.why.clone(),
    })
}

/// What a client says of an error (`errorWords`): its code's words, else the workspace's message, else that Althar
/// couldn't do it.
pub fn error_words(error: &ApiError) -> String {
    error.code.as_ref().and_then(code_words).unwrap_or_else(|| {
        if error.message.trim().is_empty() {
            words().errors.general.unsaid.to_owned()
        } else {
            error.message.clone()
        }
    })
}

#[cfg(test)]
mod tests {
    use althar_contract::{
        ErrorCodeCommandRefused, ErrorCodeCommandRefusedWhy, ErrorCodeConnectionClosed,
        ErrorCodeNotFound, ErrorCodeNotFoundWhat, ErrorCodeTurnInProgress,
    };

    use super::*;

    fn refused(code: ErrorCode, message: &str) -> Box<ApiError> {
        ApiError::coded(code, message)
    }

    /// A computer with no git, and a repository whose host wasn't reached: each says what to do, by its code.
    #[test]
    fn says_how_to_get_git_and_that_there_is_no_connection() {
        let said = |code: serde_json::Value| {
            let code: ErrorCode = serde_json::from_value(code).expect("a code");
            code_words(&code)
        };
        let git = words().errors.project.git_missing;
        for (on, how) in [
            ("macos", git.macos),
            ("windows", git.windows),
            ("linux", git.linux),
        ] {
            let code = serde_json::json!({ "_tag": "GitMissing", "on": on });
            assert_eq!(said(code).as_deref(), Some(how));
        }
        let clone = |why: &str| {
            said(
                serde_json::json!({ "_tag": "CloneRefused", "why": why, "remote": "a/b", "host": "GitHub" }),
            )
        };
        assert_eq!(
            clone("unreachable").as_deref(),
            Some(
                "Althar couldn’t reach GitHub to clone a/b. Check your connection, then try again."
            )
        );
        assert_eq!(
            clone("failed").as_deref(),
            Some("a/b couldn’t be cloned from GitHub.")
        );
        // One a newer workspace says, which only it has words for.
        assert_eq!(clone("something_new"), None);
    }

    #[test]
    fn says_a_refusal_by_its_code_not_by_the_words_it_came_with() {
        let error = refused(
            ErrorCode::TurnInProgress(ErrorCodeTurnInProgress::default()),
            "words from another release",
        );
        assert_eq!(
            error_words(&error),
            words().errors.general.codes.turn_in_progress
        );
        let gone = refused(
            ErrorCode::NotFound(ErrorCodeNotFound {
                what: Some(ErrorCodeNotFoundWhat::Task),
                ..Default::default()
            }),
            "gone",
        );
        assert_eq!(error_words(&gone), words().errors.general.gone.task);
    }

    #[test]
    fn says_what_it_has_no_words_for_by_the_workspaces_message_or_that_althar_couldnt() {
        let unknown_why = refused(
            ErrorCode::CommandRefused(ErrorCodeCommandRefused {
                tag: Default::default(),
                why: ErrorCodeCommandRefusedWhy::Unknown("from_later".into()),
                extra: Default::default(),
            }),
            "As the workspace said it.",
        );
        assert_eq!(error_words(&unknown_why), "As the workspace said it.");
        let unsaid = ApiError::new("SomethingNew", "  ");
        assert_eq!(error_words(&unsaid), words().errors.general.unsaid);
    }

    #[test]
    fn says_no_answer_as_the_window_does_and_decides_by_the_code() {
        let closed = Failed::of(ApiError::connection_closed());
        assert!(!closed.answered());
        assert_eq!(closed.words(), words().app.shared.client.no_answer);
        // It may have run: what its press showed stays until its time is out.
        assert!(!closed.refusal().unwrap().took_nothing());
        let unsent = Failed::not_sent();
        assert!(!unsent.answered());
        assert_eq!(unsent.words(), words().app.shared.client.no_answer);
        assert!(unsent.refusal().unwrap().took_nothing());
        let said = Failed::of(refused(
            ErrorCode::ConnectionClosed(ErrorCodeConnectionClosed::default()),
            "closed",
        ));
        assert!(!said.answered());
        let refusal = Failed::of(refused(
            ErrorCode::TurnInProgress(ErrorCodeTurnInProgress::default()),
            "busy",
        ));
        assert!(refusal.answered());
        assert_eq!(refusal.refusal().unwrap().name, "TurnInProgress");
        assert_eq!(
            refusal.words(),
            words().errors.general.codes.turn_in_progress
        );
    }

    #[test]
    fn says_the_disk_is_full_of_what_failed_for_no_reason_of_its_own() {
        let full = words().app.shared.client.disk_full;
        let failed = || Failed::of(ApiError::new("Unexpected", "Something broke."));
        assert_eq!(failed().on_a_disk(|| true).words(), full);
        assert_eq!(failed().on_a_disk(|| false).words(), "Something broke.");
        let refused = refused(
            ErrorCode::TurnInProgress(ErrorCodeTurnInProgress::default()),
            "busy",
        );
        assert_ne!(Failed::of(refused).on_a_disk(|| true).words(), full);
        let closed = Failed::of(ApiError::connection_closed()).on_a_disk(|| true);
        assert_ne!(closed.words(), full);
    }
}
