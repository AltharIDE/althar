//! `foundations/vocabularyText.ts`: the words for the vocabularies more than one component offers as a choice (the
//! project's rules, the plan's last step, a review's reach) and for those more than one shows (where a task stands,
//! and the board's lanes). One table each, so a setting reads the same wherever it is changed, and a task the same on
//! every card. From the locale's words (`althar_words`), read when asked.

use althar_words::{
    types::{ChoiceWords, KitFoundationsFindingsReachAll, KitFoundationsTaskEndDraft},
    words,
};
use gpui_kit::SharedString;

use super::{
    device::device,
    vocabulary::{
        BlockerStands, BoardLane, FindingsReach, LimitPolicy, PermissionPolicy, RepositoryRole,
        TaskEnd, TaskStatus,
    },
};

/// A choice's words that also has a short name: its title, what choosing it means in a line, and the name a summary
/// says it by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortChoiceWords {
    pub title: SharedString,
    pub note: SharedString,
    pub short: SharedString,
}

impl From<&'static KitFoundationsTaskEndDraft> for ShortChoiceWords {
    fn from(words: &'static KitFoundationsTaskEndDraft) -> ShortChoiceWords {
        ShortChoiceWords {
            title: words.title.into(),
            note: words.note.into(),
            short: words.short.into(),
        }
    }
}

/// How a project's agents ask before they act.
pub fn permission_policy_text(policy: PermissionPolicy) -> &'static ChoiceWords {
    let t = &words().kit.foundations.permission_policy;
    match policy {
        PermissionPolicy::Rules => &t.rules,
        PermissionPolicy::Coordinator => &t.coordinator,
        PermissionPolicy::AllowAll => &t.all,
        PermissionPolicy::Ask => &t.ask,
    }
}

/// How review findings reach you.
pub fn findings_reach_text(reach: FindingsReach) -> &'static KitFoundationsFindingsReachAll {
    let t = &words().kit.foundations.findings_reach;
    match reach {
        FindingsReach::Stuck => &t.stuck,
        FindingsReach::All => &t.all,
        FindingsReach::Learn => &t.learn,
    }
}

/// How a task ends: keeping it here names this computer.
pub fn task_end_text(end: TaskEnd) -> ShortChoiceWords {
    let t = &words().kit.foundations;
    match end {
        TaskEnd::DraftPr => (&t.task_end.draft).into(),
        TaskEnd::ReadyPr => (&t.task_end.ready).into(),
        TaskEnd::PushOnly => (&t.task_end.none).into(),
        TaskEnd::KeepHere => {
            let here = t.task_kept_here(device().this);
            ShortChoiceWords {
                title: here.title.into(),
                note: here.note.into(),
                short: here.short.into(),
            }
        }
    }
}

/// What a usage limit does to work.
pub fn limit_policy_text(policy: LimitPolicy) -> &'static ChoiceWords {
    let t = &words().kit.foundations.limit_policy;
    match policy {
        LimitPolicy::Move => &t.r#move,
        LimitPolicy::Wait => &t.wait,
        LimitPolicy::Ask => &t.ask,
    }
}

/// A repository's role, as a choice names it.
pub fn repository_role_text(role: RepositoryRole) -> &'static str {
    let t = &words().kit.foundations.repository_role;
    match role {
        RepositoryRole::Service => t.service,
        RepositoryRole::Frontend => t.frontend,
        RepositoryRole::Infrastructure => t.infrastructure,
        RepositoryRole::Library => t.library,
        RepositoryRole::Docs => t.docs,
        RepositoryRole::Other => t.other,
    }
}

/// How a task another waits for stands, in a word or two, as a row's end says it: In review.
pub fn blocker_stands_text(stands: BlockerStands) -> &'static str {
    let t = &words().kit.foundations.blocker_stands;
    match stands {
        BlockerStands::Planned => t.planned,
        BlockerStands::Working => t.working,
        BlockerStands::Stuck => t.stuck,
        BlockerStands::Review => t.review,
        BlockerStands::Merged => t.merged,
        BlockerStands::Abandoned => t.abandoned,
    }
}

/// Where a task stands, in a word, as its card says it (docs/glossary.md): Needs you, never Waiting on you, which names
/// a stuck lead's call alone. Every card reads it here.
pub fn task_status_text(status: TaskStatus) -> &'static str {
    let t = &words().kit.foundations.task_status;
    match status {
        TaskStatus::Running => t.running,
        TaskStatus::Yours => t.you,
        TaskStatus::Done => t.done,
        TaskStatus::Paused => t.paused,
        TaskStatus::Queued => t.queued,
        TaskStatus::Stopped => t.stopped,
    }
}

/// Stopped, on the kit's own cards, says whose stop it was, as `TaskStatus::Stopped` is yours; the app's say Stopped,
/// and who stopped it under the title.
pub fn stopped_by_you() -> &'static str {
    words().kit.foundations.stopped_by_you
}

/// The board's lanes by name. Running and Needs you are the words of the tasks in them.
pub fn board_lane_text(lane: BoardLane) -> &'static str {
    let t = &words().kit.foundations.board_lane;
    match lane {
        BoardLane::Next => t.next,
        BoardLane::Running => t.running,
        BoardLane::Yours => t.you,
        BoardLane::Settled => t.settled,
    }
}

/// statusWords.test.ts: the words a task's status and the board's lanes are said in.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn say_every_status_and_name_every_lane_in_a_word() {
        for status in TaskStatus::ALL {
            assert!(!task_status_text(status).trim().is_empty(), "{status:?}");
        }
        for lane in BoardLane::ALL {
            assert!(!board_lane_text(lane).trim().is_empty(), "{lane:?}");
        }
    }

    #[test]
    fn say_needs_you_of_a_task_that_needs_you_as_its_lane_is_named() {
        assert_eq!(task_status_text(TaskStatus::Yours), "Needs you");
        assert_eq!(board_lane_text(BoardLane::Yours), "Needs you");
    }

    #[test]
    fn name_the_running_lane_by_its_tasks_word_and_say_whose_a_stop_was() {
        assert_eq!(
            board_lane_text(BoardLane::Running),
            task_status_text(TaskStatus::Running)
        );
        assert_eq!(stopped_by_you(), "Stopped by you");
    }

    #[test]
    fn every_choice_has_its_words() {
        for policy in PermissionPolicy::ALL {
            assert!(!permission_policy_text(policy).title.is_empty());
        }
        for reach in FindingsReach::ALL {
            assert!(!findings_reach_text(reach).short.is_empty());
        }
        for end in TaskEnd::ALL {
            assert!(!task_end_text(end).short.is_empty());
        }
        for policy in LimitPolicy::ALL {
            assert!(!limit_policy_text(policy).note.is_empty());
        }
        for role in RepositoryRole::ALL {
            assert!(!repository_role_text(role).is_empty());
        }
        for stands in BlockerStands::ALL {
            assert!(!blocker_stands_text(stands).is_empty());
        }
    }
}
