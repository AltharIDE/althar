//! What a connection can do, asked of its service.

use althar_connectors::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState, SignedInBy,
};
use althar_connectors::credentials::Credential;
use althar_connectors::model::Product;
use althar_record::Cause;

use super::places::{each_once, segments};
use super::rows::Row;
use super::{ConnectionError, Connections, hostname_of};

/// What a connection can do, as its service says.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// The connection.
    pub connection_id: String,
    /// Each thing Althar needs of it.
    pub lines: Vec<AccessLine>,
    /// When its token runs out, where that is said.
    pub expires_at: Option<String>,
    /// Whether Althar renews it.
    pub renews: bool,
    /// Where the token is seen to at the service.
    pub settings: String,
}

/// Why a push was refused, as the host says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushCause {
    /// The account may only read there.
    Role,
    /// The account may push, and the sign-in may not.
    Token,
}

/// What a check is made with.
#[derive(Clone)]
pub(super) struct Asking<'a> {
    pub product: Product,
    pub web_url: &'a str,
    pub api_url: &'a str,
    pub credential: Credential,
    pub auth: SignedInBy,
    pub repositories: Vec<Vec<String>>,
    /// Those pushed to; every one where it isn't said.
    pub pushes: Option<Vec<Vec<String>>>,
    pub scopes: Option<Vec<String>>,
}

impl<'a> Asking<'a> {
    /// A connection's, in a check of it.
    fn of(row: &'a Row, product: Product, credential: Credential) -> Self {
        Self {
            product,
            web_url: &row.web_url,
            api_url: &row.api_url,
            credential,
            auth: row.auth,
            repositories: Vec::new(),
            pushes: None,
            scopes: None,
        }
    }
}

impl Connections {
    /// The product's check, as a token or an app's sign-in it is given would be asked.
    pub(super) async fn access_of(&self, asking: Asking<'_>) -> AccessReport {
        let connectors = self.connectors();
        let offered = connectors.of(asking.product);
        let access = offered.and_then(|one| Some((one.info, one.access.as_ref()?)));
        let Some((info, access)) = access else {
            // Without a check of its own, the product says who it signs in as, and no more.
            let at = (asking.api_url, asking.web_url);
            let account = self
                .account_with(asking.product, at, asking.credential)
                .await;
            let account = account.and_then(Result::ok);
            let state = match account {
                Some(_) => AccessState::Ok,
                None => AccessState::No,
            };
            let mut line = AccessLine::new(AccessNeed::Account, state);
            line.fact = account.as_ref().map(|account| account.login.clone());
            line.reason = account.is_none().then_some(AccessReason::Refused);
            return AccessReport {
                account,
                lines: vec![line],
                expires_at: None,
                scopes: None,
                reached: None,
            };
        };
        let hosted = info
            .hosted
            .is_some_and(|hosted| hostname_of(hosted.web_url) == hostname_of(asking.web_url));
        access(AccessInput {
            fetch: connectors.fetch.clone(),
            clock: self.clock().clone(),
            api_url: asking.api_url.to_owned(),
            web_url: asking.web_url.to_owned(),
            hosted,
            credential: asking.credential,
            auth: asking.auth,
            scopes: asking.scopes,
            repositories: asking.repositories,
            pushes: asking.pushes,
            app_slug: connectors.app_slug.clone(),
        })
        .await
    }

    /// What a connection can do, asked of its service now: for one project's repositories, or every project's.
    pub async fn check(
        &self,
        connection_id: &str,
        project: Option<&str>,
        cause: Option<Cause>,
    ) -> Result<Check, ConnectionError> {
        let row = self.row(connection_id).await?;
        // The credential and what is said of it, from the one token set, renewed first where it is about to run out.
        let now = self.current(connection_id).await;
        let now = now.map_err(|error| error.refused_for(&row))?;
        let product = row.known().ok_or_else(|| ConnectionError::NotConnected {
            product: row.product.clone(),
        })?;
        // Its remotes by name, as git has them: which of them a project's work is pushed to, and which it only reads.
        let mut here = self.places_of(true, None).await?;
        here.retain(|entry| {
            let place = &entry.place;
            place.product == product
                && place.web_url == row.web_url
                && project.is_none_or(|project| place.project == project)
        });
        let paths = here.iter().flat_map(|entry| &entry.place.repositories);
        let pushes = here.iter().flat_map(|entry| &entry.pushes).cloned();
        let report = self.access_of(Asking {
            repositories: each_once(paths)
                .into_iter()
                .map(|path| segments(path))
                .collect(),
            pushes: Some(each_once(pushes)),
            scopes: now.kept.scopes(),
            ..Asking::of(&row, product, now.credential)
        });
        let report = report.await;
        if let Some(account) = &report.account
            && account.id == row.account_id
            && let Some(workspace) = &account.workspace
        {
            self.learn_workspace(&row, workspace, cause).await?;
        }
        let offered = self.connectors().of(product);
        Ok(Check {
            connection_id: row.id.clone(),
            lines: report.lines,
            expires_at: (report.expires_at).or_else(|| now.kept.expires_at().map(str::to_owned)),
            renews: now.kept.renews(),
            settings: offered.map_or_else(
                || row.web_url.clone(),
                |one| (one.info.token.settings)(&row.web_url),
            ),
        })
    }

    /// Why git's push to a repository was refused, asked of its host now: none where that isn't established.
    pub async fn push_cause(&self, connection_id: &str, path: &[String]) -> Option<PushCause> {
        let row = self.row(connection_id).await.ok()?;
        let now = self.current(connection_id).await.ok()?.credential;
        let report = self.access_of(Asking {
            repositories: vec![path.to_vec()],
            pushes: Some(vec![path.to_vec()]),
            ..Asking::of(&row, row.known()?, now)
        });
        let report = report.await;
        let line = (report.lines.iter()).find(|line| line.need == AccessNeed::Push)?;
        let path = path.join("/").to_lowercase();
        let mut said = line.repositories.iter().flatten();
        let said = said.find(|one| one.path.to_lowercase() == path)?;
        // A role, where the host said the account may only read; the sign-in, where it said the account may push and git
        // still refused it; anything else isn't established.
        match (&said.reason, said.account_push.flatten()) {
            (Some(AccessReason::Role { .. }), Some(false)) => Some(PushCause::Role),
            (Some(AccessReason::NoPush { .. }), Some(true)) => Some(PushCause::Token),
            _ => None,
        }
    }
}
