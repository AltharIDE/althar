//! What an agent's tool says of a failure on a task, in the words the window says it in (`plainly`, packages/runtime/src/
//! coordinator/taskActions.ts, and `toolRefusalWords`, store/words/words.ts): that nothing changed where that is certain, as for
//! a refusal the person can put right. A failure of Althar's own goes on as it came.

use althar_kit::errors::{ErrorCode, PlacementRefusedWhy};
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::failed::Failed;

use super::accepting::unmergeable;
use super::words::push_refused;
use super::{Moves, NotMoved, code_of};

/// The refusals a person caused or can put right, which leave a task as it was (`expected`).
const EXPECTED: &[&str] = &[
    "FolderRefused",
    "CloneRefused",
    "PublishRefused",
    "ChangeRefused",
    "MergeReviewRefused",
    "ToolRefused",
    "SkillRefused",
    "ServerRefused",
    "LaunchRefused",
    "AttachRefused",
    "ScreenshotsRefused",
    "DraftClosed",
    "DraftUntitled",
    "ChangesClosed",
    "ReviewDraftClosed",
    "ReviewDraftIncomplete",
    "ReviewRefused",
    "ChangedSinceSeen",
    "DraftChanged",
    "NoRoom",
    "CantMerge",
    "NotInWorkspace",
    "NoChangeToOpen",
    "TaskRefused",
    "NotConnected",
    "CliSignedOut",
    "CliUnanswered",
    "CliElsewhere",
    "OtherAccount",
    "NotAnIssue",
    "NotARepository",
    "RepositoriesNeeded",
    "BranchNotFound",
    "BranchRefused",
    "RepositoryRefused",
    "ProjectRefused",
    "DocumentRefused",
    "TableRefused",
    "ImageRefused",
    "FileRefused",
    "NotFound",
    "NoteRefused",
    "UnknownAgent",
    "SessionRunning",
    "NoSession",
    "RetryRefused",
    "UndoRefused",
    "NothingToClear",
    "AttentionClosed",
    "AlwaysNotOffered",
    "QuestionUnanswered",
    "NothingToWaitFor",
    "NotHeld",
    "RuleOnAnotherList",
    "RulesChanged",
    "AlreadyDelivered",
    "CommandIdReused",
];

/// What of a failure is said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    /// Its words, and that nothing changed, or that only part was done.
    Changed,
    /// Its words alone: a call whose outcome isn't confirmed, or a move off a worker that may have stopped what ran there.
    Words,
    /// It goes on as it came.
    AsItCame,
}

fn says(error: &Failed) -> Says {
    let closing = matches!(
        code_of(error),
        Some(ErrorCode::PlacementRefused {
            why: PlacementRefusedWhy::CloseFailed,
            ..
        })
    );
    let is_expected = match error {
        Failed::Act(ActError::Called { reason, .. }) => {
            if ["CommandOutcomeUnknown", "CommandUnavailable"].contains(reason) {
                return Says::Words;
            }
            true
        }
        // A place refused is a call refused in the TypeScript, whose tag is that call's.
        Failed::Act(ActError::Refused(code) | ActError::Said { code, .. }) => {
            code.tag() == "PlacementRefused" || EXPECTED.contains(&code.tag())
        }
        Failed::Act(ActError::Read(ReadError::NotFound { .. })) => true,
        _ => false,
    };
    match (closing, is_expected) {
        (true, _) => Says::Words,
        (false, true) => Says::Changed,
        (false, false) => Says::AsItCame,
    }
}

impl Moves {
    /// A failure on the task `slug`, in the window's words. `begun`: something of the same call was done already, and stays.
    pub(crate) fn plainly(&self, slug: &str, begun: bool, error: impl Into<Failed>) -> NotMoved {
        let error = error.into();
        let refused = |words: String| Failed::Refused(words.into()).into();
        if let Failed::Push(push) = &error {
            return refused(push_refused(push));
        }
        if let Some(words) = unmergeable(slug, &error) {
            return refused(words);
        }
        match says(&error) {
            Says::AsItCame => error.into(),
            Says::Words => refused((self.says)(error)),
            Says::Changed => {
                let words = (self.says)(error);
                refused(match begun {
                    true => format!("Only part of that was done for {slug}: {words}"),
                    false => format!("Nothing changed for {slug}: {words}"),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::errors::{CommandRefusedWhy, ShipRefusal};

    use super::*;

    fn placement(why: PlacementRefusedWhy) -> ErrorCode {
        ErrorCode::PlacementRefused {
            why,
            name: None,
            count: None,
            most: None,
            free_mib: None,
            model: None,
            problem: None,
            workspace: None,
            repository: None,
            host: None,
            sign_in: None,
        }
    }

    fn called(reason: &'static str, code: ErrorCode) -> Failed {
        let code = Box::new(code);
        Failed::Act(ActError::Called { reason, code })
    }

    #[test]
    fn nothing_changed_is_said_only_where_that_is_certain() {
        let gone = ActError::not_found("task", "task_1");
        assert_eq!(says(&gone.into()), Says::Changed);
        let not_begun = placement(PlacementRefusedWhy::Started);
        assert_eq!(says(&called("Invalid", not_begun)), Says::Changed);
        let on_worker = placement(PlacementRefusedWhy::OnWorker);
        assert_eq!(says(&on_worker.into()), Says::Changed);
        // What ran on its worker may have stopped before this was refused.
        let closing = placement(PlacementRefusedWhy::CloseFailed);
        assert_eq!(says(&called("Invalid", closing)), Says::Words);
        let why = CommandRefusedWhy::OutcomeUnknown;
        let unknown = called("CommandOutcomeUnknown", ErrorCode::CommandRefused { why });
        assert_eq!(says(&unknown), Says::Words);
        let why = ShipRefusal::Working;
        assert_eq!(says(&ErrorCode::ShipRefused { why }.into()), Says::AsItCame);
        // By a name, as it is no part this runtime owes (crates/api/tests/owed_parts.rs).
        let part = "a part of a call";
        let owed = ActError::Read(ReadError::Owed(part));
        assert_eq!(says(&owed.into()), Says::AsItCame);
    }
}
