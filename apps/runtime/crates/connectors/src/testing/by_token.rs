//! Several fakes of one product, each signed in to by its own token: a workspace of Linear's apiece, say. A connection's
//! tracker and its check go to the fake its token is for.

use std::sync::Arc;

use super::FakeService;
use crate::checks::access::{AccessInput, AccessReport};
use crate::credentials::Credentials;
use crate::errors::ConnectorFailed;
use crate::model::{
    Account, Choice, ChosenField, Container, Issue, IssueChange, IssueComment, IssuePage,
    IssueQuery, Mine, NewIssue, NewLink, Product, Started, TrackerCapabilities,
};

type Of = Arc<dyn Fn(&str) -> Arc<FakeService> + Send + Sync>;

/// The fakes, by the token each is signed in to with.
#[derive(Clone)]
pub struct ByToken {
    of: Of,
    first: Arc<FakeService>,
}

/// Several fakes of one product by their tokens: a token none is for goes to the first.
pub fn by_token(first: (&str, Arc<FakeService>), others: Vec<(&str, Arc<FakeService>)>) -> ByToken {
    let otherwise = first.1;
    let services: Vec<(String, Arc<FakeService>)> = others
        .into_iter()
        .map(|(token, service)| (token.to_owned(), service))
        .collect();
    routed(move |token| {
        let is = |one: &&(String, Arc<FakeService>)| one.0 == token;
        let found = services.iter().find(is).map(|one| &one.1);
        Arc::clone(found.unwrap_or(&otherwise))
    })
}

/// Several fakes of one product, the one a token signs in to chosen by `of`.
pub fn routed(of: impl Fn(&str) -> Arc<FakeService> + Send + Sync + 'static) -> ByToken {
    let first = of("");
    ByToken {
        of: Arc::new(of),
        first,
    }
}

impl ByToken {
    /// A connection's tracker: each call goes to the fake its credential is for then.
    pub fn tracker(&self, credentials: Arc<dyn Credentials>) -> Routed {
        Routed {
            by: self.clone(),
            credentials,
        }
    }

    /// A connection's check, by its token.
    pub async fn access(&self, input: &AccessInput) -> AccessReport {
        let service = (self.of)(input.credential.token().told());
        service.access(input).await
    }
}

/// A tracker that is the fake its credential is for.
pub struct Routed {
    by: ByToken,
    credentials: Arc<dyn Credentials>,
}

impl Routed {
    async fn service(&self) -> Result<Arc<FakeService>, ConnectorFailed> {
        let credential = self.credentials.credential().await?;
        Ok((self.by.of)(credential.token().told()))
    }

    async fn account(&self) -> Result<Account, ConnectorFailed> {
        self.service().await?.account().await
    }

    async fn issue(&self, reference: &str) -> Result<Issue, ConnectorFailed> {
        self.service().await?.issue(reference).await
    }

    async fn mine(&self, which: &Mine) -> Result<Vec<Issue>, ConnectorFailed> {
        self.service().await?.mine(which).await
    }

    async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        self.service().await?.find(query).await
    }

    async fn comments(
        &self,
        issue: &Issue,
        limit: usize,
    ) -> Result<Vec<IssueComment>, ConnectorFailed> {
        self.service().await?.comments(issue, limit).await
    }

    async fn comment(&self, issue: &Issue, body: &str) -> Result<(), ConnectorFailed> {
        self.service().await?.comment(issue, body).await
    }

    async fn link(&self, issue: &Issue, link: &NewLink) -> Result<(), ConnectorFailed> {
        self.service().await?.link(issue, link).await
    }

    async fn start(&self, issue: &Issue) -> Result<Started, ConnectorFailed> {
        self.service().await?.start(issue).await
    }

    async fn containers(&self) -> Result<Vec<Container>, ConnectorFailed> {
        self.service().await?.containers().await
    }

    async fn create(&self, container: &str, issue: &NewIssue) -> Result<Issue, ConnectorFailed> {
        self.service().await?.create(container, issue).await
    }

    async fn choices(
        &self,
        issue: &Issue,
        field: ChosenField,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let service = self.service().await?;
        service.choices(issue, field, wanted).await
    }

    async fn choices_in(
        &self,
        container: &str,
        field: ChosenField,
        wanted: Option<&str>,
    ) -> Result<Vec<Choice>, ConnectorFailed> {
        let service = self.service().await?;
        service.choices_in(container, field, wanted).await
    }

    async fn update(&self, issue: &Issue, change: &IssueChange) -> Result<Issue, ConnectorFailed> {
        self.service().await?.update(issue, change).await
    }

    fn known(&self) -> (Product, &TrackerCapabilities) {
        (self.by.first.product, &self.by.first.tracking)
    }
}

crate::code_hosts::boxed::tracker_calls!(Routed, |it| it.known().0, |it| it.known().1);
