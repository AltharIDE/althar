//! The fake's checks: on a change's commit or a branch's, their logs, and running one again.

use super::FakeService;
use super::options::{CheckRerun, FakeCheck};
use super::state::{State, number_of};
use crate::errors::ConnectorFailed;
use crate::model::{Check, CheckState, ChecksOverall, Product, Repository, not_our_build};

/// A check as a host says it.
fn said(id: String, check: &FakeCheck) -> Check {
    Check {
        id,
        name: check.name.clone(),
        state: check.state,
        url: check.url.clone(),
        workflow: None,
        started_at: None,
        completed_at: None,
        summary: None,
    }
}

/// The same, with its log to be read by its id.
fn keep(state: &mut State, id: String, check: &FakeCheck) -> Check {
    state.logs.insert(id.clone(), check.log.clone());
    said(id, check)
}

impl State {
    /// A check run again shows as running for a reading, as a host's does once it has started it again.
    fn started_again(&mut self, mut check: Check) -> Check {
        if self.starting.remove(&check.id) {
            check.state = CheckState::Running;
        }
        check
    }
}

impl FakeService {
    pub(super) async fn checks(
        &self,
        _repository: &Repository,
        sha: &str,
        _strict: bool,
    ) -> Result<Vec<Check>, ConnectorFailed> {
        self.called("checks").await?;
        let mut state = self.lock();
        let state = &mut *state;
        if let Some(stands) = state.standing.get(sha) {
            let stands = match stands {
                ChecksOverall::Passed => CheckState::Passed,
                ChecksOverall::Failed => CheckState::Failed,
                ChecksOverall::Running => CheckState::Running,
            };
            let ci = said(format!("check-{sha}"), &FakeCheck::new("ci", stands));
            return Ok(vec![state.started_again(ci)]);
        }
        let Some(number) = self.of_commit(state, sha) else {
            let elsewhere = self.options.checks_on.as_ref();
            let elsewhere = elsewhere.and_then(|checks_on| checks_on(sha));
            let elsewhere = elsewhere.unwrap_or_default();
            let checks = elsewhere.iter().enumerate();
            let checks =
                checks.map(|(index, check)| keep(state, format!("check-{sha}-{index}"), check));
            return Ok(checks.collect());
        };
        let ran = self.options.checks_for.as_ref();
        let Some(ran) = ran.and_then(|checks_for| checks_for(number, sha)) else {
            let checks = state.about(number).checks.clone().into_iter();
            return Ok(checks.map(|check| state.started_again(check)).collect());
        };
        let checks = ran.iter().enumerate().map(|(index, ran)| {
            let id = format!("check-{number}-{sha}-{index}");
            match &ran.rerun {
                Some(rerun) => state.fixed.insert(id.clone(), rerun.clone()),
                None => state.fixed.remove(&id),
            };
            let mut check = keep(state, id, ran);
            check.started_at.clone_from(&ran.started_at);
            check.completed_at.clone_from(&ran.completed_at);
            state.started_again(check)
        });
        Ok(checks.collect())
    }

    /// The change a commit is the head of, now or as it opened.
    fn of_commit(&self, state: &State, sha: &str) -> Option<u64> {
        let head_of = self.options.head_of.as_ref();
        let read = |number: u64| head_of.and_then(|head_of| head_of(number));
        let numbers = || {
            state
                .changes
                .iter()
                .map(|change| (change, number_of(change.number)))
        };
        let now = numbers().find(|(change, number)| {
            change.head_sha.as_deref() == Some(sha) || read(*number).as_deref() == Some(sha)
        });
        let opened = || numbers().find(|(_, number)| format!("head-{number}") == sha);
        now.or_else(opened).map(|(_, number)| number)
    }

    pub(super) async fn check_log(
        &self,
        _repository: &Repository,
        check: &Check,
        _whole: bool,
    ) -> Result<Option<String>, ConnectorFailed> {
        self.called("checkLog").await?;
        self.lock()
            .logs
            .get(&check.id)
            .cloned()
            .flatten()
            .transpose()
    }

    pub(super) async fn rerun(
        &self,
        _repository: &Repository,
        check: &Check,
    ) -> Result<bool, ConnectorFailed> {
        self.called("rerun").await?;
        let mut state = self.lock();
        let fixed = state.fixed.get(&check.id);
        if let Some(CheckRerun::Refused(why)) = fixed {
            return Err(why.clone());
        }
        if self.product == Product::BitbucketDataCenter {
            let url = check.url.as_deref();
            return Err(not_our_build(self.product, &check.name, url));
        }
        if fixed.is_some() || !self.options.reruns {
            return Ok(false);
        }
        state.reran.push(check.id.clone());
        state.starting.insert(check.id.clone());
        Ok(true)
    }

    /// The checks a change has, by its number, on the head it opened with.
    pub fn set_checks(&self, number: u64, checks: &[FakeCheck]) {
        let mut state = self.lock();
        self.see_pushes(&mut state);
        let state = &mut *state;
        state.update(number, |change| {
            change.head_sha = Some(format!("head-{number}"));
        });
        // At what is pushed already, which is no push after these.
        self.see_pushes(state);
        let checks = checks.iter().enumerate();
        let checks: Vec<Check> = checks
            .map(|(index, check)| keep(state, format!("check-{number}-{index}"), check))
            .collect();
        state.about(number).checks = checks;
    }

    /// How a commit's checks stand, as one check the host ran on it, whoever's commit it is: a change's head or a branch's,
    /// as `write_to` gives. Reading its checks says it, over what anything else said, and so does a listing of a change at it.
    pub fn checks_at(&self, sha: &str, state: ChecksOverall) {
        self.lock().standing.insert(sha.to_owned(), state);
    }

    /// The ids of the checks Althar ran again, in order.
    pub fn reruns(&self) -> Vec<String> {
        self.lock().reran.clone()
    }
}
