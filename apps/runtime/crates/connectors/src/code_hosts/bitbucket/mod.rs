//! Bitbucket, whose two products share a name and little else: Cloud, over its REST API 2.0, and Data Center, a company's own
//! server, over its REST API 1.0. What each requires before a merge is worked out in one place (`rules`).

pub mod cloud;
pub mod data_center;
mod rules;

pub use rules::{
    CloudKnown, CloudParticipants, CloudRestrictions, DataCenterMerge, DataCenterReviewer,
    cloud_rules_of, data_center_rules_of, glob_takes,
};

use crate::model::MergeMethod;

/// A product's strategies, in the order Althar prefers them, and the way each merges.
type Strategies = [(&'static str, MergeMethod)];

fn allowed<'a>(
    of: &'a Strategies,
    strategies: &'a [String],
) -> impl Iterator<Item = (&'static str, MergeMethod)> + Clone + 'a {
    let allows = |(strategy, _): &(&str, MergeMethod)| strategies.iter().any(|one| one == strategy);
    of.iter().copied().filter(allows)
}

/// How pull requests may be merged: the way that was chosen first, then in the order Althar prefers.
fn merges_of(of: &Strategies, strategies: &[String], chosen: Option<&str>) -> Vec<MergeMethod> {
    let allowed = allowed(of, strategies);
    let first = allowed
        .clone()
        .filter(|(strategy, _)| Some(*strategy) == chosen);
    let mut merges = Vec::new();
    for (_, method) in first.chain(allowed) {
        if !merges.contains(&method) {
            merges.push(method);
        }
    }
    merges
}

/// The strategy Althar merges with: for the way asked for, where one that does it is allowed; else the one that was chosen; else
/// the first Althar prefers.
fn strategy_of(
    of: &Strategies,
    strategies: &[String],
    asked: Option<MergeMethod>,
    chosen: Option<&str>,
) -> Option<String> {
    let mut asked_for = allowed(of, strategies).filter(|(_, method)| Some(*method) == asked);
    let asked_for = asked_for.next().map(|(strategy, _)| strategy);
    let chosen = chosen.filter(|chosen| strategies.iter().any(|one| one == chosen));
    let first = || allowed(of, strategies).next().map(|(first, _)| first);
    let strategy = asked_for.or(chosen).or_else(first);
    strategy.map(str::to_owned)
}
