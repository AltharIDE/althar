//! What a client says went wrong, and what it decides by (the contract's `errorWords.ts`, the window's `messageOf`): a
//! refusal is said by its code, in the person's language, never by its reason or its words, and decided by its code too
//! (`refusal_of`). A code this client has no words for, or a fact of one it doesn't know, is said by the workspace's
//! message, which a workspace makes from the same words; and a failure that isn't the workspace's word at all (the
//! connection closed under it, or there was none) is said as the window says one: Althar's runtime didn't answer.

use althar_contract::{
    ApiError, ErrorCode, ErrorCodeChangedSinceSeenWhat, ErrorCodeCloneRefusedWhy,
    ErrorCodeCloudRefusedWhy, ErrorCodeCommandRefusedWhy, ErrorCodeConnectionRefusedWhy,
    ErrorCodeDeviceRefusedWhy, ErrorCodeDraftChangedWhat, ErrorCodeForbiddenWhy,
    ErrorCodeGitMissingOn, ErrorCodeNotFoundWhat, ErrorCodePersonRequiredWhy,
    ErrorCodeSnapshotRequiredWhy,
};
use althar_store::wire::{Failure, Refusal};
use althar_words::{args::Remote, words};
use serde_json::Value;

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

/// One of a table's sentences by the literal that picks it, as `said[why]` does: none for one this client doesn't know.
macro_rules! pick {
    ($table:expr, $why:expr, $ty:ident { $($variant:ident => $field:ident),+ $(,)? }) => {{
        let table = $table;
        match $why {
            $($ty::$variant => Some(table.$field.to_owned()),)+
            $ty::Unknown(_) => None,
        }
    }};
}

/// What a client says of a code (`codeWords`): none for one it has no words for here, or a fact of one it doesn't know,
/// which the workspace's message says.
///
/// The codes the window can meet now are here: those of its own connection, a workspace's feed and its reads, and the
/// sentences that need nothing but the code and its facts. The rest, whose words are tables by why or sentences made of
/// several facts, come as the screens that meet them are ported; until then each is said by the workspace's message,
/// which this computer's runtime makes from these same words in the language it was told.
pub fn code_words(code: &ErrorCode) -> Option<String> {
    let errors = words().errors;
    let said = errors.general.codes;
    let workspace = errors.workspace;
    let at = |text: &'static str| Some(text.to_owned());
    match code {
        ErrorCode::ApiVersionMismatch(code) => Some(match code.client_version {
            None => said.no_client_version(code.runtime_version as f64),
            Some(client) => version_words(code.runtime_version, client).to_owned(),
        }),
        ErrorCode::WorkspaceLacks(_) => at(said.workspace_lacks),
        ErrorCode::WorkspaceKeeps(_) => at(said.workspace_keeps),
        ErrorCode::PersonRequired(code) => {
            pick!(said.person_required, &code.why, ErrorCodePersonRequiredWhy {
                Socket => socket,
                Trackers => trackers,
            })
        }
        ErrorCode::Forbidden(code) => pick!(said.forbidden, &code.why, ErrorCodeForbiddenWhy {
            Admin => admin,
            Goals => goals,
            Network => network,
        }),
        ErrorCode::NotFound(code) => not_found(code.what.as_ref(), code.name.as_deref()),
        ErrorCode::ChangedSinceSeen(code) => {
            let table = said.changed_since_seen;
            match &code.what {
                None => at(table.pull_request),
                Some(what) => pick!(table, what, ErrorCodeChangedSinceSeenWhat {
                    Branch => branch,
                    Folder => folder,
                }),
            }
        }
        ErrorCode::DraftChanged(code) => {
            pick!(said.draft_changed, &code.what, ErrorCodeDraftChangedWhat {
                Review => review,
                Issue => issue,
                Automation => automation,
            })
        }
        ErrorCode::NoRoom(code) => Some(said.no_room(code.free.0, code.needed.0)),
        ErrorCode::SessionRunning(_) => at(said.session_running),
        ErrorCode::NoSession(_) => at(said.no_session),
        ErrorCode::RetryRefused(_) => at(said.retry_refused),
        ErrorCode::NothingToClear(_) => at(said.nothing_to_clear),
        ErrorCode::AlreadyDelivered(_) => at(said.already_delivered),
        ErrorCode::AttentionClosed(_) => at(said.attention_closed),
        ErrorCode::QuestionUnanswered(_) => at(said.question_unanswered),
        ErrorCode::AlwaysNotOffered(_) => at(said.always_not_offered),
        ErrorCode::NothingToWaitFor(_) => at(said.nothing_to_wait_for),
        ErrorCode::NotHeld(_) => at(said.not_held),
        ErrorCode::RulesChanged(_) => at(said.rules_changed),
        ErrorCode::NotARepository(code) => Some(said.not_a_repository(&code.path)),
        ErrorCode::GitMissing(code) => {
            pick!(errors.project.git_missing, &code.on, ErrorCodeGitMissingOn {
                Macos => macos,
                Windows => windows,
                Linux => linux,
            })
        }
        ErrorCode::CloneRefused(code) => {
            use ErrorCodeCloneRefusedWhy as Why;
            let table = errors.project.clone_refused;
            let of = &Remote {
                remote: &code.remote,
                host: &code.host,
            };
            match &code.why {
                Why::Sso => Some(table.sso(of)),
                Why::NotFound => Some(table.not_found(of)),
                Why::Unreachable => Some(table.unreachable(of)),
                Why::Failed => Some(table.failed(of)),
                Why::Unknown(_) => None,
            }
        }
        ErrorCode::BranchNotFound(code) => {
            Some(said.branch_not_found(&code.repository, &code.branch))
        }
        ErrorCode::UnknownAgent(code) => Some(said.unknown_agent(&code.agent_id)),
        ErrorCode::NotConnected(code) => Some(said.not_connected(code.service.as_deref())),
        ErrorCode::NotAnIssue(code) => Some(said.not_an_issue(&code.what)),
        ErrorCode::CliUnanswered(code) => Some(said.cli_unanswered(&code.tool)),
        ErrorCode::CliElsewhere(code) => Some(said.cli_elsewhere(&code.tool, &code.address)),
        ErrorCode::OtherAccount(code) => Some(said.other_account(&code.login, &code.expected)),
        // One about to be removed names the workspace's computer, where its sign-in may stay.
        ErrorCode::SignOutFailed(code) => match (&code.line, code.staying) {
            (Some(line), true) => Some(said.sign_out_failed(line)),
            _ => None,
        },
        ErrorCode::OutwardUncertain(_) => at(said.outward_uncertain),
        ErrorCode::DraftUntitled(_) => at(said.draft_untitled),
        ErrorCode::CommandIdReused(_) => at(said.command_id_reused),
        ErrorCode::OptionUnavailable(code) => Some(said.option_unavailable(&code.value)),
        ErrorCode::TurnInProgress(_) => at(said.turn_in_progress),
        ErrorCode::CoordinatorUnavailable(code) => Some(said.coordinator_unavailable(&code.name)),
        ErrorCode::DatabaseInUse(_) => at(said.database_in_use),
        ErrorCode::SnapshotRequired(code) => {
            pick!(workspace.snapshot_required, &code.why, ErrorCodeSnapshotRequiredWhy {
                Unconfirmed => unconfirmed,
                Moved => moved,
                Elsewhere => elsewhere,
                Mismatch => mismatch,
                TooOld => too_old,
            })
        }
        ErrorCode::RequestFailed(_) => at(said.request_failed),
        ErrorCode::ConnectionClosed(_) => at(said.connection_closed),
        ErrorCode::CommandRefused(code) => {
            pick!(workspace.command_refused, &code.why, ErrorCodeCommandRefusedWhy {
                OutcomeUnknown => outcome_unknown,
                Unrecorded => unrecorded,
                BadId => bad_id,
                Unencodable => unencodable,
                IdReused => id_reused,
                TooMany => too_many,
            })
        }
        ErrorCode::DeviceRefused(code) => {
            pick!(workspace.device_refused, &code.why, ErrorCodeDeviceRefusedWhy {
                Unauthenticated => unauthenticated,
                ConnectionUnauthenticated => connection_unauthenticated,
                Revoked => revoked,
                KeyTaken => key_taken,
                TooMany => too_many,
                NotFound => not_found,
                NotAConnection => not_a_connection,
                Unreadable => unreadable,
                BadRequest => bad_request,
            })
        }
        ErrorCode::ConnectionRefused(code) => {
            pick!(workspace.connection_refused, &code.why, ErrorCodeConnectionRefusedWhy {
                Refused => refused,
                NoSocket => no_socket,
            })
        }
        ErrorCode::CloudRefused(code) => {
            let table = workspace.cloud_refused;
            match &code.why {
                ErrorCodeCloudRefusedWhy::HandleTaken => {
                    Some(table.handle_taken(code.handle.as_deref()))
                }
                why => pick!(table, why, ErrorCodeCloudRefusedWhy {
                    Unreachable => unreachable,
                    SignedOut => signed_out,
                    NameMalformed => name_malformed,
                    HandleMalformed => handle_malformed,
                    PictureUnreadable => picture_unreadable,
                    PictureTooLarge => picture_too_large,
                    Confirm => confirm,
                    SignInAgain => sign_in_again,
                    SoleOwner => sole_owner,
                    Gone => gone,
                    AnotherAccount => another_account,
                    Refused => refused,
                    HandleTaken => refused,
                }),
            }
        }
        ErrorCode::InstructionsRefused(code) => match (code.why.as_str(), code.most) {
            ("long", Some(most)) => Some(said.instructions_too_long(most as f64)),
            _ => None,
        },
        // Names the workspace's computer, or says what git or a worker's manager said, as only the workspace can; and
        // the rest, until the screens that meet them are ported (above).
        _ => None,
    }
}

/// What a client says of a workspace of another major version than its own: which of the two to update.
pub(crate) fn version_words(home: i64, client: i64) -> &'static str {
    let version = words().errors.general.version;
    match home.cmp(&client) {
        std::cmp::Ordering::Equal => version.split,
        std::cmp::Ordering::Greater => version.newer_workspace,
        std::cmp::Ordering::Less => version.older_workspace,
    }
}

/// What isn't there any more, by what the workspace says it is: `thing` where it doesn't say, and its own words for
/// what a workspace's workers and windows elsewhere ask of it.
fn not_found(what: Option<&ErrorCodeNotFoundWhat>, name: Option<&str>) -> Option<String> {
    use ErrorCodeNotFoundWhat as What;
    let general = words().errors.general;
    let gone = general.gone;
    let own = general.gone_own_way;
    let name = name.unwrap_or_default();
    let Some(what) = what else {
        return Some(gone.thing.to_owned());
    };
    Some(match what {
        What::Project => gone.project.to_owned(),
        What::Task => gone.task.to_owned(),
        What::Worktree => gone.worktree.to_owned(),
        What::Message => gone.message.to_owned(),
        What::Plan => gone.plan.to_owned(),
        What::Automation => gone.automation.to_owned(),
        What::Call => gone.call.to_owned(),
        What::Agent => gone.agent.to_owned(),
        What::Folder => gone.folder.to_owned(),
        What::Account => gone.account.to_owned(),
        What::Repository => gone.repository.to_owned(),
        What::Output => gone.output.to_owned(),
        What::Document => gone.document.to_owned(),
        What::File => gone.file.to_owned(),
        What::Note => gone.note.to_owned(),
        What::Preset => gone.preset.to_owned(),
        What::Helper => gone.helper.to_owned(),
        What::Change => gone.change.to_owned(),
        What::Remote => own.remote(),
        What::OfferedModel => own.offered_model(),
        What::Worker => own.worker(),
        What::ProjectHere => own.project_here(),
        What::WorkerFile => own.worker_file(),
        What::TaskFile => own.task_file(name),
        What::Terminal => own.terminal(name),
        // `unknown`, and what a newer workspace says, is said by the workspace.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use althar_contract::{
        ErrorCodeCommandRefused, ErrorCodeConnectionClosed, ErrorCodeNotFound,
        ErrorCodeTurnInProgress,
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
