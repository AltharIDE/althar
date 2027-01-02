//! What happened to a repository's pull requests, as the event asks: each that it is so of.

use std::collections::{HashMap, HashSet};

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{
    ChangeQuery, CheckState, ChecksOverall, ListedChange, ListedState, Repository, ReviewDecision,
};
use althar_rt_place::connections::Resolved;

use super::filters::PatternTooSlow;
use super::hosts::Unread;
use super::own::Own;
use super::{Event, Every, FIRST_PAGES, Found, LookAt, ReadThrough, Sighting, short, time_of};

/// Pages of an open listing a look reads at most; a listing of merged or closed ones reads its newest page alone.
const PAGES: usize = 3;

/// How many a listing gives at once.
pub(super) const LISTED: usize = 100;

/// Pull requests whose checks a look reads where their listing doesn't say how they stand.
const READ_CHECKS: usize = 20;

/// Pull requests updated since their comments were last read whose comments a look reads, the newest first.
const READ_COMMENTS: usize = 10;

/// How a commit is said, by its first characters.
const SHA: usize = 12;

/// Where a look reads: a repository on its host, and who the person is there.
pub(super) struct Place<'a> {
    pub(super) on: &'a Resolved,
    pub(super) repository: &'a Repository,
    /// Their login, in small letters.
    pub(super) me: &'a str,
}

/// A listing read on from its last, a few pages at most, newest first; whether it was read to its end.
pub(super) async fn listed(
    place: &Place<'_>,
    query: ChangeQuery,
    pages: usize,
) -> Result<(Vec<ListedChange>, bool), ConnectorFailed> {
    let mut read: Vec<ListedChange> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut query = query;
    for _ in 0..pages {
        let host = &place.on.host;
        let list = host.list_changes(place.repository, &query).await?;
        let (before, last) = (read.len(), list.changes.last());
        query.updated_until = last.map(|last| last.change.updated_at.clone());
        for one in list.changes {
            match places.get(&one.change.id).and_then(|at| read.get_mut(*at)) {
                Some(had) => *had = one,
                None => {
                    places.insert(one.change.id.clone(), read.len());
                    read.push(one);
                }
            }
        }
        if !list.more {
            return Ok((read, true));
        }
        // A host that can't read on lists from the newest again: nothing new, nothing more to read.
        if read.len() == before {
            break;
        }
    }
    Ok((read, false))
}

fn query_of(every: Every) -> ChangeQuery {
    let is_ready = matches!(every, Every::PullRequestOpened | Every::ReviewRequested);
    ChangeQuery {
        state: match every {
            Every::PullRequestMerged => ListedState::Merged,
            Every::PullRequestClosed => ListedState::Closed,
            _ => ListedState::Open,
        },
        author: None,
        text: None,
        review_requested: (every == Every::ReviewRequested).then_some(true),
        draft: is_ready.then_some(false),
        updated_until: None,
        limit: LISTED,
    }
}

impl Place<'_> {
    fn called(&self, one: &ListedChange) -> String {
        format!("{}{}", self.on.host.words().prefix, one.change.number.0)
    }

    /// A pull request as a sentence names it.
    fn quoted(&self, one: &ListedChange) -> String {
        format!("{} (titled “{}”)", self.called(one), one.change.title)
    }

    /// One it happened to, by itself and its version, where it can happen to it again.
    fn sighting(&self, one: &ListedChange, version: Option<&str>, said: String) -> Sighting {
        let version = version.map_or_else(String::new, |version| format!("@{version}"));
        Sighting {
            key: format!("{}{version}", self.key_of(one)),
            url: one.change.url.clone(),
            named: format!("#{}", one.change.number.0),
            since: None,
            title: format!("{} {}", self.called(one), one.change.title),
            head: one.change.head_sha.clone(),
            at: one.change.updated_at.clone(),
            said,
            is_own: false,
            by: None,
        }
    }

    /// One, whatever its version, as what is read of it is kept by.
    fn key_of(&self, one: &ListedChange) -> String {
        format!("{}:{}", self.on.connection_id, one.change.id)
    }
}

pub(super) async fn on_pull_requests(
    place: &Place<'_>,
    (ours, own): (&HashSet<String>, &Own),
    event: &Event,
    at: &LookAt,
) -> Result<Found, Unread> {
    let every = event.every;
    let has_ended = matches!(every, Every::PullRequestMerged | Every::PullRequestClosed);
    let pages = match at.is_first {
        _ if has_ended => 1,
        true => FIRST_PAGES,
        false => PAGES,
    };
    let (changes, is_whole) = listed(place, query_of(every), pages).await?;
    // An open one Althar's own task opened is that task's to watch; one that ended is no news to the automation that opened it.
    let is_left = |one: &&ListedChange| match has_ended {
        true => own.opened(&one.change.url),
        false => ours.contains(&one.change.url.to_lowercase()),
    };
    let others = changes.iter().filter(|one| !is_left(one));
    let theirs = event.only.passing(others).await?;
    match every {
        Every::ChecksFailed => return checks_failed(place, event, at, (&theirs, is_whole)).await,
        Every::PullRequestCommented | Every::Mentioned => {
            return commented(place, event, at, &theirs).await;
        }
        _ => {}
    }
    let sighted = |one: &&ListedChange| sighted(place, every, one);
    Ok(Found {
        sightings: theirs.iter().filter_map(sighted).collect(),
        // A listing that doesn't say whether one conflicts can't say it no longer does.
        is_whole: match every {
            _ if has_ended => false,
            Every::PullRequestConflicted => {
                is_whole && theirs.iter().all(|one| one.change.conflicts.is_some())
            }
            _ => is_whole,
        },
        ..Found::default()
    })
}

/// One as its listing says it is so of the event; none where it isn't.
fn sighted(place: &Place<'_>, every: Every, one: &ListedChange) -> Option<Sighting> {
    let quoted = place.quoted(one);
    let (target, head) = (&one.change.target, one.change.head_sha.as_deref());
    let (version, said) = match every {
        Every::PullRequestOpened => {
            let author = one.change.author.as_ref()?;
            if author.login.to_lowercase() == place.me {
                return None;
            }
            let said = format!("Pull request {quoted} was opened by {}.", author.login);
            (None, said)
        }
        Every::ReviewRequested => (
            None,
            format!("Pull request {quoted} asks for the person’s review."),
        ),
        Every::PullRequestPushed => {
            let head = short(head?, SHA);
            let said = format!("Pull request {quoted} got new commits: its head is {head}.");
            (one.change.head_sha.as_deref(), said)
        }
        Every::PullRequestConflicted if one.change.conflicts == Some(true) => (
            head,
            format!("Pull request {quoted} conflicts with {target}."),
        ),
        Every::PullRequestApproved if one.review_decision == Some(ReviewDecision::Approved) => {
            (None, format!("Pull request {quoted} was approved."))
        }
        Every::ChangesRequested
            if one.review_decision == Some(ReviewDecision::ChangesRequested) =>
        {
            let said = format!("A reviewer asked for changes on pull request {quoted}.");
            (None, said)
        }
        Every::PullRequestMerged => (None, format!("Pull request {quoted} merged into {target}.")),
        Every::PullRequestClosed => (
            None,
            format!("Pull request {quoted} was closed without merging."),
        ),
        _ => return None,
    };
    let updated = &one.change.updated_at;
    Some(Sighting {
        by: match every {
            Every::PullRequestMerged | Every::PullRequestClosed => {
                Some(one.ended_at.as_ref().unwrap_or(updated).clone())
            }
            Every::PullRequestOpened | Every::ReviewRequested | Every::PullRequestPushed => {
                Some(updated.clone())
            }
            // Its checks, its conflicts and, on some hosts, its reviews come without its being updated.
            _ => None,
        },
        ..place.sighting(one, version, said)
    })
}

/// Those whose checks failed. Where the listing doesn't say how its checks stand, its head's checks are read, for so many at
/// most; narrowed by which checks fail, those that fail are read for their names, which no listing says.
async fn checks_failed(
    place: &Place<'_>,
    event: &Event,
    at: &LookAt,
    (theirs, is_whole): (&[&ListedChange], bool),
) -> Result<Found, Unread> {
    let by_name = event.only.reads("check");
    let mut is_whole = is_whole;
    let mut read = 0;
    let mut sightings = Vec::new();
    for one in theirs {
        let Some(head) = &one.change.head_sha else {
            continue;
        };
        let has_failed = one.checks == Some(ChecksOverall::Failed);
        let is_failing = if one.checks.is_some() && !(by_name && has_failed) {
            has_failed
        } else if read >= READ_CHECKS {
            is_whole = false;
            // Failing before it was turned on, whichever check did: read by a later look, it isn't new.
            at.is_first && has_failed
        } else {
            read += 1;
            !failed_checks(place, event, head).await?.is_empty()
        };
        if is_failing {
            let quoted = place.quoted(one);
            let head = head.as_str();
            let short = short(head, SHA);
            let said = format!("Checks failed on pull request {quoted}, at its head {short}.");
            sightings.push(place.sighting(one, Some(head), said));
        }
    }
    Ok(Found {
        sightings,
        is_whole,
        ..Found::default()
    })
}

/// The names of the checks that failed at a commit, where what the event is narrowed to holds of them; else none.
pub(super) async fn failed_checks(
    place: &Place<'_>,
    event: &Event,
    sha: &str,
) -> Result<Vec<String>, Unread> {
    let checks = place.on.host.checks(place.repository, sha, false).await?;
    let failed = checks.into_iter();
    let failed = failed.filter(|check| check.state == CheckState::Failed);
    let names: Vec<String> = failed.map(|check| check.name).collect();
    let known = vec![("check", names.iter().map(String::as_str).collect())];
    let passes = !names.is_empty() && event.only.passes(&known).await?;
    Ok(if passes { names } else { Vec::new() })
}

/// What others wrote on them since it was turned on. Only those updated since they were last read can have new comments: the
/// newest few of them, the others at the next look.
async fn commented(
    place: &Place<'_>,
    event: &Event,
    at: &LookAt,
    theirs: &[&ListedChange],
) -> Result<Found, Unread> {
    let since = time_of(&at.since);
    let is_mention = event.every == Every::Mentioned;
    let mut sightings = Vec::new();
    let mut read = Vec::new();
    let is_due = |one: &&&ListedChange| {
        let after = at.read.get(&place.key_of(one)).copied();
        time_of(&one.change.updated_at) >= after.unwrap_or(since)
    };
    for one in theirs.iter().filter(is_due).take(READ_COMMENTS) {
        let on = place.key_of(one);
        let mut found = Vec::new();
        let host = &place.on.host;
        let activity = host.activity(place.repository, one.change.number, None);
        for comment in activity.await?.comments {
            let login = &comment.author.login;
            let is_theirs = comment.author.bot || login.to_lowercase() == place.me;
            if time_of(&comment.at) <= since || is_theirs {
                continue;
            }
            if is_mention && !(host.hosting().mentions)(&comment.body, place.me) {
                continue;
            }
            let known = vec![
                ("comment", vec![comment.body.as_str()]),
                ("commenter", vec![login.as_str()]),
            ];
            if !event.only.passes(&known).await? {
                continue;
            }
            let did = match is_mention {
                true => "mentioned the person",
                false => "commented",
            };
            let link = comment.url.map(|url| format!(" ({url})"));
            let link = link.unwrap_or_default();
            let said = format!("{login} {did} on pull request {}{link}.", place.quoted(one));
            let key = format!("{on}:{}", comment.id);
            found.push(key.clone());
            sightings.push(Sighting {
                key,
                by: Some(comment.at.clone()),
                at: comment.at,
                ..place.sighting(one, None, said)
            });
        }
        read.push(ReadThrough { on, found });
    }
    Ok(Found {
        sightings,
        is_whole: false,
        read,
    })
}

impl From<PatternTooSlow> for Unread {
    fn from(slow: PatternTooSlow) -> Self {
        Self::Slow(slow)
    }
}
