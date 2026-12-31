//! What happened to a repository's default branch: its head, where it moved or its checks failed there.

use althar_kit::clock::iso_of_millis;

use super::hosts::Unread;
use super::own::Own;
use super::pull_requests::{Place, failed_checks};
use super::{Event, Every, Found, LookAt, Sighting, short};

pub(super) async fn on_branch(
    place: &Place<'_>,
    own: &Own,
    event: &Event,
    at: &LookAt,
) -> Result<Found, Unread> {
    let branch = &place.repository.default_branch;
    let host = place.on.host.as_ref();
    let sha = host.branch_head(place.repository, branch).await?;
    let path = place.on.path.join("/");
    let head = short(&sha, 12);
    let key = format!("{}:{path}@{sha}", place.on.connection_id);
    let sighting = |said: String, is_own: bool| Sighting {
        named: String::new(),
        since: None,
        key: key.clone(),
        url: String::new(),
        title: format!("{branch} at {}", short(&sha, 7)),
        head: Some(sha.clone()),
        at: iso_of_millis(0),
        said,
        is_own,
        by: None,
    };
    let sightings = if event.every == Every::BranchPushed {
        let is_known = at.is_first || at.seen.contains(&key);
        let is_own = !is_known && own.landed(host, place.repository, &sha).await?;
        let said = format!("{branch} of {path} got new commits: its head is {head}.");
        vec![sighting(said, is_own)]
    } else {
        let failed = failed_checks(place, event, &sha).await?;
        let names = failed.join(", ");
        let said = format!("Checks failed on {branch} of {path}, at {head}: {names}.");
        let failing = (!failed.is_empty()).then(|| sighting(said, false));
        failing.into_iter().collect()
    };
    Ok(Found {
        sightings,
        is_whole: true,
        ..Found::default()
    })
}
