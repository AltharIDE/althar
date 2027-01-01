//! How a call that fails says so: the one place a layer's error becomes the contract's `ApiError`, its code with the
//! facts its words need and those words for clients already released (`words`, packages/runtime/src/store/words/words.ts;
//! `codeOf`, packages/runtime/src/kit/errors/errorCodes.ts), and where a call not served yet is refused.

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::products::product_info;
use althar_git::GitFailed;
use althar_git::redact::redacted;
use althar_kit::errors::{
    BranchRefusedWhy, ChangedSinceSeenWhat, ChangesClosedState, CloneRefusal, CommandRefusedWhy,
    DocumentRefusedWhy, DraftChangedWhat, DraftClosedState, ErrorCode as Code, FolderRefusal,
    GitSystem, Gone, InstructionsRefusedWhy, LaunchRefusedWhy, MergeReviewRefusedWhy,
    NoteRefusedWhy, OpenElsewhereAgent, PhonesRefusedWhy, PresetRefusedWhy, ProjectRefusal,
    PublishRefusal, PushRefusal, RepositoryRefusedWhy, ReviewDraftClosedState,
    ReviewDraftIncompleteMissing, RuleOnAnotherListList, TableRefusedWhy, TaskRefusal, gone,
};
use althar_record::WriteError;
use althar_rt_place::agents::tools::SkillActError;
use althar_rt_place::cloud::CloudRefusal;
use althar_rt_place::connections::{ConnectionError, service_failed};
use althar_rt_place::elsewhere::conversations::Agent;
use althar_rt_reach::ReachError;
use althar_rt_store::device::this_device;
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::failed::{Failed, PushRefused};
use althar_skills::SkillError;
use althar_wire::generated::{
    ApiError, ErrorCode, ErrorCodeNotFound, ErrorCodeNotFoundWhat, ErrorCodeSnapshotRequired,
    ErrorCodeSnapshotRequiredWhy,
};
use althar_wire::server::Failure;
use althar_words::args::{Branch, Folder, Launch, Remote};
use althar_words::words;
use serde_json::Value;

use crate::{
    agent_words, change_words, connection_words, git_words, reach_words, session_words, tool_words,
    work_words,
};

/// What is said of a failure there are no other words for.
pub(crate) const UNSAID: &str = "Althar's runtime couldn't do that. Its log has the details.";

/// A call whose handler panicked, as the window gets it: what it said is for the log and the app's report, never for the person.
pub(crate) fn panicked() -> Failure {
    ApiError::new("Unknown", UNSAID).into()
}

/// What of a failure Althar didn't expect, which has no words of its own: what kind it is.
pub(crate) fn unexpected(failure: &Failure) -> Option<&str> {
    match failure {
        Failure::Fail(error) if error.message == UNSAID => Some(&error.reason),
        _ => None,
    }
}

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
        ReadError::Coded(code) => Failure::Fail(coded(&code)),
        ReadError::Git(failed) => {
            tracing::warn!(call = tag, error = %failed, "Git didn't do what a call asked");
            Failure::Fail(git_failed(&failed))
        }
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
            ApiError::new(reason, UNSAID).into()
        }
    }
}

/// A git command that failed, in its own words, and all it said for its Details.
fn git_failed(failure: &GitFailed) -> Box<ApiError> {
    let said = git_words::said(failure, None);
    let mut error = coded_with("GitFailed", &failure.error_code(), Some(said));
    error.detail = git_words::detail(failure);
    error
}

/// Something the call named isn't there any more (`NotFound`), by the runtime's kind for it.
fn not_found(kind: &str) -> Failure {
    said_gone(gone(kind))
}

/// What the call named isn't there any more, of the kinds a refusal can name.
pub(crate) fn is_gone(what: Gone) -> Failure {
    said_gone(Some(what))
}

fn said_gone(what: Option<Gone>) -> Failure {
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
        Gone::Picture => Some("This picture isn’t kept here."),
        Gone::Preview => Some("This worker preview connection is unavailable."),
        Gone::Snapshot => Some("This folder snapshot is unavailable."),
        Gone::Worker => Some("This workspace has no such worker."),
        Gone::WorkerFile => Some("This worker file is unavailable."),
        Gone::ProjectHere => Some("That project isn’t in this workspace."),
        _ => None,
    }
}

/// What a client says of a code this runtime makes (`codeWords`, packages/contracts/src/words/errorWords.ts), in the words
/// the native app's are generated from: none for one it doesn't make yet, whose sentence comes with what makes it.
fn code_words(code: &Code) -> Option<String> {
    let errors = words().errors;
    let general = errors.general.codes;
    let said = match code {
        Code::CommandIdReused => general.command_id_reused,
        Code::NothingToClear => general.nothing_to_clear,
        Code::NotHeld => general.not_held,
        Code::NoRoom { free, needed } => return Some(general.no_room(*free, *needed)),
        Code::NotFound {
            what: Some(Gone::Terminal),
            name: Some(id),
        } => return Some(errors.general.gone_own_way.terminal(id)),
        Code::NotFound {
            what: Some(Gone::TaskFile),
            name: Some(path),
        } => return Some(errors.general.gone_own_way.task_file(path)),
        Code::DocumentRefused { why } => {
            let table = &errors.project.document_refused;
            match why {
                DocumentRefusedWhy::NotMarkdown => table.not_markdown,
                DocumentRefusedWhy::Outside => table.outside,
                DocumentRefusedWhy::TooLarge => table.too_large,
                DocumentRefusedWhy::Unknown => return None,
            }
        }
        Code::TableRefused { why, line } => {
            let table = &errors.project.table_refused;
            match why {
                TableRefusedWhy::NotTable => table.not_table,
                TableRefusedWhy::Outside => table.outside,
                TableRefusedWhy::TooLarge => table.too_large,
                TableRefusedWhy::Broken => {
                    return Some(table.broken(line.map(|line| line as f64)));
                }
                TableRefusedWhy::Unknown => return None,
            }
        }
        Code::GitMissing { on } => {
            let table = &errors.project.git_missing;
            match on {
                GitSystem::Macos => table.macos,
                GitSystem::Windows => table.windows,
                GitSystem::Linux => table.linux,
                GitSystem::Unknown => return None,
            }
        }
        Code::CommandRefused { why } => {
            let table = &errors.workspace.command_refused;
            match why {
                CommandRefusedWhy::OutcomeUnknown => table.outcome_unknown,
                CommandRefusedWhy::Unrecorded => table.unrecorded,
                CommandRefusedWhy::BadId => table.bad_id,
                CommandRefusedWhy::Unencodable => table.unencodable,
                CommandRefusedWhy::IdReused => table.id_reused,
                CommandRefusedWhy::TooMany => table.too_many,
                CommandRefusedWhy::Unknown => return None,
            }
        }
        Code::ProjectRefused { why } => {
            let table = &errors.project.project_refused;
            match why {
                ProjectRefusal::NoName => table.no_name,
                ProjectRefusal::LastRepository => table.last_repository,
                ProjectRefusal::NoRole => table.no_role,
                ProjectRefusal::NotAFork => table.not_a_fork,
                ProjectRefusal::NoUpstreamAccess => table.no_upstream_access,
                ProjectRefusal::IdTaken => table.id_taken,
                ProjectRefusal::BadSetup => table.bad_setup,
                ProjectRefusal::Unknown => return None,
            }
        }
        Code::FolderRefused { .. }
        | Code::RepositoryRefused { .. }
        | Code::CloneRefused { .. }
        | Code::PublishRefused { .. }
        | Code::BranchRefused { .. }
        | Code::NotARepository { .. }
        | Code::RepositoriesNeeded { .. }
        | Code::BranchNotFound { .. } => return repository_words(code),
        Code::OpenElsewhere { agent } => {
            let tool = match agent {
                OpenElsewhereAgent::ClaudeCode => "Claude Code",
                OpenElsewhereAgent::Codex => "Codex",
                OpenElsewhereAgent::Unknown => return None,
            };
            return Some(errors.general.codes.open_elsewhere(tool));
        }
        Code::NoteRefused { why, most } => {
            let table = &errors.project.note_refused;
            return match (why, most) {
                (NoteRefusedWhy::Empty, _) => Some(table.empty.to_owned()),
                (NoteRefusedWhy::Long, Some(most)) => Some(table.long(*most as f64)),
                (NoteRefusedWhy::Full, Some(most)) => Some(table.full(*most as f64)),
                _ => None,
            };
        }
        Code::TaskRefused { why } => {
            let table = &errors.general.task_refused;
            match why {
                TaskRefusal::Merged => table.merged,
                TaskRefusal::BranchGone => table.branch_gone,
                TaskRefusal::Abandoned => table.abandoned,
                TaskRefusal::NoTitle => table.no_title,
                TaskRefusal::TitleTooLong => table.title_too_long,
                TaskRefusal::FolderInUse => table.folder_in_use,
                TaskRefusal::FolderInWay => table.folder_in_way,
                TaskRefusal::NoLead => table.no_lead,
                TaskRefusal::PullOpen => table.pull_open,
                TaskRefusal::NoBoard => table.no_board,
                TaskRefusal::Unknown => return None,
            }
        }
        Code::ChangedSinceSeen { what } => {
            let table = &errors.general.codes.changed_since_seen;
            match what {
                Some(ChangedSinceSeenWhat::Branch) => table.branch,
                Some(ChangedSinceSeenWhat::Folder) => table.folder,
                None => table.pull_request,
                Some(ChangedSinceSeenWhat::Unknown) => return None,
            }
        }
        Code::LaunchRefused {
            why,
            repository,
            repositories,
            task,
            runnable,
            worker,
            on,
            port,
        } => {
            let has: Vec<&str> = (repositories.iter().flatten().map(String::as_str)).collect();
            let of = Launch {
                repository: repository.as_deref().unwrap_or_default(),
                repositories: &has,
                in_task: *task == Some(true),
                runnable: runnable.as_deref().unwrap_or_default(),
                on: on.as_deref(),
                worker: worker.as_deref().unwrap_or_default(),
            };
            let table = &errors.work.launch_refused;
            return match why {
                LaunchRefusedWhy::NoRepositoryNamed => Some(table.no_repository_named(&of)),
                LaunchRefusedWhy::BranchInWorktree => Some(table.branch_in_worktree()),
                LaunchRefusedWhy::Aside => Some(table.aside()),
                LaunchRefusedWhy::TaskNotHere => Some(table.task_not_here()),
                LaunchRefusedWhy::RunnableGone => Some(table.runnable_gone()),
                LaunchRefusedWhy::TaskRepositoryNotHere => Some(table.task_repository_not_here()),
                LaunchRefusedWhy::NoWayToRun => Some(table.no_way_to_run(&of)),
                LaunchRefusedWhy::ProjectRemoved => Some(table.project_removed()),
                LaunchRefusedWhy::OtherRepository => Some(table.other_repository(&of)),
                LaunchRefusedWhy::WhichRepository => Some(table.which_repository(&of)),
                LaunchRefusedWhy::WhichRepositoryIn => Some(table.which_repository_in(&of)),
                LaunchRefusedWhy::PreviewStopped => Some(table.preview_stopped()),
                LaunchRefusedWhy::PreviewUnreached => {
                    Some(table.preview_unreached(port.unwrap_or_default() as f64))
                }
                LaunchRefusedWhy::WorkerTaken => Some(table.worker_taken(&of)),
                LaunchRefusedWhy::NoWorktreeForWorker => Some(table.no_worktree_for_worker()),
                LaunchRefusedWhy::ProjectOffComputer => Some(table.project_off_computer()),
                LaunchRefusedWhy::TaskOffComputer => Some(table.task_off_computer()),
                _ => None,
            };
        }
        Code::PresetRefused { why, name } => {
            let table = &errors.work.preset_refused;
            match why {
                PresetRefusedWhy::NothingKept => table.nothing_kept,
                PresetRefusedWhy::NameTaken => {
                    return Some(table.name_taken(name.as_deref().unwrap_or_default()));
                }
                PresetRefusedWhy::Unknown => return None,
            }
        }
        Code::RulesChanged => general.rules_changed,
        Code::DraftUntitled => general.draft_untitled,
        Code::RuleOnAnotherList {
            pattern,
            exact,
            list,
        } => match list {
            RuleOnAnotherListList::Unknown => return None,
            list => return Some(general.rule_on_another_list(pattern, list.as_str(), *exact)),
        },
        Code::DraftClosed { state } => {
            let table = &errors.host.draft_closed;
            match state {
                None => general.draft_closed,
                Some(DraftClosedState::Filed) => table.filed,
                Some(DraftClosedState::Discarded) => table.discarded,
                Some(DraftClosedState::Filing) => table.filing,
                Some(DraftClosedState::Unknown) => return None,
            }
        }
        Code::ChangesClosed { state } => {
            let table = &errors.host.changes_closed;
            match state {
                None => general.changes_closed,
                Some(ChangesClosedState::Applied) => table.applied,
                Some(ChangesClosedState::Discarded) => table.discarded,
                Some(ChangesClosedState::Applying) => table.applying,
                Some(ChangesClosedState::Unknown) => return None,
            }
        }
        Code::ReviewDraftClosed { state } => {
            let table = &errors.host.review_draft_closed;
            match state {
                None => general.review_draft_closed,
                Some(ReviewDraftClosedState::Posted) => table.posted,
                Some(ReviewDraftClosedState::Discarded) => table.discarded,
                Some(ReviewDraftClosedState::Posting) => table.posting,
                Some(ReviewDraftClosedState::Unknown) => return None,
            }
        }
        Code::ReviewDraftIncomplete { missing } => {
            let table = &errors.host.review_draft_incomplete;
            match missing {
                ReviewDraftIncompleteMissing::Verdict => table.verdict,
                ReviewDraftIncompleteMissing::Summary => table.summary,
                ReviewDraftIncompleteMissing::Comment => table.comment,
                ReviewDraftIncompleteMissing::Unknown => return None,
            }
        }
        Code::DraftChanged { what } => {
            let table = &general.draft_changed;
            match what {
                DraftChangedWhat::Review => table.review,
                DraftChangedWhat::Issue => table.issue,
                DraftChangedWhat::Automation => table.automation,
                DraftChangedWhat::Unknown => return None,
            }
        }
        Code::MergeReviewRefused { why } => {
            let table = &errors.work.merge_review_refused;
            match why {
                MergeReviewRefusedWhy::NoneWaiting => table.none_waiting,
                MergeReviewRefusedWhy::NoLead => table.no_lead,
                MergeReviewRefusedWhy::TaskGone => table.task_gone,
                MergeReviewRefusedWhy::NoReviewer => table.no_reviewer,
                MergeReviewRefusedWhy::SavedWaiting => table.saved_waiting,
                MergeReviewRefusedWhy::Merged => table.merged,
                MergeReviewRefusedWhy::Unknown => return None,
            }
        }
        Code::InstructionsRefused {
            why: InstructionsRefusedWhy::Long,
            most: Some(most),
        } => return Some(general.instructions_too_long(*most as f64)),
        _ => {
            return agent_words::code_words(code)
                .or_else(|| connection_words::code_words(code))
                .or_else(|| change_words::code_words(code))
                .or_else(|| session_words::code_words(code))
                .or_else(|| tool_words::code_words(code))
                .or_else(|| work_words::code_words(code))
                .or_else(|| reach_words::code_words(code));
        }
    };
    Some(said.to_owned())
}

/// What is said of a folder or a repository that can't be used as it is.
fn repository_words(code: &Code) -> Option<String> {
    let errors = words().errors;
    let general = errors.general.codes;
    match code {
        Code::FolderRefused {
            why,
            folder,
            r#in,
            count,
            names,
        } => {
            let names: Option<Vec<&str>> = names
                .as_ref()
                .map(|names| names.iter().map(String::as_str).collect());
            let of = Folder {
                folder,
                r#in: r#in.as_deref(),
                count: *count,
                names: names.as_deref(),
            };
            let table = &errors.project.folder_refused;
            Some(match why {
                FolderRefusal::Unreadable => table.unreadable(&of),
                FolderRefusal::TooWide => table.too_wide(&of),
                FolderRefusal::TooMany => table.too_many(&of),
                FolderRefusal::BrokenRepository => table.broken_repository(&of),
                FolderRefusal::RepositoriesInside => table.repositories_inside(&of),
                FolderRefusal::Taken => table.taken(&of),
                FolderRefusal::Unknown => return None,
            })
        }
        Code::RepositoryRefused { why, name, r#in } => {
            let table = &errors.project.repository_refused;
            let (name, within) = (name.as_deref(), r#in.as_deref());
            match why {
                RepositoryRefusedWhy::Taken => {
                    Some(table.taken(name.unwrap_or_default(), within.unwrap_or_default()))
                }
                RepositoryRefusedWhy::NoName => Some(table.no_name.to_owned()),
                RepositoryRefusedWhy::Unknown => None,
            }
        }
        Code::CloneRefused { why, remote, host } => {
            let table = &errors.project.clone_refused;
            let of = Remote { remote, host };
            Some(match why {
                CloneRefusal::Sso => table.sso(&of),
                CloneRefusal::NotFound => table.not_found(&of),
                CloneRefusal::Unreachable => table.unreachable(&of),
                CloneRefusal::Failed => table.failed(&of),
                CloneRefusal::Unknown => return None,
            })
        }
        Code::PublishRefused { why, remote, host } => {
            let table = &errors.project.publish_refused;
            let host = host.as_deref().unwrap_or_default();
            let of = Remote { remote, host };
            Some(match why {
                PublishRefusal::HasRemote => table.has_remote(&of),
                PublishRefusal::Taken => table.taken(&of),
                PublishRefusal::PushFailed => table.push_failed(&of),
                PublishRefusal::Unknown => return None,
            })
        }
        Code::BranchRefused {
            why,
            repository,
            branch,
            r#where,
            said,
        } => {
            let table = &errors.work.branch_refused;
            let of = Branch {
                repository: repository.as_deref().unwrap_or_default(),
                branch: branch.as_deref().unwrap_or_default(),
                r#where: r#where.as_deref().unwrap_or_default(),
                said: said.as_deref().unwrap_or_default(),
            };
            Some(match why {
                BranchRefusedWhy::NoClone => table.no_clone(&of),
                BranchRefusedWhy::BadName => table.bad_name(&of),
                BranchRefusedWhy::NotConnected => table.not_connected(&of),
                BranchRefusedWhy::Unreachable => table.unreachable(&of),
                BranchRefusedWhy::BranchesUnread => table.branches_unread(&of),
                BranchRefusedWhy::Unread => table.unread(&of),
                BranchRefusedWhy::NotTaken => table.not_taken(&of),
                BranchRefusedWhy::Unknown => return None,
            })
        }
        Code::NotARepository { path } => Some(general.not_a_repository(path)),
        Code::RepositoriesNeeded { unknown, choices } => {
            let table = &errors.project.repositories_needed;
            let unknown: Vec<&str> = unknown.iter().map(String::as_str).collect();
            let choices: Vec<&str> = choices.iter().map(String::as_str).collect();
            Some(if unknown.is_empty() {
                table.which(&choices)
            } else {
                table.no_such(&unknown, &choices)
            })
        }
        Code::BranchNotFound { repository, branch } => {
            Some(general.branch_not_found(repository, branch))
        }
        _ => None,
    }
}

/// The error of a code, by its name.
pub fn coded(code: &Code) -> Box<ApiError> {
    coded_as(code.tag(), code)
}

/// The error of a code, by the reason it had before codes (`codedError`).
pub fn coded_as(reason: &str, code: &Code) -> Box<ApiError> {
    coded_with(reason, code, None)
}

/// The error of a code, with what this workspace says of it where a client has no words of its own (`said`).
pub(crate) fn coded_with(reason: &str, code: &Code, said: Option<String>) -> Box<ApiError> {
    let message = code_words(code).or(said).unwrap_or_else(|| {
        tracing::error!(code = code.tag(), "A code has no words here yet");
        words().errors.general.unsaid.to_owned()
    });
    // The contract's own type of it: one that didn't read there would be said by its message.
    let said = serde_json::to_value(code).ok();
    // A folder, clone or publish refused says why beside its code too, for a client from before codes to offer what puts it right.
    // So does a merge that can't be, with what it is about, and a conversation another tool has open, whose it is.
    let (why, detail) = match code {
        Code::FolderRefused { why, .. } => (Some(why.as_str().to_owned()), None),
        Code::CloneRefused { why, .. } => (Some(why.as_str().to_owned()), None),
        Code::PublishRefused { why, .. } => (Some(why.as_str().to_owned()), None),
        Code::OpenElsewhere { agent } => (Some(agent.as_str().to_owned()), None),
        Code::CantMerge { why, detail, .. } => {
            (Some(why.as_str().to_owned()), Some(detail.clone()))
        }
        _ => (None, None),
    };
    Box::new(ApiError {
        why,
        detail,
        reason: reason.to_owned(),
        message,
        code: said.and_then(|code| serde_json::from_value(code).ok()),
        ..ApiError::default()
    })
}

/// What a message to a conversation another tool still has open says.
pub fn still_open(agent: Agent) -> Failure {
    let agent = match agent {
        Agent::ClaudeCode => OpenElsewhereAgent::ClaudeCode,
        Agent::Codex => OpenElsewhereAgent::Codex,
    };
    Failure::Fail(coded(&Code::OpenElsewhere { agent }))
}

/// What an act that wasn't done says, as the window gets it.
pub fn act_failed(tag: &'static str) -> impl Fn(ActError) -> Failure {
    move |error| match error {
        ActError::Refused(code) => Failure::Fail(coded(&code)),
        ActError::Called { reason, code } => Failure::Fail(coded_as(reason, &code)),
        ActError::Said { code, words } => Failure::Fail(coded_with(code.tag(), &code, Some(words))),
        ActError::Read(error) => read_failed(tag)(error),
        ActError::Write(WriteError::CommandIdReused { .. }) => {
            Failure::Fail(coded(&Code::CommandIdReused))
        }
        ActError::Write(error) => {
            tracing::warn!(call = tag, error = %error, "A call failed");
            let reason = match error {
                WriteError::Store(_) => "SqlError",
                WriteError::RowNotFound { .. } => "RowNotFound",
                WriteError::RevisionConflict { .. } => "RevisionConflict",
                _ => "Unknown",
            };
            ApiError::new(reason, UNSAID).into()
        }
    }
}

/// What something of a task's change that wasn't done says, as the window gets it: its code host's refusal, git's, or the
/// runtime's own.
pub fn change_failed(tag: &'static str) -> impl Fn(Failed) -> Failure {
    move |error| match error {
        Failed::Host(failed) => Failure::Fail(connector_failed(&failed)),
        Failed::Git(failed) => {
            tracing::warn!(call = tag, error = %failed, "Git didn't do what a call asked");
            Failure::Fail(git_failed(&failed))
        }
        Failed::Push(refused) => Failure::Fail(push_refused(&refused)),
        Failed::Refused(words) => ApiError::new("ToolRefused", words).into(),
        Failed::Unstarted(words) => ApiError::new("SessionFailed", &words).into(),
        Failed::Act(error) => act_failed(tag)(error),
    }
}

/// What went wrong with a change, in the words a call refused for it says: for a line in its task's thread.
pub fn change_said(failed: Failed) -> String {
    match change_failed("Ship")(failed) {
        Failure::Fail(error) => error.message.clone(),
        _ => UNSAID.to_owned(),
    }
}

/// A refusal's code in the words its call says, with no secret in them: for a task's card, or an agent's answer.
pub fn code_said(code: &Code) -> String {
    redacted(&coded(code).message)
}

/// A push refused: why, beside its code too, and all git said, for Details.
fn push_refused(refused: &PushRefused) -> Box<ApiError> {
    let code = change_words::push_refused(refused);
    let whose = match (refused.why, &refused.sign_in) {
        (PushRefusal::Forbidden | PushRefusal::Denied, Some(sign_in)) => {
            Some(change_words::sign_in_refused(refused, sign_in))
        }
        _ => None,
    };
    let mut error = coded_with(code.tag(), &code, whose);
    error.why = Some(refused.why.as_str().to_owned());
    let detail = Some(redacted(&refused.detail));
    error.detail = detail.filter(|detail| !detail.is_empty());
    error
}

/// What a skill's act that wasn't done says, as the window gets it: a refusal in the person's words, as a sentence; a store
/// that failed is in the log.
pub fn skill_act_failed(tag: &'static str) -> impl Fn(SkillActError) -> Failure {
    move |error| match error {
        SkillActError::Skill(SkillError::Refused(words)) => {
            let ends = words.ends_with(['.', '!', '?', '…']);
            let words = if ends { words } else { format!("{words}.") };
            ApiError::new("SkillRefused", &words).into()
        }
        SkillActError::Skill(SkillError::Store(failed)) => {
            tracing::warn!(call = tag, error = %failed, "A call failed");
            ApiError::new("SkillStoreFailed", UNSAID).into()
        }
        SkillActError::Act(error) => act_failed(tag)(error),
    }
}

/// What something of who reaches the workspace that wasn't done says, as the window gets it.
pub fn reach_failed(tag: &'static str) -> impl Fn(ReachError) -> Failure {
    move |error| match error {
        ReachError::Refused { reason, code } => Failure::Fail(coded_as(reason, &code)),
        ReachError::Ruled(refusal, call) => Failure::Fail(refusal.error(&call)),
        ReachError::Lacks(call) => {
            let mut error = coded(&Code::WorkspaceLacks { call: call.clone() });
            error.detail = Some(call);
            Failure::Fail(error)
        }
        ReachError::Failed => Failure::Fail(coded(&Code::RequestFailed)),
        ReachError::PortTaken(port) => {
            let why = PhonesRefusedWhy::PortTaken;
            let said = words().main.processes.phones.port_taken(port.into());
            let code = Code::PhonesRefused { why };
            Failure::Fail(coded_with("PhonesCantReach", &code, Some(said)))
        }
        ReachError::Act(error) => act_failed(tag)(error),
    }
}

/// What Althar Cloud refused, or couldn't be asked, as the window says it: why in its code.
pub fn cloud_refused(refusal: CloudRefusal) -> Failure {
    let CloudRefusal { why, handle } = refusal;
    Failure::Fail(coded(&Code::CloudRefused { why, handle }))
}

/// What a client that may ask nothing any more is refused each call with.
pub fn client_refused(error: ReachError) -> Box<ApiError> {
    match reach_failed("the client's check")(error) {
        Failure::Fail(error) => error,
        Failure::Die(_) => coded(&Code::RequestFailed),
    }
}

/// What a service's refusal says, for the window to say it where it happened.
fn connector_failed(failed: &ConnectorFailed) -> Box<ApiError> {
    let mut error = coded(&service_failed(failed));
    error.why = Some(failed.reason.as_str().to_owned());
    error
}

/// What something of a connection that didn't happen says, as the window gets it. One there are no words for is in the
/// log too, by the call it failed; none of it holds a token.
pub fn connection_failed(tag: &'static str) -> impl Fn(ConnectionError) -> Failure {
    move |error| {
        let unsaid = |reason: &str| {
            tracing::warn!(call = tag, error = %error, "A call failed");
            ApiError::new(reason, UNSAID).into()
        };
        Failure::Fail(match &error {
            ConnectionError::Failed(failed) => connector_failed(failed),
            ConnectionError::Refused { code, detail } => {
                let mut error = coded(code);
                error.detail.clone_from(detail);
                error
            }
            ConnectionError::Secrets(away) if away.keyring && !away.reason.is_empty() => {
                ApiError::new("SecretsUnavailable", &away.reason)
            }
            ConnectionError::Secrets(_) => return unsaid("SecretsUnavailable"),
            ConnectionError::NotConnected { product } => coded(&Code::NotConnected {
                service: product_info(product).map(|info| info.name.to_owned()),
            }),
            ConnectionError::CliSignedOut { tool, host } => {
                let said = format!("{tool} isn't signed in to {host} on {}.", this_device());
                coded_with("CliSignedOut", &Code::CliSignedOut, Some(said))
            }
            ConnectionError::CliUnanswered(of) => coded(&Code::CliUnanswered {
                tool: of.tool.to_string(),
            }),
            ConnectionError::CliElsewhere { tool, address } => coded(&Code::CliElsewhere {
                tool: tool.to_string(),
                address: address.clone(),
            }),
            ConnectionError::OtherAccount(of) => coded(&Code::OtherAccount {
                login: of.login.clone(),
                expected: of.expected.clone(),
            }),
            ConnectionError::SignInUnavailable { .. } => return unsaid("SignInUnavailable"),
            ConnectionError::WouldLoseReach(_) => return unsaid("WouldLoseReach"),
            ConnectionError::Ended(_) => return unsaid("SignInEnded"),
            ConnectionError::NoToken(_) => return unsaid("NoToken"),
            ConnectionError::MovedOn => return unsaid("MovedOn"),
            ConnectionError::NoRandom | ConnectionError::Stopping => return unsaid("Unknown"),
            ConnectionError::Act(_) => {
                let ConnectionError::Act(error) = error else {
                    unreachable!("matched so")
                };
                return act_failed(tag)(error);
            }
        })
    }
}

/// A code as the contract writes it; none for one this release doesn't know, which can't be sent.
fn code_text(code: &ErrorCode) -> Option<String> {
    let said = serde_json::to_value(code).ok()?;
    serde_json::to_string(&serde_json::from_value::<Code>(said).ok()?).ok()
}

/// An error as a command's receipt keeps it: the contract's JSON of it, its fields in the TypeScript's order.
pub fn error_text(error: &ApiError) -> String {
    let code = error.code.as_ref().and_then(code_text);
    let text = |text: &str| Value::from(text).to_string();
    let number = |number: i64| number.to_string();
    let fields = [
        ("_tag", Some(text("ApiError"))),
        ("reason", Some(text(&error.reason))),
        ("message", Some(text(&error.message))),
        ("why", error.why.as_deref().map(text)),
        ("detail", error.detail.as_deref().map(text)),
        ("clientVersion", error.client_version.map(number)),
        ("runtimeVersion", error.runtime_version.map(number)),
        ("code", code),
    ];
    let said: Vec<String> = (fields.into_iter())
        .filter_map(|(name, value)| value.map(|value| format!("\"{name}\":{value}")))
        .collect();
    format!("{{{}}}", said.join(","))
}

/// An error a receipt kept, without its code where a newer runtime's is one this release doesn't know (`sendable`); that
/// it wasn't recorded, where it doesn't read.
pub fn error_of_text(text: &str) -> Box<ApiError> {
    let Ok(mut error) = serde_json::from_str::<Box<ApiError>>(text) else {
        let why = CommandRefusedWhy::Unrecorded;
        return coded_as("CommandUnavailable", &Code::CommandRefused { why });
    };
    error.code = (error.code.take()).filter(|code| code_text(code).is_some());
    error
}
