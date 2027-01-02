//! What a run of reviews is on (`subjectsOf`, packages/runtime/src/workflow/tasks/automations.ts): the open pull requests of
//! the project's repositories that others opened and the automation hasn't reviewed, none a task of the project's follows or
//! reviews; and, where it reviews what is pushed to those it has, each whose head moved on since, once nothing reviews it.

use std::collections::{HashMap, HashSet};

use althar_connectors::model::{ChangeQuery, ListedChange, ListedState};
use althar_record::rusqlite::Connection;
use althar_rt_place::code_hosts::pull_request_list::failure_words;
use althar_rt_place::connections::{HostOf, Resolved};
use althar_rt_store::reads::rows;
use althar_rt_store::{Lane, ReadError};

use super::hosts::{Unread, bindings_of};
use super::pull_requests::{LISTED, Place, listed};
use super::{Around, Event, Sighting, Unsighted};

/// Pages of a listing one reads at most, newest first.
const PAGES: usize = 5;

const NONE_REVIEWABLE: &str =
    "None of the project’s repositories is on a host connected for pull request reviews.";

/// What an automation reviews.
pub(in crate::automations) struct Wanted<'a> {
    pub(in crate::automations) automation_id: &'a str,
    pub(in crate::automations) project_id: &'a str,
    /// Those alone that ask for the person's review.
    pub(in crate::automations) is_requested: bool,
    /// What is pushed to those it reviewed, too.
    pub(in crate::automations) reviews_pushes: bool,
    /// The event it reviews on, whose filters narrow which; none for one at a time.
    pub(in crate::automations) event: Option<&'a Event>,
    /// What was open when it started listening, which a look that found it doesn't review.
    pub(in crate::automations) before: &'a HashSet<String>,
}

/// What it found, the oldest first.
#[derive(Debug, Default)]
pub(in crate::automations) struct Reviewable {
    pub(in crate::automations) subjects: Vec<Sighting>,
    /// Whether any repository listed one at all.
    pub(in crate::automations) has_any: bool,
    /// The repositories it couldn't read to their end, each with how many were read.
    pub(in crate::automations) short: Vec<(String, usize)>,
    /// Why some couldn't be listed.
    pub(in crate::automations) failed: Vec<String>,
    /// Every failure was the network's or the host's limit, which pass by themselves.
    pub(in crate::automations) is_passing: bool,
    /// Every one it could review, those it had before too.
    pub(in crate::automations) keys: Vec<String>,
}

/// One it had: the head its latest review saw, and whether that review is over. None where it only skipped it or missed it,
/// so never reviewed it.
type Had = Option<(Option<String>, bool)>;

/// What the store says of those it finds.
struct Kept {
    bindings: Vec<(String, String)>,
    /// Those a task of the project's follows or reviews, by their links in small letters.
    known: HashSet<String>,
    /// Those being reviewed now, by this automation or anyone: new pushes wait for that to end.
    reviewing: HashSet<String>,
    ours: HashSet<String>,
    had: HashMap<String, Had>,
}

fn kept(connection: &Connection, project_id: &str, automation_id: &str) -> Result<Kept, ReadError> {
    let links = "SELECT lower(x.url), x.kind, k.state = 'open' FROM external_links x JOIN tasks k ON k.id = x.task_id
        WHERE x.project_id = ?1 AND x.kind IN ('review', 'change')";
    let links: Vec<(String, String, bool)> = rows(connection, links, [project_id], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    let of = |wanted: &dyn Fn(&str, bool) -> bool| {
        let links = links.iter().filter(|(_, kind, open)| wanted(kind, *open));
        links.map(|(url, ..)| url.clone()).collect()
    };
    let runs = "SELECT o.subject, o.state, o.head, k.state FROM automation_occurrences o LEFT JOIN tasks k ON k.id = o.task_id
        WHERE o.automation_id = ?1 AND o.subject <> '' ORDER BY o.fired_at, o.rowid";
    type Run = (String, String, Option<String>, Option<String>);
    let runs: Vec<Run> = rows(connection, runs, [automation_id], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    let mut had: HashMap<String, Had> = HashMap::new();
    for (subject, state, head, task) in runs {
        if matches!(state.as_str(), "skipped" | "missed") {
            had.entry(subject).or_default();
            continue;
        }
        let is_going = matches!(state.as_str(), "starting" | "running");
        let is_over = !is_going && task.as_deref() != Some("open");
        had.insert(subject, Some((head, is_over)));
    }
    Ok(Kept {
        bindings: bindings_of(connection, project_id)?,
        known: of(&|_, _| true),
        reviewing: of(&|kind, open| kind == "review" && open),
        ours: of(&|kind, _| kind == "change"),
        had,
    })
}

impl Kept {
    /// The head its latest review of one saw, where it is reviewed again: at a new head, once nothing reviews it.
    fn again(&self, key: &str, url: &str, one: &ListedChange) -> Option<&str> {
        let (head, is_over) = self.had.get(key)?.as_ref()?;
        let (seen, now) = (head.as_deref()?, one.change.head_sha.as_deref()?);
        let is_free = !self.reviewing.contains(url) && !self.ours.contains(url);
        (*is_over && seen != now && is_free).then_some(seen)
    }
}

/// A repository's open pull requests by others, as many as were read, and whether that was all of them.
struct Read {
    others: Vec<ListedChange>,
    read: usize,
    is_whole: bool,
}

async fn read(around: Around<'_>, on: &Resolved, wanted: &Wanted<'_>) -> Result<Read, Unread> {
    let (info, _) = around.connections.adapters(&on.connection_id).await?;
    let me = info.login.to_lowercase();
    let repository = on.host.repository(&on.path).await?;
    let place = Place {
        on,
        repository: &repository,
        me: &me,
    };
    let query = ChangeQuery {
        state: ListedState::Open,
        author: None,
        text: None,
        review_requested: wanted.is_requested.then_some(true),
        draft: Some(false),
        updated_until: None,
        limit: LISTED,
    };
    let (changes, is_whole) = listed(&place, query, PAGES).await?;
    let read = changes.len();
    let is_theirs = |one: &&ListedChange| {
        let author = one.change.author.as_ref();
        author.is_some_and(|author| author.login.to_lowercase() != me)
    };
    let others = changes.iter().filter(is_theirs);
    let others: Vec<ListedChange> = match wanted.event {
        Some(event) => {
            let passing = event.only.passing(others).await.map_err(Unread::Slow)?;
            passing.into_iter().cloned().collect()
        }
        None => others.cloned().collect(),
    };
    Ok(Read {
        others,
        read,
        is_whole,
    })
}

/// Lists what an automation reviews next.
pub(in crate::automations) async fn reviewable(
    around: Around<'_>,
    wanted: Wanted<'_>,
) -> Result<Result<Reviewable, Unsighted>, ReadError> {
    let project = wanted.project_id.to_owned();
    let automation = wanted.automation_id.to_owned();
    let reading = move |connection: &Connection| kept(connection, &project, &automation);
    let kept = around.reads.run(Lane::Background, reading).await?;
    let mut found = Reviewable {
        is_passing: true,
        ..Reviewable::default()
    };
    let mut reached = 0;
    for (name, remotes) in &kept.bindings {
        let remotes: Vec<String> = serde_json::from_str(remotes).unwrap_or_default();
        let place = around.connections.host_of(&remotes, HostOf::default());
        let Some(on) = place.await?.filter(|on| on.host.capabilities().reviews) else {
            continue;
        };
        reached += 1;
        let words = on.host.words();
        let read = match read(around, &on, &wanted).await {
            Ok(read) => read,
            Err(unread) => {
                found.is_passing &= unread.is_passing();
                found.failed.push(match &unread {
                    Unread::Host(failed) => failure_words(failed, words.noun),
                    Unread::Slow(slow) => slow.words(),
                    Unread::Store(error) => {
                        tracing::warn!(%error, "What an automation reviews couldn't be listed");
                        format!("{name} couldn't be listed.")
                    }
                });
                continue;
            }
        };
        if !read.is_whole {
            found.short.push((name.clone(), read.read));
        }
        found.has_any |= read.read > 0;
        for one in &read.others {
            let change = &one.change;
            let key = format!("{}:{}", on.connection_id, change.id);
            let url = change.url.to_lowercase();
            let again = wanted
                .reviews_pushes
                .then(|| kept.again(&key, &url, one))
                .flatten();
            if kept.known.contains(&url) && again.is_none() {
                continue;
            }
            found.keys.push(key.clone());
            let was_there = kept.had.contains_key(&key) || wanted.before.contains(&key);
            if again.is_none() && was_there {
                continue;
            }
            found.subjects.push(Sighting {
                key,
                url: change.url.clone(),
                named: format!("#{}", change.number.0),
                title: format!("{}{} {}", words.prefix, change.number.0, change.title),
                head: change.head_sha.clone(),
                since: again.map(str::to_owned),
                at: change.updated_at.clone(),
                ..Sighting::default()
            });
        }
    }
    let why = if reached == 0 {
        found.is_passing = false;
        NONE_REVIEWABLE.to_owned()
    } else if found.subjects.is_empty() && !found.failed.is_empty() {
        found.failed.join(" ")
    } else {
        // By its number where only one of its repositories can have it, else by its link.
        if reached > 1 {
            for one in &mut found.subjects {
                one.named.clone_from(&one.url);
            }
        }
        found.subjects.sort_by(|a, b| a.at.cmp(&b.at));
        return Ok(Ok(found));
    };
    Ok(Err(Unsighted {
        why,
        is_passing: found.is_passing,
    }))
}
