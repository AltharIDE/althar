//! Issues found for a project as they are narrowed, on the trackers it draws on: newest change first across them, a page read
//! on from where the one before stopped on each; one that couldn't be searched said (`find`, packages/runtime/src/connections/
//! issues/issues.ts).

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{Container, Issue, IssueFilter, IssueQuery, Product};
use althar_connectors::products::info_of;
use althar_kit::js::trim;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::ReadError;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::join_all;

use super::{Connections, Tracking};
use crate::issues::fields::same;
use crate::issues::keys::{in_repositories, keys_for};
use crate::issues::words::failed_words;

/// Where a search stopped on a tracker: the page it was on, by its tracker's cursor, and how many of it were given.
#[derive(Clone, Debug, Default)]
struct Stopped {
    at: Option<String>,
    skip: usize,
}

/// Where a search goes on from, on each tracker with more to read, by its connection, in the order they were searched.
#[derive(Clone, Debug)]
pub struct Next(Vec<(String, Stopped)>);

impl Next {
    fn of(&self, connection_id: &str) -> Option<&Stopped> {
        let its = self.0.iter().find(|(id, _)| id == connection_id);
        its.map(|(_, stopped)| stopped)
    }

    /// As an agent is given it, to read on with: what the TypeScript's reads too.
    pub fn cursor(&self) -> String {
        let stopped = |(id, one): &(String, Stopped)| {
            let at = one.at.as_deref().map_or(Json::Null, Json::from);
            let skip = Json::Number(one.skip as f64);
            (id.clone(), fields! { "at" => at, "skip" => skip })
        };
        let all = Json::Fields(self.0.iter().map(stopped).collect());
        URL_SAFE_NO_PAD.encode(all.text())
    }

    /// Where a cursor says a search stopped; none for one no search gave.
    pub fn read(cursor: &str) -> Option<Self> {
        let text = String::from_utf8(URL_SAFE_NO_PAD.decode(cursor).ok()?).ok()?;
        let read = Json::parse(&text).ok()?;
        let stopped = |(id, one): &(String, Json)| {
            let at = match one.get("at")? {
                Json::Null => None,
                Json::Text(at) => Some(at.clone()),
                _ => return None,
            };
            let Json::Number(skip) = one.get("skip")? else {
                return None;
            };
            let skip = *skip as usize;
            Some((id.clone(), Stopped { at, skip }))
        };
        let all: Option<Vec<_>> = read.fields()?.iter().map(stopped).collect();
        all.map(Self)
    }
}

/// Where a search is narrowed to, as an agent names it.
#[derive(Clone, Debug, Default)]
pub struct Within {
    /// A tracker, by its product's name or a workspace's; the project's own where none is named.
    pub tracker: Option<String>,
    /// Where on it, by key or name: a team, a project, a repository, a list.
    pub container: Option<String>,
    /// Only these, by their keys, in this order.
    pub keys: Option<Vec<String>>,
}

/// What a search found.
pub struct FoundIssues {
    /// Each, with its tracker's product, newest change first.
    pub issues: Vec<(Product, Issue)>,
    /// Each tracker that couldn't be searched, and why.
    pub failed: Vec<String>,
    /// Where it goes on; none where all of them were read to their end.
    pub next: Option<Next>,
}

/// A page of a tracker's, from where it was read on.
struct Page {
    connection_id: String,
    product: Product,
    at: Stopped,
    next: Option<String>,
    left: Vec<Issue>,
    taken: usize,
}

impl Page {
    fn head(&self) -> Option<&Issue> {
        self.left.get(self.taken)
    }

    /// Where it goes on; none where all it has was given.
    fn stopped(&self) -> Option<Stopped> {
        if self.taken < self.left.len() {
            return Some(Stopped {
                at: self.at.at.clone(),
                skip: self.at.skip + self.taken,
            });
        }
        let at = self.next.clone()?;
        Some(Stopped {
            at: Some(at),
            skip: 0,
        })
    }
}

impl Connections {
    /// One page of what a query finds: on `bound`, the tracker the project is bound to, and its repository's; bound to none,
    /// on every tracker connected. The query's container and cursor are each tracker's own, given here.
    pub async fn find_issues(
        &self,
        project_id: &str,
        bound: Option<&str>,
        query: &IssueQuery,
        from: Option<Next>,
    ) -> Result<FoundIssues, ReadError> {
        let within = Within::default();
        self.search_issues(project_id, bound, (query, &within), from)
            .await
    }

    /// The same, where `within` narrows it to.
    pub async fn search_issues(
        &self,
        project_id: &str,
        bound: Option<&str>,
        (query, within): (&IssueQuery, &Within),
        from: Option<Next>,
    ) -> Result<FoundIssues, ReadError> {
        let limit = within.keys.as_ref().map_or(query.limit, Vec::len);
        // A repository that can't be told leaves the others' issues found.
        let host = self
            .project_repository(project_id)
            .await
            .unwrap_or_default();
        let repository = |id: &str| {
            let host = host.as_ref().filter(|host| host.connection_id == id);
            host.map(|host| host.path.join("/"))
        };
        let mut trackers = self.trackers().await?;
        let named = within.tracker.as_deref().map(trim);
        let named = named.filter(|named| !named.is_empty());
        trackers.retain(|one| {
            if let Some(named) = named {
                return is_named(one, named);
            }
            let its = repository(&one.connection_id);
            let is_bound = bound.is_none_or(|bound| bound == one.connection_id) || its.is_some();
            // A code host's issues are searched in the project's own repository.
            is_bound && (!in_repositories(one.product) || its.is_some())
        });
        if let Some(typed) = within.tracker.as_ref().filter(|_| named.is_some())
            && trackers.is_empty()
        {
            return Ok(FoundIssues {
                issues: Vec::new(),
                failed: vec![format!("No tracker called {typed} is connected.")],
                next: None,
            });
        }
        let pages = trackers.iter().map(|one| async {
            // A run of keys is looked for only where its keys can be.
            let keys = within.keys.as_ref();
            let keys = keys.map(|keys| keys_for(one.product, keys));
            if keys.as_ref().is_some_and(Vec::is_empty) {
                return Ok(None);
            }
            let at = match &from {
                None => Stopped::default(),
                // Read to its end by a page before.
                Some(next) => match next.of(&one.connection_id) {
                    Some(at) => at.clone(),
                    None => return Ok(None),
                },
            };
            let its = repository(&one.connection_id).filter(|_| in_repositories(one.product));
            let container = within.container.as_deref().map(trim);
            let container = container.filter(|typed| !typed.is_empty());
            let container = match container {
                None => its,
                Some(typed) => Some(container_named(one, typed).await?),
            };
            let query = IssueQuery {
                keys: keys.or_else(|| query.keys.clone()),
                container,
                limit,
                ..query.clone()
            };
            page(one, query, at).await.map(Some)
        });
        let (mut failed, mut pages_read) = (Vec::new(), Vec::new());
        for read in join_all(pages).await {
            match read {
                Ok(page) => pages_read.extend(page),
                Err(why) => failed.push(why),
            }
        }
        let mut issues = newest(&mut pages_read, limit);
        let left = pages_read.iter();
        let left = left.filter_map(|page| Some((page.connection_id.clone(), page.stopped()?)));
        let left: Vec<(String, Stopped)> = left.collect();
        if let Some(keys) = &within.keys {
            issues.sort_by_key(|(_, issue)| place_among(keys, issue));
        }
        Ok(FoundIssues {
            issues,
            failed,
            next: (!left.is_empty()).then_some(Next(left)),
        })
    }
}

/// Whether a tracker is the one a person named: by its product, its service, its name, or its workspace.
fn is_named(one: &Tracking, typed: &str) -> bool {
    let typed = typed.to_lowercase();
    let info = info_of(one.product);
    let workspace = one.workspace.as_ref();
    let beside = workspace.map_or("", |workspace| &workspace.name);
    let mut names = vec![
        one.product.as_str().to_owned(),
        info.service.as_str().to_owned(),
        info.name.to_lowercase(),
        format!("{} ({beside})", info.name).to_lowercase(),
    ];
    names.extend(workspace.map(|workspace| workspace.key.to_lowercase()));
    names.extend(workspace.map(|workspace| workspace.name.to_lowercase()));
    names.contains(&typed)
}

/// Where on a tracker a search looks, by what was typed for it: its id, its key or its name; or that it has nowhere called so.
async fn container_named(one: &Tracking, typed: &str) -> Result<String, String> {
    // A repository is its own path, listed or not.
    if in_repositories(one.product) && typed.contains('/') {
        return Ok(typed.to_owned());
    }
    let containers = one.tracker.containers().await;
    let containers = containers.map_err(|failed| couldnt(one.product, &failed))?;
    let found = container_among(&containers, typed);
    found.map(|found| found.id.clone()).ok_or_else(|| {
        let name = info_of(one.product).name;
        format!("{name} has nowhere called {typed} for issues.")
    })
}

/// A container by what was typed for it: its id, its key or its name, in any case.
pub fn container_among<'a>(containers: &'a [Container], typed: &str) -> Option<&'a Container> {
    let by = |is: &dyn Fn(&Container) -> bool| containers.iter().find(|one| is(one));
    by(&|one| same(&one.id, typed))
        .or_else(|| by(&|one| one.key.as_ref().is_some_and(|key| same(key, typed))))
        .or_else(|| by(&|one| same(&one.name, typed)))
}

fn couldnt(product: Product, failed: &ConnectorFailed) -> String {
    let name = info_of(product).name;
    format!("Couldn’t search {name}: {}.", failed_words(failed))
}

/// Where an issue stands among the keys asked for: last where it is none of them.
fn place_among(keys: &[String], issue: &Issue) -> usize {
    let at = |key: &str| {
        let is_it = |one: &String| one.to_lowercase() == key.to_lowercase();
        keys.iter().rposition(is_it)
    };
    at(&issue.key)
        .or_else(|| at(&issue.reference))
        .unwrap_or(usize::MAX)
}

/// A page of one tracker's, or why it couldn't be searched.
async fn page(one: &Tracking, query: IssueQuery, at: Stopped) -> Result<Page, String> {
    let name = info_of(one.product).name;
    let query = IssueQuery {
        cursor: at.at.clone(),
        ..query
    };
    // A filter it has no field for isn't dropped: it isn't searched, and says why.
    let cant = one.tracker.capabilities().unfindable(&query);
    if !cant.is_empty() {
        let cant: Vec<&str> = cant.into_iter().map(said).collect();
        let cant = cant.join(" or ");
        return Err(format!(
            "{name} wasn’t searched: it can’t find issues by {cant}."
        ));
    }
    let page = one.tracker.find(&query).await;
    let page = page.map_err(|failed| couldnt(one.product, &failed))?;
    Ok(Page {
        connection_id: one.connection_id.clone(),
        product: one.product,
        next: page.next,
        left: page.issues.into_iter().skip(at.skip).collect(),
        at,
        taken: 0,
    })
}

/// The newest of all the pages, for as long as each still has what comes next: one whose page ran out with more to read stops
/// it, as what it has next could be newer than another's.
fn newest(pages: &mut [Page], limit: usize) -> Vec<(Product, Issue)> {
    let mut issues = Vec::new();
    while issues.len() < limit {
        if pages
            .iter()
            .any(|page| page.head().is_none() && page.next.is_some())
        {
            break;
        }
        let mut best: Option<(usize, &Issue)> = None;
        for (at, page) in pages.iter().enumerate() {
            let is_newer =
                |head: &&Issue| best.is_none_or(|(_, best)| head.updated_at > best.updated_at);
            if let Some(head) = page.head().filter(is_newer) {
                best = Some((at, head));
            }
        }
        let Some((at, issue)) = best.map(|(at, issue)| (at, issue.clone())) else {
            break;
        };
        if let Some(page) = pages.get_mut(at) {
            page.taken += 1;
            issues.push((page.product, issue));
        }
    }
    issues
}

/// What issues can't be found by, in words.
const fn said(filter: IssueFilter) -> &'static str {
    match filter {
        IssueFilter::Text => "words",
        IssueFilter::Labels => "labels",
        IssueFilter::Status => "status",
        IssueFilter::Project => "project",
        IssueFilter::Milestone => "milestone",
        IssueFilter::Cycle => "cycle",
        IssueFilter::Assignee => "assignee",
        IssueFilter::Priority => "priority",
        IssueFilter::Parent => "parent",
        IssueFilter::UpdatedSince => "when they changed",
        IssueFilter::Keys => "key",
    }
}
