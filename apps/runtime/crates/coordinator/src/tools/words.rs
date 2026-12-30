//! What the person said in the turn an agent calls a tool from (`personsWords`, packages/runtime/src/coordinator/
//! taskActions.ts; `asksForReview` and `notAReview`, coordinator.ts).

use std::sync::LazyLock;

use althar_kit::js::pattern::Pattern;
use althar_record::rusqlite::{Connection, params_from_iter};
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;

use super::Parts;

/// "review", as a word.
static REVIEW: LazyLock<Pattern> = LazyLock::new(|| Pattern::any_case(r"\breview(?:s|ing)?\b"));

/// What comes before it where they want none.
static WITHOUT: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::any_case(r"\b(?:no|without|skip|skipping|skip the|needs no|without a)[\s-]+$")
});

/// What comes after it where it is something of a review, which is work.
static OF_ONE: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::any_case(r"^\s+(?:comments?|feedback|findings|threads?|notes|needed)")
});

/// A pull request named by its link or its number.
static NAMED: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::any_case(
        r"\/(?:pull|pulls|merge_requests|pull-requests)\/\d+|(?:^|[\s(])(?:#|PR\s*#?|MR\s*!?|!)\d+\b",
    )
});

/// Whether the person's words ask for a pull request to be reviewed: "review" (not its comments or findings, which are work
/// on it) beside a pull request named by its link or its number. Such a request is a review task's, read only and drafted
/// to post from its card (review_pull_request), never a task of work.
pub fn asks_for_review(words: &str) -> bool {
    let mut from = 0;
    while let Some((start, end)) = REVIEW.find(&words[from..]) {
        let (before, after) = (&words[..from + start], &words[from + end..]);
        if !WITHOUT.test(before) && !OF_ONE.test(after) {
            return NAMED.test(words);
        }
        from += end;
    }
    false
}

/// The person's latest message in the live turn, from the window or a paired device, as the tool server read the turn:
/// their word for what the coordinator or a lead works out from it. None where the turn has none: news, a lead or Althar
/// started it, or a socket's message.
pub fn persons_words(
    connection: &Connection,
    access: &Access,
) -> Result<Option<String>, ReadError> {
    let turn = access
        .turn
        .as_ref()
        .filter(|turn| access.role != Role::Reviewer && turn.by_person && turn.id.is_some());
    let Some(turn) = turn.filter(|turn| !turn.messages.is_empty()) else {
        return Ok(None);
    };
    let marks = vec!["?"; turn.messages.len()].join(", ");
    let latest = format!(
        "SELECT body FROM user_inputs WHERE id IN ({marks}) ORDER BY sequence DESC LIMIT 1"
    );
    first(
        connection,
        &latest,
        params_from_iter(&turn.messages),
        |row| row.get(0),
    )
}

impl Parts {
    /// The person asked, in the words that started this turn, for a pull request to be reviewed: that is
    /// review_pull_request's, whose lead reads it read only and drafts a review the person posts from its card. A task of
    /// work, started or drafted instead, would review it with nothing to post (work on a pull request names it:
    /// draft_task's pull_request).
    pub(super) async fn not_a_review(&self, access: &Access) -> Result<(), Failure> {
        let of = access.clone();
        let said = self.read(move |connection| persons_words(connection, &of));
        match said.await? {
            Some(said) if asks_for_review(&said) => Err(Failure::Refused(
                "The person asked for a pull request to be reviewed: plan that with review_pull_request, whose lead reads it read only and drafts a review they post from its card. A task of work is for changing code; one that works on a pull request, such as answering its review, is draft_task with its pull_request.".to_owned(),
            )),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// Every request of packages/runtime/tests/coordinator/askedReviewVectors.test.ts read as the TypeScript reads it.
    #[test]
    fn a_review_is_asked_for_where_the_typescript_says_so() {
        let cases = include_str!("../../tests/vectors/askedReview.json");
        let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
        for asked in [true, false] {
            assert!(cases.iter().filter(|case| case["output"] == asked).count() > 50);
        }
        for case in &cases {
            let said = case["input"].as_str().unwrap();
            assert_eq!(asks_for_review(said), case["output"], "{said:?}");
        }
    }
}
