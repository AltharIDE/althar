//! Accepting a task, as its card's Accept does, and pushing what it merged here: on the person's word only (ADR-097;
//! packages/runtime/src/coordinator/taskActions.ts, `accept`).

use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::acting::Asked;
use super::planner::{Planner, Planning, text};
use crate::moving::{Given, Here, OpenChange, TaskMove};

/// Whether it reads as a commit's hash, whole or cut short.
pub(super) fn is_commit(words: &str) -> bool {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    (7..=64).contains(&words.len()) && words.bytes().all(hex)
}

/// The heads a call names, by their repositories' slugs: those of `heads`, or `head` for the one repository it has.
fn heads_of(given: &Json, here: &[Here]) -> Vec<(String, String)> {
    if let Some(heads) = given.field("heads").and_then(Json::array) {
        let head = |head: &Json| {
            let of = |name| text(head, name).unwrap_or_default().to_owned();
            (of("repository"), of("head"))
        };
        return heads.iter().map(head).collect();
    }
    match (text(given, "head"), here) {
        (Some(head), [one]) => vec![(one.slug.clone(), head.to_owned())],
        _ => Vec::new(),
    }
}

/// How the work already in pull requests merges.
fn via_pull_request(open: &[OpenChange]) -> String {
    let one = |change: &OpenChange| {
        let head = change.head.as_deref();
        format!(
            "{}{} merges with merge_pull_request, its link and that head, on the person’s message; the task settles as done once it has merged, with no settle_task after.",
            change.url,
            head.map(|head| format!(" (at {head})")).unwrap_or_default()
        )
    };
    let all: Vec<String> = open.iter().map(one).collect();
    all.join(" ")
}

impl Planner {
    /// One that isn't a change is marked done; one with no pull request merges here, up to the heads the coordinator read, and
    /// settles. One whose work is all in pull requests is merged with merge_pull_request, which settles it once it merges.
    async fn accepts(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let named = text(given, "task").unwrap_or_default();
        let task = self.task_of(access, named).await?;
        let slug = &task.slug;
        let word = Some(text(given, "message"));
        let failed = |error| self.failed(error);
        if !self.moves.kind(&task.id).await.map_err(failed)?.change {
            let with = Asked {
                word,
                ..Asked::default()
            };
            return self.acts(access, &task, TaskMove::Done, with).await;
        }
        let open = self.moves.open_changes(&task.id).await.map_err(failed)?;
        let here = self.moves.here(&task.id).await.map_err(failed)?;
        let via = via_pull_request(&open);
        if here.is_empty() {
            return Ok(match open.is_empty() {
                false => format!("Nothing changed: {slug}’s work is in its pull request. {via}"),
                true => format!("Nothing changed: {slug} has no branch here with work to merge."),
            });
        }
        let unread = here.iter().filter(|one| one.head.is_none());
        let unread: Vec<&str> = unread.map(|one| one.name.as_str()).collect();
        if !unread.is_empty() {
            return Err(Failure::Refused(format!(
                "Althar couldn’t read {}’s branch for {slug}: nothing can be merged.",
                unread.join(" and ")
            )));
        }
        let now = here.iter().map(|one| {
            let head = one.head.as_deref().unwrap_or_default();
            format!("{} at {head}", one.slug)
        });
        let now = now.collect::<Vec<_>>().join(", ");
        let heads = heads_of(given, &here);
        let named = |one: &Here| heads.iter().any(|(slug, _)| *slug == one.slug);
        if heads.is_empty() || !here.iter().all(named) {
            return Err(Failure::Refused(format!(
                "Name the head you read for each repository (head, or heads for several), so what is merged is what the person saw: {slug} is at {now} now. read_task shows it."
            )));
        }
        if !heads.iter().all(|(_, head)| is_commit(head)) {
            return Err(Failure::Refused(format!(
                "A head is a commit’s hash: {slug} is at {now} now."
            )));
        }
        let mut into: Vec<&str> = Vec::new();
        for one in &here {
            if !into.contains(&one.base.as_str()) {
                into.push(&one.base);
            }
        }
        let with = Asked {
            word,
            given: Given {
                heads: Some(heads),
                ..Given::default()
            },
            ..Asked::default()
        };
        let said = self.acts(access, &task, TaskMove::MergeHere, with).await?;
        Ok(match open.is_empty() {
            false => format!("{said} Its pull request is apart: {via}"),
            true => format!("{said} It merges into {}.", into.join(" and ")),
        })
    }
}

/// `accept_task`.
pub(super) async fn accept_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let accepted = Box::pin(planner.accepts(&call.access, &given)).await;
    accepted.map(Answer::Text)
}

/// `push_accepted_task`.
pub(super) async fn push_accepted_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let named = text(&given, "task").unwrap_or_default();
    let task = planner.task_of(&call.access, named).await?;
    let with = Asked {
        word: Some(text(&given, "message")),
        ..Asked::default()
    };
    let pushed = planner.acts(&call.access, &task, TaskMove::PushHere, with);
    Box::pin(pushed).await.map(Answer::Text)
}

#[cfg(test)]
mod tests {
    use super::is_commit;

    #[test]
    fn a_head_is_a_commit_hash_in_lower_case_hex() {
        assert!(is_commit("0a1b2c3"));
        assert!(is_commit(&"f".repeat(64)));
        for not in [
            "",
            "0a1b2c",
            "HEAD123",
            "0A1B2C3",
            "0a1b2c3 ",
            &"f".repeat(65),
        ] {
            assert!(!is_commit(not), "{not:?}");
        }
    }
}
