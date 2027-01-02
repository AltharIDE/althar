//! A code host and tracker that lives in memory (packages/connectors/src/testing), for tests, as the fake agent stands in for
//! real agents: behind the cargo feature `testing`, which no build for people has. It keeps repositories, changes, comments,
//! reviews, checks, issues and releases, and lets a test act as other people on them: comment, review, run checks, merge. It
//! files issues where it can (its repositories, and containers a test adds), and keeps every one it filed. Its clock starts at
//! a fixed time and moves a second per event, so cursors behave as on a real service. Pushes go to whatever address the test
//! gives, such as a bare repository on disk.
//!
//! What it answers as a host or a tracker is in `changes`, `merging`, `checks`, `discussion`, `repositories`, `issues` and
//! `releases`; what a test does as other people, and reads afterwards, in `controls` and beside what it is of. A control on a
//! change that isn't there panics, as the test is wrong; a call on one is `not_found`.

mod access;
mod acts;
mod by_token;
mod changes;
mod checks;
mod choices;
mod controls;
mod discussion;
mod facts;
mod issues;
mod listing;
mod merging;
mod options;
mod releases;
mod repositories;
mod state;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use acts::HostActs;
pub use by_token::{ByToken, by_token, routed};
pub use controls::{FakeComment, FakeFailure, FakePullRequest};
pub use issues::FakeIssue;
pub use options::{
    BranchAt, By, CheckRerun, ChecksFor, ChecksOn, FakeCheck, FakeServiceOptions, PushUrl, Said,
    WaitsFor,
};
pub use releases::{Approval, FakeGate, FakeRun, PushedTag, releasing_of};
pub use repositories::FakeListing;
pub use state::{AskedMerge, BroughtUp, IssueChanged, MergedHow, PostedOn, Uploaded};

use crate::code_hosts::boxed::{host_calls, release_calls, tracker_calls};
use crate::code_hosts::releases::{Gate, NewTag, Publishing, Release, Run, Tag};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    Account, Asked, ChangeRequest, ChangeWords, Check, CodeHost, Comment, HostCapabilities,
    Hosting, MERGE_REQUEST, MergeRules, PULL_REQUEST, Person, PictureUpload, Product, Repository,
    RepositoryReach, RequiredChecks, TrackerCapabilities,
};
use crate::products::{Adapter, product_info};
use state::State;

/// The fake, with what a connection to it can do: everything, on the repositories it has.
pub struct FakeService {
    product: Product,
    account: Account,
    options: FakeServiceOptions,
    host: HostCapabilities,
    tracking: TrackerCapabilities,
    state: Mutex<State>,
}

impl FakeService {
    /// One of a product, as `FakeServiceOptions` says it.
    pub fn new(options: FakeServiceOptions) -> Self {
        let product = options.product;
        let account = options.account.clone().unwrap_or_else(|| Account {
            id: "1".to_owned(),
            login: "you".to_owned(),
            name: Some("You".to_owned()),
            workspace: None,
        });
        let state = State::new(product, &account, &options);
        Self {
            product,
            host: facts::host_capabilities(product, &options),
            tracking: facts::tracking(product, &options),
            state: Mutex::new(state),
            account,
            options,
        }
    }

    /// It as the runtime takes a product's adapter: as a code host where its product is one, and as a tracker.
    pub fn adapter(self: &Arc<Self>) -> Adapter {
        let host = product_info(self.product.as_str()).is_some_and(|info| info.host);
        Adapter {
            host: host.then(|| Arc::clone(self) as Arc<dyn CodeHost>),
            tracker: Some(Arc::clone(self) as Arc<dyn crate::model::Tracker>),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The account, as someone on the service.
    fn me(&self) -> Person {
        let Account {
            id, login, name, ..
        } = self.account.clone();
        Person {
            id,
            login,
            name,
            bot: false,
        }
    }

    /// Someone by their login: the account's own is the account.
    fn person(&self, login: &str, bot: bool) -> Person {
        if login == self.account.login {
            return self.me();
        }
        Person {
            id: format!("user-{login}"),
            login: login.to_owned(),
            name: Some(login.to_owned()),
            bot,
        }
    }

    fn failed(&self, reason: Reason, message: impl Into<String>) -> ConnectorFailed {
        ConnectorFailed::new(self.product, reason, message)
    }

    fn rejected(&self, message: impl Into<String>) -> ConnectorFailed {
        self.failed(Reason::Rejected, message)
    }

    fn missing(&self, what: impl std::fmt::Display) -> ConnectorFailed {
        self.failed(Reason::NotFound, format!("No {what}"))
    }

    fn change_words(&self) -> ChangeWords {
        if self.product == Product::GitLab {
            MERGE_REQUEST
        } else {
            PULL_REQUEST
        }
    }

    /// Records a call, held until what the test said it waits for, and fails it if a test asked.
    async fn called(&self, method: &'static str) -> Result<(), ConnectorFailed> {
        self.lock().calls.push(method.to_owned());
        if let Some(waits_for) = &self.options.waits_for {
            waits_for(method).await;
        }
        let mut state = self.lock();
        self.see_pushes(&mut state);
        state.failing(method)
    }

    async fn account(&self) -> Result<Account, ConnectorFailed> {
        self.called("account").await?;
        Ok(self.account.clone())
    }
}

impl CodeHost for FakeService {
    host_calls!(|it| it.product);

    fn words(&self) -> ChangeWords {
        self.change_words()
    }

    fn capabilities(&self) -> HostCapabilities {
        self.host
    }

    /// What its product does its own way, as its adapter says, unless a test gives its own. A tracker has none, so a test of
    /// one never acts as some host would: read as a code host, its fake fails, saying so.
    fn hosting(&self) -> &'static Hosting {
        let info = product_info(self.product.as_str());
        let own = info.and_then(|info| info.hosting);
        self.options.hosting.or(own).unwrap_or_else(|| {
            let name = info.map_or("It", |info| info.name);
            panic!("{name} is a tracker, with no hosting: its fake was read as a code host's")
        })
    }

    fn merge_rules<'a>(
        &'a self,
        _repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Option<Asked<'a, MergeRules>> {
        let required = self.lock().required.clone();
        let required = required.map(|checks| MergeRules {
            required_checks: RequiredChecks::Named(checks),
            needs: Vec::new(),
            can_bypass_queue: None,
        });
        let rules_of = self.options.rules_of.as_ref();
        if required.is_none() && rules_of.is_none() {
            return None;
        }
        Some(Box::pin(async move {
            self.called("mergeRules").await?;
            let said = || rules_of.map(|of| of(state::number_of(change.number)));
            Ok(required.or_else(said).expect("one of the two says"))
        }))
    }

    fn is_protected<'a>(
        &'a self,
        _repository: &'a Repository,
        branch: &'a str,
    ) -> Option<Asked<'a, bool>> {
        let has = matches!(self.product, Product::GitHub | Product::GitLab);
        has.then(|| {
            Box::pin(async move {
                self.called("isProtected").await?;
                Ok(self.lock().guarded.iter().any(|one| one == branch))
            }) as Asked<'a, bool>
        })
    }

    fn merge_without_queue<'a>(
        &'a self,
        _repository: &'a Repository,
        change: &'a ChangeRequest,
    ) -> Option<Asked<'a, ChangeRequest>> {
        let has = self.product == Product::GitHub;
        has.then(|| Box::pin(self.merge_without_queue(change)) as Asked<'a, ChangeRequest>)
    }

    fn made_from<'a>(
        &'a self,
        repository: &'a Repository,
        change: &'a ChangeRequest,
        from: &'a str,
        base: Option<&'a str>,
    ) -> Option<Asked<'a, bool>> {
        let has = self.product == Product::GitHub;
        has.then(|| Box::pin(self.made_from(repository, change, from, base)) as Asked<'a, bool>)
    }

    fn reach(&self) -> Option<Asked<'_, RepositoryReach>> {
        Some(Box::pin(self.reach()))
    }

    fn upload_picture<'a>(
        &'a self,
        repository: &'a Repository,
        picture: &'a PictureUpload,
    ) -> Option<Asked<'a, String>> {
        Some(Box::pin(self.upload_picture(repository, picture)))
    }

    fn edit_comment<'a>(
        &'a self,
        _repository: &'a Repository,
        number: Num,
        comment_id: &'a str,
        body: &'a str,
    ) -> Option<Asked<'a, Comment>> {
        Some(Box::pin(self.edit_comment(number, comment_id, body)))
    }
}

release_calls!(FakeService, |it| releasing_of(it.product));
tracker_calls!(FakeService, |it| it.product, |it| &it.tracking);
