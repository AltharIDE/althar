//! Lists of a repository's pull requests on Bitbucket Data Center, for a person or an agent to find one in.

use althar_kit::js::trim;
use url::form_urlencoded::Serializer;

use super::answers::{Listed, PullAnswer};
use super::{BitbucketDataCenter, PAGES};
use crate::errors::ConnectorFailed;
use crate::json::Num;
use crate::model::{ChangeList, ChangeQuery, ListedState, Repository, lacking};

/// How many pull requests a page of Data Center's list holds, at most.
const LISTED_PAGE: usize = 100;

impl BitbucketDataCenter {
    /// A repository's pull requests, newest change first: by author, and asking the account to review, as Data Center filters
    /// by role; by words, as its filter text finds them, kept to those with them in the title; and drafts, which only some
    /// versions filter. Narrowed here, it reads page after page, within a bound, until it has more than asked or the list
    /// ends: a first page with none to keep doesn't hide those on the next.
    pub(super) async fn list_changes(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        let listed = self.listed(repository, query).await;
        listed.map_err(lacking("Repository read"))
    }

    async fn listed(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        let limit = query.limit.clamp(1, LISTED_PAGE);
        let words = trim(query.text.as_deref().unwrap_or_default()).to_lowercase();
        // Narrowed here as well as there: a page as full as it can be, so as many as asked are left.
        let narrowed = !words.is_empty() || query.draft.is_some();
        // A declined pull request is closed.
        let state = match query.state {
            ListedState::Open => "OPEN",
            ListedState::Closed => "DECLINED",
            ListedState::Merged => "MERGED",
            ListedState::All => "ALL",
        };
        let page = if narrowed { LISTED_PAGE } else { limit };
        let mut params = vec![
            ("state", state.to_owned()),
            ("order", "NEWEST".to_owned()),
            ("limit", page.to_string()),
        ];
        let author = query.author.as_deref().map(trim);
        let author = author.map(|author| author.strip_prefix('@').unwrap_or(author));
        if let Some(author) = author.filter(|author| !author.is_empty()) {
            params.push(("role.1", "AUTHOR".to_owned()));
            params.push(("username.1", author.to_owned()));
        }
        if query.review_requested == Some(true) {
            params.push(("role.2", "REVIEWER".to_owned()));
            params.push(("username.2", self.whoami().await?.name));
        }
        if !words.is_empty() {
            params.push(("filterText", words.clone()));
        }
        let params = Serializer::new(String::new()).extend_pairs(params).finish();
        let at = format!("{}/pull-requests?{params}&start=", self.base(repository));
        let keeps = |one: &PullAnswer| {
            one.title.to_lowercase().contains(&words)
                && query
                    .draft
                    .is_none_or(|draft| (one.draft == Some(true)) == draft)
        };
        let mut found: Vec<PullAnswer> = Vec::new();
        let mut start = Some(Num(0.0));
        let mut ended = false;
        for _ in 0..(if narrowed { PAGES } else { 1 }) {
            let Some(from) = start.filter(|_| found.len() <= limit) else {
                break;
            };
            let page: Listed<PullAnswer> = self.http.cached(&format!("{at}{from}")).await?;
            ended = page.last != Some(false);
            start = page.next();
            found.extend(page.values.into_iter().filter(keeps));
        }
        found.sort_by(|a, b| b.updated.millis.0.total_cmp(&a.updated.millis.0));
        let changes = found.iter().take(limit).map(|one| one.listed(repository));
        Ok(ChangeList {
            changes: changes.collect::<Result<_, _>>()?,
            more: found.len() > limit || !ended,
        })
    }
}
