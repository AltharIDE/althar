//! What happened on the project's trackers, for an issue's event.

use althar_connectors::model::{Issue, IssueQuery, IssueState, Product};
use althar_connectors::products::info_of;
use althar_record::rusqlite::Connection;
use althar_rt_place::connections::FoundIssues;
use althar_rt_read::project;
use althar_rt_store::{Lane, ReadError};

use super::filters::PatternTooSlow;
use super::own::{Filed, Own};
use super::{Around, Event, Every, FIRST_PAGES, LookAt, Sighted, Sighting, Unsighted, time_of};

/// Issues a look reads, but its first, which reads them to the end.
const ISSUES: usize = 50;

/// Issues a page holds, where more than one is read.
const PAGE: usize = 100;

fn query_of(event: &Event, at: &LookAt) -> IssueQuery {
    let (label, compared) = &event.label;
    // Opened ones are known by when they were made, so its first look needs no more of them than any.
    let limit = if at.is_first { PAGE } else { ISSUES };
    match event.every {
        Every::IssueOpened => IssueQuery {
            updated_since: Some(at.since.clone()),
            ..IssueQuery::of(IssueState::Open, ISSUES)
        },
        Every::IssueAssigned => IssueQuery {
            mine: Some(true),
            ..IssueQuery::of(IssueState::Open, limit)
        },
        // Only the label itself is one a tracker finds issues by: one that contains it, or matches it, is read of each issue.
        _ if compared.is_exact() => IssueQuery {
            labels: Some(vec![label.clone()]),
            ..IssueQuery::of(IssueState::Open, limit)
        },
        _ => IssueQuery::of(IssueState::Open, PAGE),
    }
}

pub(super) async fn on_trackers(
    around: Around<'_>,
    event: &Event,
    at: &LookAt,
) -> Result<Result<Sighted, Unsighted>, ReadError> {
    let (project_id, automation) = (at.project_id.clone(), at.automation_id.clone());
    let kept = move |connection: &Connection| {
        let tracker = project::tracker(connection, &project_id)?;
        let own = Own::of(connection, &automation)?;
        Ok((tracker.map(|tracker| tracker.connection_id), own))
    };
    let (bound, own) = around.reads.run(Lane::Background, kept).await?;
    let query = query_of(event, at);
    let find = |next| {
        let bound = bound.as_deref();
        let connections = around.connections;
        connections.find_issues(&at.project_id, bound, &query, next)
    };
    let mut found = find(None).await?;
    let pages = if query.limit == PAGE { FIRST_PAGES } else { 1 };
    for _ in 1..pages {
        let Some(next) = found.next.take() else {
            break;
        };
        let more = find(Some(next)).await?;
        found.issues.extend(more.issues);
        found.failed.extend(more.failed);
        found.next = more.next;
    }
    if found.issues.is_empty() && !found.failed.is_empty() {
        return Ok(Err(Unsighted {
            why: found.failed.join(" "),
            is_passing: false,
        }));
    }
    Ok(match news(event, at, &own, &found).await {
        Ok(sightings) => Ok(Sighted {
            sightings,
            is_whole: event.every != Every::IssueOpened
                && found.next.is_none()
                && found.failed.is_empty(),
            failed: found.failed,
            is_passing: true,
            read: Vec::new(),
        }),
        Err(slow) => Err(Unsighted {
            why: slow.words(),
            is_passing: false,
        }),
    })
}

/// Those of the issues found that the event is so of.
async fn news(
    event: &Event,
    at: &LookAt,
    own: &Own,
    found: &FoundIssues,
) -> Result<Vec<Sighting>, PatternTooSlow> {
    let since = time_of(&at.since);
    let mut sightings = Vec::new();
    for (product, issue) in &found.issues {
        let known = vec![
            ("title", vec![issue.title.as_str()]),
            ("label", issue.labels.iter().map(String::as_str).collect()),
        ];
        if !is_labelled(event, &issue.labels).await? || !event.only.passes(&known).await? {
            continue;
        }
        let key = format!("{product}:{}", issue.reference);
        // One its own agent filed is no news as it opens, or for a label or someone it was filed with.
        if let Some(filed) = own.issues.get(&key)
            && was_filed_so(event, filed).await?
        {
            continue;
        }
        // Opened since it was turned on, where the tracker says when it was made; else one it hadn't seen.
        let made = issue.created_at.as_deref();
        if event.every == Every::IssueOpened && made.is_some_and(|made| time_of(made) <= since) {
            continue;
        }
        sightings.push(Sighting {
            named: String::new(),
            since: None,
            key,
            url: issue.url.clone(),
            title: format!("{} {}", issue.key, issue.title),
            head: None,
            at: made.unwrap_or(&issue.updated_at).to_owned(),
            said: said(event, *product, issue),
            is_own: false,
            // Labelled or assigned, it was updated; asked only where there are more than a look reads.
            by: found.next.as_ref().map(|_| issue.updated_at.clone()),
        });
    }
    Ok(sightings)
}

/// Whether an issue has the label its automation waits for, where it waits for one its search couldn't ask for.
async fn is_labelled(event: &Event, labels: &[String]) -> Result<bool, PatternTooSlow> {
    let (_, compared) = &event.label;
    if event.every != Every::IssueLabeled || compared.is_exact() {
        return Ok(true);
    }
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    compared.holds(&labels).await
}

/// Whether what happened to an issue is how one of its own runs filed it.
async fn was_filed_so(event: &Event, filed: &Filed) -> Result<bool, PatternTooSlow> {
    match event.every {
        Every::IssueOpened => Ok(true),
        Every::IssueAssigned => Ok(filed.is_assigned),
        _ => {
            let labels: Vec<&str> = filed.labels.iter().map(String::as_str).collect();
            event.label.1.holds(&labels).await
        }
    }
}

fn said(event: &Event, product: Product, issue: &Issue) -> String {
    let on = info_of(product).name;
    let named = format!("{} (titled “{}”) on {on}", issue.key, issue.title);
    match event.every {
        Every::IssueOpened => format!("Issue {named} was opened."),
        Every::IssueAssigned => format!("Issue {named} was assigned to the person."),
        _ => {
            let (label, compared) = &event.label;
            let labels = match compared.is_exact() {
                true => label.clone(),
                false => issue.labels.join("”, “"),
            };
            format!("Issue {named} is labelled “{labels}”.")
        }
    }
}
