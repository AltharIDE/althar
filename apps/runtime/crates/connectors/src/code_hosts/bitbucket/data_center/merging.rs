//! Merging on Bitbucket Data Center: in one of the ways its repository has on, at the head the person saw, or by itself once it
//! can, from 8.15.

use std::sync::PoisonError;

use serde_json::{Value, json};

use super::answers::PullAnswer;
use super::{BitbucketDataCenter, failed, properties_at};
use crate::code_hosts::bitbucket;
use crate::code_hosts::bitbucket::rules::{
    DataCenterMerge, DataCenterReviewer, SignedInAs, data_center_rules_of,
};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    ChangeRequest, ChangeState, MergeHow, MergeMethod, MergeRules, MergeWays, Repository,
};
use crate::shape::shape;

/// The version auto-merge came with.
const AUTO_MERGES: [u32; 2] = [8, 15];

shape! {
    pub(super) struct Strategy { id: String, enabled?: bool }

    pub(super) struct MergeConfig {
        // The one the repository's admins, or its project's, chose.
        chosen("defaultStrategy")?: Option<Strategy>,
        strategies?: Vec<Strategy>,
    }

    /// How a repository's pull requests are merged.
    #[derive(Default)]
    pub(super) struct Settings { config("mergeConfig")?: MergeConfig }

    struct Version { version: String }
    struct AutoMerge { enabled("autoMergeEnabled")?: bool }
}

impl Settings {
    /// The strategies the repository has on, and the one it chose, if that is on.
    pub(super) fn strategies(self) -> (Vec<String>, Option<String>) {
        let Some(config) = self.config else {
            return (Vec::new(), None);
        };
        let on = |one: Strategy| (one.enabled != Some(false)).then_some(one.id);
        let strategies = config.strategies.unwrap_or_default().into_iter();
        (
            strategies.filter_map(on).collect(),
            config.chosen.flatten().and_then(on),
        )
    }
}

/// Data Center's strategies, in the order Althar prefers them, and the way each merges.
const STRATEGIES: [(&str, MergeMethod); 7] = [
    ("squash", MergeMethod::Squash),
    ("squash-ff-only", MergeMethod::Squash),
    ("no-ff", MergeMethod::Merge),
    // Fast-forward where it can, a merge commit where it can't.
    ("ff", MergeMethod::Merge),
    ("rebase-no-ff", MergeMethod::Merge),
    ("rebase-ff-only", MergeMethod::Rebase),
    ("ff-only", MergeMethod::Rebase),
];

/// How the repository lets pull requests be merged: the way it chose first, then in the order Althar prefers.
pub fn merges_of(strategies: &[String], chosen: Option<&str>) -> Vec<MergeMethod> {
    bitbucket::merges_of(&STRATEGIES, strategies, chosen)
}

/// The strategy Althar merges with: the one the repository chose, or else the first Althar prefers that it allows.
pub fn strategy_of(strategies: &[String], chosen: Option<&str>) -> Option<String> {
    bitbucket::strategy_of(&STRATEGIES, strategies, None, chosen)
}

/// Whether a version such as "8.19.1" is at least `wanted`, part by part.
pub fn at_least(version: &str, wanted: &[u32]) -> bool {
    let mut parts = version.split('.');
    for want in wanted {
        let part = parts.next().map_or(Some(0.0), whole_in);
        match part {
            None => return false,
            Some(part) if part < f64::from(*want) => return false,
            Some(part) if part > f64::from(*want) => return true,
            Some(_) => {}
        }
    }
    true
}

/// The whole number a text starts with, as `Number.parseInt` reads it; none where it starts with none.
fn whole_in(text: &str) -> Option<f64> {
    let text = althar_kit::js::trim(text);
    let end = text.find(|one: char| !one.is_ascii_digit());
    let digits = text.get(..end.unwrap_or(text.len()))?;
    digits.parse().ok()
}

impl BitbucketDataCenter {
    /// The server's version, as it says; none where it doesn't.
    async fn version(&self) -> Option<String> {
        let known = || self.version.lock().unwrap_or_else(PoisonError::into_inner);
        let said = known().clone();
        if let Some(said) = said {
            return said;
        }
        let at = properties_at(&self.api);
        let said = self.http.json_as_said::<Version>("GET", &at, None).await;
        let said = said.ok().map(|said| said.version);
        *known() = Some(said.clone());
        said
    }

    /// Whether the server merges a pull request by itself once it can.
    async fn auto_merges(&self) -> bool {
        let version = self.version().await;
        version.is_some_and(|version| at_least(&version, &AUTO_MERGES))
    }

    /// Whether a pull request is set to merge by itself; none where the server couldn't say.
    async fn auto_merge_of(&self, repository: &Repository, number: Num) -> Option<bool> {
        let at = format!("{}/auto-merge", self.pull(repository, number));
        match self.http.get::<AutoMerge>(&at).await {
            Ok(answer) => Some(answer.enabled != Some(false)),
            Err(refused) if refused.status == Some(404) => Some(false),
            Err(_) => None,
        }
    }

    /// A change with whether it is set to merge by itself: asked only where the server has auto-merge; unsaid where it couldn't
    /// say.
    pub(super) async fn with_auto_merge(
        &self,
        repository: &Repository,
        change: ChangeRequest,
    ) -> ChangeRequest {
        if change.state != ChangeState::Open || !self.auto_merges().await {
            return change;
        }
        ChangeRequest {
            auto_merge: self.auto_merge_of(repository, change.number).await,
            ..change
        }
    }

    pub(super) async fn merge_rules(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<MergeRules, ConnectorFailed> {
        let at = self.pull(repository, change.number);
        let merge = format!("{at}/merge");
        let now = self.http.cached::<PullAnswer>(&at);
        let merge = self.http.get::<DataCenterMerge>(&merge);
        let (now, merge) = tokio::try_join!(now, merge)?;
        let reviewers = now.reviewers.unwrap_or_default().into_iter();
        let reviewers = reviewers.map(|one| DataCenterReviewer {
            user: SignedInAs {
                name: one.user.name,
            },
            status: one.status,
        });
        let reviewers: Vec<DataCenterReviewer> = reviewers.collect();
        Ok(data_center_rules_of(&reviewers, &merge))
    }

    /// Why Data Center wouldn't make a merge: 409 is its word for a version out of date and for a merge it won't make, and asking
    /// whether it can says which.
    async fn why_not(&self, at: &str, refused: ConnectorFailed) -> ConnectorFailed {
        let merge = format!("{at}/merge");
        let can = match self.http.get::<DataCenterMerge>(&merge).await {
            Ok(can) if can.can_merge => return refused,
            Ok(can) => can,
            Err(failed) => return failed.nothing_done(),
        };
        let vetoes = can.vetoes.unwrap_or_default().into_iter();
        let words = vetoes.filter_map(|veto| veto.detail.or(veto.summary));
        let words: Vec<String> = words.filter(|words| !words.is_empty()).collect();
        let why = if words.is_empty() {
            refused.message
        } else {
            words.join(" ")
        };
        failed(Reason::Rejected, why)
    }

    pub(super) async fn merge(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let at = self.pull(repository, change.number);
        let now: Result<PullAnswer, _> = self.http.get(&at).await;
        let now = now.map_err(ConnectorFailed::nothing_done)?;
        // The head Althar last saw, or a 409 as GitHub's; the version read guards the moment between.
        if let (Some(seen), Some(head)) = (&change.head_sha, now.head())
            && head != seen
        {
            let short = |sha| althar_kit::js::slice_to(sha, 12);
            let message = format!(
                "The pull request moved on to {} since {} was seen",
                short(head),
                short(seen)
            );
            return Err(failed(Reason::Rejected, message).with_status(409));
        }
        let settings = format!("{}/settings/pull-requests", self.base(repository));
        let settings: Result<Settings, _> = self.http.cached(&settings).await;
        let settings = settings.map_err(ConnectorFailed::nothing_done)?;
        let (enabled, chosen) = settings.strategies();
        let strategy = bitbucket::strategy_of(&STRATEGIES, &enabled, how.method, chosen.as_deref());
        let body = strategy.map_or(json!({}), |one| json!({ "strategyId": one }));
        if how.auto == Some(true) {
            if !self.auto_merges().await {
                let message = "This Bitbucket Data Center has no auto-merge (from 8.15)";
                return Err(failed(Reason::Rejected, message));
            }
            // Data Center merges it once its builds and merge checks pass, as it would by the button.
            let set = format!("{at}/auto-merge");
            self.http.json::<Value>("POST", &set, Some(&body)).await?;
            return Ok(ChangeRequest {
                auto_merge: Some(true),
                ..now.change(repository)?
            });
        }
        let merge = format!("{at}/merge?version={}", now.version);
        let merged = self.http.json::<PullAnswer>("POST", &merge, Some(&body));
        match merged.await {
            Ok(merged) => merged.change(repository),
            Err(refused) if refused.status == Some(409) => Err(self.why_not(&at, refused).await),
            Err(refused) => Err(refused),
        }
    }

    pub(super) async fn merge_ways(
        &self,
        _repository: &Repository,
        _target: &str,
    ) -> Result<MergeWays, ConnectorFailed> {
        let version = self.version().await;
        Ok(MergeWays {
            queue: None,
            auto_merge: self.auto_merges().await,
            server: version.map(|version| format!("Bitbucket Data Center {version}")),
        })
    }

    /// Data Center has no merge queue: Althar's own line stands in, with auto-merge as its merge.
    pub(super) async fn enqueue(
        &self,
        _repository: &Repository,
        _change: &ChangeRequest,
        _how: MergeHow,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let message = "Bitbucket Data Center has no merge queue";
        Err(failed(Reason::Rejected, message))
    }

    pub(super) async fn leave_queue(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let number = change.number;
        if self.auto_merges().await && self.auto_merge_of(repository, number).await == Some(true) {
            let at = format!("{}/auto-merge", self.pull(repository, number));
            match self.http.json::<Value>("DELETE", &at, None).await {
                Err(refused) if refused.status != Some(404) => return Err(refused),
                _ => {}
            }
        }
        Ok(ChangeRequest {
            auto_merge: Some(false),
            ..change.clone()
        })
    }
}
