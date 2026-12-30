//! What is said where something asked of an agent at work, or of what is sent it, is refused (`codeWords`,
//! packages/contracts/src/words/errorWords.ts).

use althar_kit::attachments::{FILE_BYTES, FOLDER_ENTRIES, MESSAGE_BYTES, MESSAGE_FILES};
use althar_kit::errors::{
    ErrorCode as Code, FileRefusal, GoalRefusedWhy, ImageRefusal, PersonRequiredWhy, UndoRefusedWhy,
};
use althar_rt_sessions::goals::GOAL_LENGTH;
use althar_rt_sessions::input::images::{IMAGE_BYTES, MESSAGE_IMAGES};
use althar_words::args::{Image, Sent};
use althar_words::words;

const MB: f64 = 1024.0 * 1024.0;

/// The words of such a code; none for any other.
pub fn code_words(code: &Code) -> Option<String> {
    let errors = words().errors;
    let general = errors.general.codes;
    let said = match code {
        Code::SessionRunning => general.session_running,
        Code::NoSession => general.no_session,
        Code::RetryRefused => general.retry_refused,
        Code::AlreadyDelivered => general.already_delivered,
        Code::AttentionClosed => general.attention_closed,
        Code::QuestionUnanswered => general.question_unanswered,
        Code::AlwaysNotOffered => general.always_not_offered,
        Code::NothingToWaitFor => general.nothing_to_wait_for,
        Code::CoordinatorUnavailable { name } => {
            return Some(general.coordinator_unavailable(name));
        }
        Code::PersonRequired { why } => match why {
            PersonRequiredWhy::Socket => general.person_required.socket,
            PersonRequiredWhy::Trackers => general.person_required.trackers,
            PersonRequiredWhy::Unknown => return None,
        },
        Code::ImageRefused { why, name } => {
            let of = Image {
                name: name.as_deref(),
                mb: IMAGE_BYTES as f64 / MB,
                count: MESSAGE_IMAGES as f64,
            };
            let table = &errors.project.image_refused;
            return match why {
                ImageRefusal::Unsupported => Some(table.unsupported(&of)),
                ImageRefusal::TooLarge => Some(table.too_large(&of)),
                ImageRefusal::TooMany => Some(table.too_many(&of)),
                ImageRefusal::Missing => Some(table.missing(&of)),
                ImageRefusal::Unkept => Some(table.unkept()),
                ImageRefusal::Unknown => None,
            };
        }
        Code::FileRefused { why, name } => {
            let of = Sent {
                name: name.as_deref(),
                mb: FILE_BYTES as f64 / MB,
                entries: FOLDER_ENTRIES as f64,
                count: MESSAGE_FILES as f64,
                total: MESSAGE_BYTES as f64 / MB,
            };
            let table = &errors.project.file_refused;
            return match why {
                FileRefusal::TooLarge => Some(table.too_large(&of)),
                FileRefusal::TooManyFiles => Some(table.too_many_files(&of)),
                FileRefusal::TooMany => Some(table.too_many(&of)),
                FileRefusal::TooMuch => Some(table.too_much(&of)),
                FileRefusal::Unreadable => Some(table.unreadable(&of)),
                FileRefusal::Missing => Some(table.missing(&of)),
                FileRefusal::Nowhere => Some(table.nowhere()),
                FileRefusal::Gone => Some(table.gone()),
                FileRefusal::InWay => Some(table.in_way()),
                FileRefusal::Unknown => None,
            };
        }
        Code::GoalRefused { why } => return goal_refused(*why),
        Code::UndoRefused { why, files } => return undo_refused(*why, files),
        _ => return None,
    };
    Some(said.to_owned())
}

fn goal_refused(why: GoalRefusedWhy) -> Option<String> {
    let said = words().errors.workspace.goal_refused;
    let said = match why {
        GoalRefusedWhy::NotTask => said.not_task,
        GoalRefusedWhy::Length => return Some(said.length(GOAL_LENGTH as f64)),
        GoalRefusedWhy::Closed => said.closed,
        GoalRefusedWhy::Attachments => said.attachments,
        GoalRefusedWhy::Unknown => return None,
    };
    Some(said.to_owned())
}

/// Why a turn isn't undone, with the files it concerns after it.
fn undo_refused(why: UndoRefusedWhy, files: &[String]) -> Option<String> {
    let work = words().errors.work;
    let said = work.undo_refused;
    let said = match why {
        UndoRefusedWhy::StopFirst => said.stop_first,
        UndoRefusedWhy::NotUndoable => said.not_undoable,
        UndoRefusedWhy::Busy => said.busy,
        UndoRefusedWhy::SharedFolder => said.shared_folder,
        UndoRefusedWhy::Unread => said.unread,
        UndoRefusedWhy::NoCheckpoint => said.no_checkpoint,
        UndoRefusedWhy::IncompleteCheckpoint => said.incomplete_checkpoint,
        UndoRefusedWhy::FoldersMoved => said.folders_moved,
        UndoRefusedWhy::EditedBetween => said.edited_between,
        UndoRefusedWhy::Changed => said.changed,
        UndoRefusedWhy::Outside => said.outside,
        UndoRefusedWhy::FolderChanged => said.folder_changed,
        UndoRefusedWhy::FileChanged => said.file_changed,
        UndoRefusedWhy::Unchecked => said.unchecked,
        UndoRefusedWhy::BranchChanged => said.branch_changed,
        UndoRefusedWhy::Edited => said.edited,
        UndoRefusedWhy::Staged => said.staged,
        UndoRefusedWhy::Link => said.link,
        UndoRefusedWhy::Unrestored => said.unrestored,
        UndoRefusedWhy::InterruptedBranch => said.interrupted_branch,
        UndoRefusedWhy::InterruptedFiles => said.interrupted_files,
        UndoRefusedWhy::Unknown => return None,
    };
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    Some(work.undo_files(said, &files))
}
