//! Lists of a project's merge requests, for a person or an agent to find one in.

use althar_kit::js::trim;
use url::form_urlencoded::Serializer;

use super::GitLab;
use super::answers::MergeAnswer;
use crate::errors::ConnectorFailed;
use crate::model::{ChangeList, ChangeQuery, ListedState, Repository, lacking};

/// What a filter was given, its spaces trimmed: none where that leaves nothing.
fn given(text: Option<&str>) -> Option<&str> {
    text.map(trim).filter(|text| !text.is_empty())
}

impl GitLab {
    pub(super) async fn list_changes(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        let listed = self.listed(repository, query).await;
        listed.map_err(lacking("read_api"))
    }

    async fn listed(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        let limit = query.limit.clamp(1, 99);
        let state = match query.state {
            ListedState::Open => "opened",
            ListedState::Closed => "closed",
            ListedState::Merged => "merged",
            ListedState::All => "all",
        };
        let mut params = vec![
            ("state", state.to_owned()),
            ("order_by", "updated_at".to_owned()),
            ("sort", "desc".to_owned()),
            // One more than asked: whether there are more, without counting them all.
            ("per_page", (limit + 1).to_string()),
        ];
        if let Some(author) = given(query.author.as_deref()) {
            let login = author.strip_prefix('@').unwrap_or(author);
            params.push(("author_username", login.to_owned()));
        }
        if let Some(text) = given(query.text.as_deref()) {
            params.push(("search", text.to_owned()));
            params.push(("in", "title".to_owned()));
        }
        if query.review_requested == Some(true) {
            params.push(("reviewer_username", self.account().await?.login));
        }
        if let Some(draft) = query.draft {
            params.push(("wip", if draft { "yes" } else { "no" }.to_owned()));
        }
        let params = Serializer::new(String::new()).extend_pairs(params).finish();
        let at = format!("{}/merge_requests?{params}", self.project(repository));
        let requests: Vec<MergeAnswer> = self.http.cached(&at).await?;
        let changes = requests.iter().take(limit).map(MergeAnswer::listed);
        Ok(ChangeList {
            changes: changes.collect(),
            more: requests.len() > limit,
        })
    }
}
