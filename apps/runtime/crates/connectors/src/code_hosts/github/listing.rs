//! Lists of a repository's pull requests: GitHub's search, which says of each where its reviews and checks stand, and its
//! REST list, for following them.

use althar_kit::js::{is_space, trim};
use serde_json::{Value, json};

use super::answers::PullAnswer;
use super::{GitHub, Heard, failed, lock};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    ChangeList, ChangeQuery, ChangeRequest, ChangeState, ChecksOverall, ListedChange, ListedState,
    Person, Repository, ReviewDecision, lacking,
};
use crate::shape::{Shape as _, shape};

/// How long a listing is kept: a GraphQL search is a POST, with no ETag to ask "anything new?" by, so the same search again
/// within a minute is answered from memory, and a coordinator asking twice costs GitHub nothing more.
const LISTING_KEPT_MS: i64 = 60_000;

/// What a listing needs that a token may not have been given.
const SCOPE: &str = "repo (a fine-grained token’s Pull requests: Read)";

shape! {
    struct Owner { login: String }

    struct ListedAuthor {
        typename("__typename")?: String,
        login: String,
        id("databaseId")?: Option<Num>,
        name?: Option<String>,
    }

    struct Rollup { state: String }
    struct RolledUp { rollup("statusCheckRollup"): Option<Rollup> }
    struct CommitNode { commit: RolledUp }
    struct Commits { nodes: Vec<Option<CommitNode>> }

    /// A pull request as GitHub's search lists it, over GraphQL: REST's list says nothing of reviews or checks, and its
    /// search nothing of branches, where this says all of them in one call.
    struct ListedAnswer {
        id: String,
        number: Num,
        title: String,
        url: String,
        state: String,
        is_draft("isDraft"): bool,
        source("headRefName"): String,
        target("baseRefName"): String,
        head("headRefOid")?: Option<String>,
        forked("isCrossRepository")?: bool,
        owner("headRepositoryOwner")?: Option<Owner>,
        author?: Option<ListedAuthor>,
        decision("reviewDecision")?: Option<String>,
        // MERGEABLE, CONFLICTING, or UNKNOWN while GitHub works it out.
        mergeable?: Option<String>,
        commits?: Commits,
        updated_at("updatedAt"): String,
        // As it merged, too.
        closed_at("closedAt")?: Option<String>,
    }

    // An issue the search found has none of a pull request's fields: it is left out.
    struct Found {
        count("issueCount"): Num,
        nodes: Vec<Value>,
    }

    struct SearchAnswer { search: Found }
}

const SEARCH: &str = "query($q: String!, $n: Int!) {
  search(query: $q, type: ISSUE, first: $n) {
    issueCount
    nodes {
      ... on PullRequest {
        id number title url state isDraft headRefName baseRefName headRefOid updatedAt closedAt
        isCrossRepository headRepositoryOwner { login }
        author { __typename login ... on User { databaseId name } ... on Bot { databaseId } }
        reviewDecision mergeable
        commits(last: 1) { nodes { commit { statusCheckRollup { state } } } }
      }
    }
  }
}";

althar_kit::js::patterns! {
    /// A login GitHub could give: letters, digits and hyphens; an app's ends in `[bot]`.
    LOGIN = new(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})(\[bot\])?$");
    /// A second's parts, before the zone.
    PARTS = new(r"\.\d+Z$");
}

/// The words of a text, with no quote in them, so each can be quoted whole.
pub(super) fn words_in(text: Option<&str>) -> Vec<String> {
    let text = text.unwrap_or_default().replace('"', " ");
    let words = text.split(is_space).filter(|word| !word.is_empty());
    words.map(str::to_owned).collect()
}

/// What GitHub's search is asked for a repository's pull requests: newest change first, narrowed as the query says. Each word
/// of the text is quoted, so none of it is read as a qualifier; an app is its author as `app/name`. None for an author no
/// login could be.
pub fn search_of(path: &[String], query: &ChangeQuery) -> Option<String> {
    let author = trim(query.author.as_deref().unwrap_or_default());
    let author = author.strip_prefix('@').unwrap_or(author);
    if !author.is_empty() && !LOGIN.test(author) {
        return None;
    }
    let words = words_in(query.text.as_deref());
    let mut said = vec![format!("repo:{}", path.join("/")), "is:pr".to_owned()];
    let state = match query.state {
        ListedState::Open => Some("is:open"),
        ListedState::Closed => Some("is:closed is:unmerged"),
        ListedState::Merged => Some("is:merged"),
        ListedState::All => None,
    };
    said.extend(state.map(str::to_owned));
    if !author.is_empty() {
        said.push(match author.strip_suffix("[bot]") {
            Some(app) => format!("author:app/{app}"),
            None => format!("author:{author}"),
        });
    }
    if query.review_requested == Some(true) {
        said.push("review-requested:@me".to_owned());
    }
    said.extend(query.draft.map(|draft| format!("draft:{draft}")));
    let until = query.updated_until.as_deref();
    said.extend(until.map(|until| format!("updated:<={}", PARTS.replace_all(until, "Z"))));
    said.extend(words.iter().map(|word| format!("\"{word}\"")));
    if !words.is_empty() {
        said.push("in:title".to_owned());
    }
    said.push("sort:updated-desc".to_owned());
    Some(said.join(" "))
}

impl ListedAuthor {
    fn person(self) -> Person {
        let bot = self.typename.as_deref() == Some("Bot");
        let id = self.id.flatten();
        Person {
            id: id.map_or_else(|| self.login.clone(), |id| id.to_string()),
            login: if bot {
                format!("{}[bot]", self.login)
            } else {
                self.login
            },
            name: self.name.flatten().filter(|_| !bot),
            bot,
        }
    }
}

impl ListedAnswer {
    fn checks(&self) -> Option<ChecksOverall> {
        let commit = &self.commits.as_ref()?.nodes.first()?.as_ref()?.commit;
        match commit.rollup.as_ref()?.state.as_str() {
            "SUCCESS" => Some(ChecksOverall::Passed),
            "FAILURE" | "ERROR" => Some(ChecksOverall::Failed),
            "PENDING" | "EXPECTED" => Some(ChecksOverall::Running),
            _ => None,
        }
    }

    fn listed(self) -> ListedChange {
        let checks = self.checks();
        let decision = self.decision.flatten();
        let mergeable = self.mergeable.flatten();
        let owner = self.owner.flatten().map(|owner| owner.login);
        ListedChange {
            fork_owner: owner.filter(|_| self.forked == Some(true)),
            review_decision: match decision.as_deref() {
                Some("APPROVED") => Some(ReviewDecision::Approved),
                Some("CHANGES_REQUESTED") => Some(ReviewDecision::ChangesRequested),
                Some("REVIEW_REQUIRED") => Some(ReviewDecision::ReviewRequired),
                _ => None,
            },
            checks,
            ended_at: self.closed_at.flatten(),
            change: ChangeRequest {
                id: self.id,
                number: self.number,
                title: self.title,
                // Never read from a list: what it says is read with the pull request, where it is marked as its author's.
                body: String::new(),
                url: self.url,
                state: match self.state.as_str() {
                    "MERGED" => ChangeState::Merged,
                    "OPEN" => ChangeState::Open,
                    _ => ChangeState::Closed,
                },
                draft: self.is_draft,
                source: self.source,
                target: self.target,
                head_sha: self.head.flatten(),
                merge_commit: None,
                author: self.author.flatten().map(ListedAuthor::person),
                additions: None,
                deletions: None,
                changed_files: None,
                updated_at: self.updated_at,
                // Left out while GitHub hasn't worked it out (UNKNOWN).
                conflicts: match mergeable.as_deref() {
                    Some("CONFLICTING") => Some(true),
                    Some("MERGEABLE") => Some(false),
                    _ => None,
                },
                head_repository: None,
                maintainer_edits: None,
                queued: None,
                left_queue: None,
                queue_sha: None,
                queue_error: None,
                queue_unconfirmed: None,
                auto_merge: None,
            },
        }
    }
}

impl GitHub {
    pub(super) async fn list_changes(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        let Some(q) = search_of(&repository.path, query) else {
            let author = query.author.as_deref().unwrap_or_default();
            let message = format!("Not a GitHub login: {author}");
            return Err(failed(Reason::Rejected, message));
        };
        let n = query.limit.clamp(1, 100);
        let key = format!("{n} {q}");
        let now = self.http.now();
        let kept = lock(&self.listings).get(&key).cloned();
        if let Some(list) = kept.and_then(|kept| kept.within(now, LISTING_KEPT_MS)) {
            return Ok(list);
        }
        let asked = json!({ "q": q, "n": n });
        let answer: Result<SearchAnswer, _> = self.http.graphql(&self.graphql, SEARCH, asked).await;
        let found = answer.map_err(lacking(SCOPE))?.search;
        let pulls = found.nodes.iter().filter_map(ListedAnswer::fits);
        let changes: Vec<ListedChange> = pulls.map(ListedAnswer::listed).collect();
        let list = ChangeList {
            more: found.count > Num::from(changes.len()),
            changes,
        };
        let mut listings = lock(&self.listings);
        // A search asked a minute ago or more is asked again, so it goes, rather than stay for each cursor or query once
        // asked.
        listings.retain(|_, kept| now - kept.at < LISTING_KEPT_MS);
        let said = list.clone();
        listings.insert(key, Heard { at: now, said });
        Ok(list)
    }

    /// REST, not the search: its list has an ETag, so a quiet repository answers 304 for nothing.
    pub(super) async fn open_changes(
        &self,
        repository: &Repository,
    ) -> Result<Vec<ListedChange>, ConnectorFailed> {
        let at = format!(
            "{}/pulls?state=open&sort=updated&direction=desc&per_page=100",
            self.repo(&repository.path)
        );
        let pulls = self.http.cached::<Vec<PullAnswer>>(&at).await;
        let listed = |pull: &PullAnswer| {
            let change = pull.change();
            let fork = change.head_repository.iter().flatten().next();
            ListedChange {
                fork_owner: fork.map(|path| path.first().cloned().unwrap_or_default()),
                review_decision: None,
                checks: None,
                ended_at: None,
                change,
            }
        };
        Ok(pulls.map_err(lacking(SCOPE))?.iter().map(listed).collect())
    }
}
