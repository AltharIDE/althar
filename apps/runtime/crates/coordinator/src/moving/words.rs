//! What a move of a task says: to the agent that asked it, and in the lines both threads carry (`DID`, `DID_HERE`, `cantMerge`,
//! `pushRefused` and `quoted`, packages/runtime/src/coordinator/taskActions.ts).

use althar_kit::errors::{MergeRefusal, PushRefusal};
use althar_kit::js;
use althar_rt_workflow::failed::PushRefused;

use super::TaskMove;

impl TaskMove {
    /// What it did, as a line says it of the task.
    pub fn did(self, task: &str) -> String {
        match self {
            Self::Stop => format!("Stopped {task}"),
            Self::StopTurn => format!("Stopped the lead’s turn on {task}"),
            Self::Hold => format!("Held {task}"),
            Self::Restart => format!("Restarted {task}"),
            Self::Done => format!("Marked {task} done"),
            Self::Keep => format!("Kept {task} for later"),
            Self::Discard => format!("Discarded {task}"),
            Self::MergeHere => format!("Accepted {task}, merging it here"),
            Self::PushHere => format!("Pushed what {task} merged here"),
            Self::AsIs => format!("Accepted {task} as it is"),
            Self::SkipReview => format!("Skipped the review of {task}"),
            Self::Again => format!("Tried the stuck step of {task} again"),
            Self::HandOn => format!("Handed on the stuck step of {task}"),
        }
    }

    /// The same, in the task's own thread.
    pub fn did_here(self) -> &'static str {
        match self {
            Self::Stop => "stopped this task",
            Self::StopTurn => "stopped its lead’s turn",
            Self::Hold => "held this task’s plan",
            Self::Restart => "restarted this task",
            Self::Done => "marked this task done",
            Self::Keep => "kept this task for later",
            Self::Discard => "discarded this task",
            Self::MergeHere => "accepted this task, merging it here",
            Self::PushHere => "pushed what this task merged here",
            Self::AsIs => "accepted this task as it is",
            Self::SkipReview => "skipped this task’s review",
            Self::Again => "tried the stuck step again",
            Self::HandOn => "handed the stuck step on",
        }
    }
}

/// Why a task's branch can't merge here, as its code has it.
pub struct CantMerge<'a> {
    pub why: MergeRefusal,
    pub into: Option<&'a str>,
    pub files: &'a [String],
    pub detail: &'a str,
    pub change: Option<&'a str>,
}

/// The same, as the card's Accept says it.
pub fn cant_merge(slug: &str, error: &CantMerge<'_>) -> String {
    let into = error.into.unwrap_or("its default branch");
    let detail = error.detail;
    let files = match error.files {
        [] => String::new(),
        files => format!(" ({})", files.join(", ")),
    };
    match error.why {
        MergeRefusal::PullRequest => format!(
            "{slug} has a pull request for each repository: merge_pull_request merges it, and the task settles once it has."
        ),
        MergeRefusal::Settled => format!("{slug} is settled already."),
        MergeRefusal::Changed => format!(
            "{slug}’s branch isn’t at the head you read any more: read_task again, and tell the person what changed before merging what nobody saw."
        ),
        MergeRefusal::Conflicts => format!(
            "{slug} conflicts with {into}{files}. Its lead can resolve it: tell the person."
        ),
        MergeRefusal::Resolving => format!(
            "{slug} conflicts with {into}{files}, and its lead is resolving it: accept it again once it has."
        ),
        MergeRefusal::Busy | MergeRefusal::Untracked => format!(
            "{into} is checked out in {detail} with changes in the way{files}. The person commits or puts them aside first."
        ),
        MergeRefusal::Submodule => {
            format!("A submodule the merge moves has changes in the way in {detail}{files}.")
        }
        MergeRefusal::Unreadable => format!("Althar couldn’t read a checkout: {detail}"),
        MergeRefusal::Moved => {
            format!("{detail} moved while it merged: nothing was merged. Accept it again.")
        }
        MergeRefusal::Missing => format!("{slug} has no {detail} here to merge into."),
        MergeRefusal::Nothing => {
            format!("{slug} has nothing to merge: its work is already in {into}.")
        }
        MergeRefusal::Astray => format!(
            "{} goes into {detail} on its host, not {into}, so its work would go nowhere. It is pointed at {into} there first, then merged.",
            error.change.unwrap_or("Its pull request")
        ),
        // Never this runtime's own.
        MergeRefusal::Unknown => format!("{slug} can’t be merged here."),
    }
}

/// Why a push didn't go, as the card's Push says it.
pub fn push_refused(error: &PushRefused) -> String {
    let remote = &error.remote;
    if error.why == PushRefusal::Behind {
        return format!(
            "{remote} has commits this Mac doesn’t: nothing was pushed, and nothing is forced. The person pulls first."
        );
    }
    let said = error.said.as_ref().map(|said| format!(": {said}"));
    format!(
        "{remote} didn’t take the push ({}){}. Nothing is forced.",
        error.why.as_str(),
        said.unwrap_or_default()
    )
}

/// Why a card's push isn't made: what merged here has commits the card didn't show, or it names none.
pub fn push_moved(slug: &str) -> String {
    format!(
        "The branch {slug} merged into here isn’t at a commit this card shows: nothing was pushed. Push it from the task’s card, which shows it as it is now."
    )
}

/// Why a card's restart isn't made: its task's plan is another than the one the card asked to start.
pub fn plan_moved(slug: &str) -> String {
    format!(
        "{slug}’s plan changed since this card was made: nothing was started. Start it from the task’s card, which shows its plan as it is now."
    )
}

/// The person's words as a line quotes them: one line, and not too long.
pub fn quoted(words: &str) -> String {
    let parts: Vec<&str> = (words.split(js::is_space))
        .filter(|part| !part.is_empty())
        .collect();
    let line = parts.join(" ");
    if js::length(&line) > 140 {
        format!("“{}…”", js::slice_to(&line, 139))
    } else {
        format!("“{line}”")
    }
}

/// Each once, in the order they came.
pub(super) fn each_once(words: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for one in words {
        if !all.contains(&one) {
            all.push(one);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(
        why: MergeRefusal,
        into: Option<&str>,
        files: &[&str],
        change: Option<&str>,
    ) -> String {
        let files: Vec<String> = files.iter().map(ToString::to_string).collect();
        let error = CantMerge {
            why,
            into,
            files: &files,
            detail: "the checkout",
            change,
        };
        cant_merge("fix-it", &error)
    }

    fn push(why: PushRefusal, said: Option<&str>) -> String {
        push_refused(&PushRefused {
            why,
            remote: "origin/main".to_owned(),
            said: said.map(str::to_owned),
            host: None,
            detail: String::new(),
            sign_in: None,
        })
    }

    #[test]
    fn each_reason_a_branch_cant_merge_here_is_said() {
        let plain = |why| merge(why, None, &[], None);
        let main = Some("main");
        assert!(plain(MergeRefusal::PullRequest).contains("merge_pull_request merges it"));
        assert_eq!(plain(MergeRefusal::Settled), "fix-it is settled already.");
        assert!(plain(MergeRefusal::Changed).contains("isn’t at the head you read"));
        assert_eq!(
            merge(MergeRefusal::Conflicts, main, &["a.ts", "b.ts"], None),
            "fix-it conflicts with main (a.ts, b.ts). Its lead can resolve it: tell the person."
        );
        assert!(
            plain(MergeRefusal::Resolving).starts_with(
                "fix-it conflicts with its default branch, and its lead is resolving it"
            )
        );
        assert!(plain(MergeRefusal::Busy).starts_with(
            "its default branch is checked out in the checkout with changes in the way."
        ));
        assert!(
            merge(MergeRefusal::Untracked, None, &["x"], None).contains("changes in the way (x)")
        );
        assert!(plain(MergeRefusal::Submodule).starts_with("A submodule the merge moves"));
        let unread = "Althar couldn’t read a checkout: the checkout";
        assert_eq!(plain(MergeRefusal::Unreadable), unread);
        assert!(plain(MergeRefusal::Moved).contains("moved while it merged: nothing was merged"));
        let missing = "fix-it has no the checkout here to merge into.";
        assert_eq!(plain(MergeRefusal::Missing), missing);
        assert_eq!(
            merge(MergeRefusal::Nothing, main, &[], None),
            "fix-it has nothing to merge: its work is already in main."
        );
        assert!(
            merge(MergeRefusal::Astray, main, &[], Some("PR #2"))
                .starts_with("PR #2 goes into the checkout on its host, not main")
        );
        assert!(plain(MergeRefusal::Astray).starts_with(
            "Its pull request goes into the checkout on its host, not its default branch"
        ));
    }

    #[test]
    fn each_reason_a_push_is_refused_is_said() {
        assert!(
            push(PushRefusal::Behind, None).starts_with("origin/main has commits this Mac doesn’t")
        );
        assert_eq!(
            push(PushRefusal::Refused, Some("hook said no")),
            "origin/main didn’t take the push (refused): hook said no. Nothing is forced."
        );
        assert_eq!(
            push(PushRefusal::Denied, None),
            "origin/main didn’t take the push (denied). Nothing is forced."
        );
    }

    #[test]
    fn the_person_is_quoted_in_one_line_cut_short_past_140_characters() {
        assert_eq!(quoted("  stop\n the   task "), "“stop the task”");
        let long = quoted(&"a".repeat(200));
        assert_eq!(js::length(&long), 142);
        assert!(long.ends_with("…”"));
    }
}
