//! Issues found for a project as they are narrowed, on the trackers it draws on: newest change first across them, a page read
//! on from where the one before stopped on each; one that couldn't be searched said (`find`, packages/runtime/src/connections/
//! issues/issues.ts).

use std::collections::BTreeMap;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{Issue, IssueFilter, IssueQuery, Product};
use althar_connectors::products::info_of;
use althar_connectors::trackers::tracker_capabilities;
use althar_kit::js::pattern::Pattern;
use althar_rt_store::ReadError;
use futures_util::future::join_all;

use super::{Connections, Tracking};

/// Where a search stopped on a tracker: the page it was on, by its tracker's cursor, and how many of it were given.
#[derive(Clone, Debug, Default)]
struct Stopped {
    at: Option<String>,
    skip: usize,
}

/// Where a search goes on from, on each tracker with more to read, by its connection.
#[derive(Clone, Debug)]
pub struct Next(BTreeMap<String, Stopped>);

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
        trackers.retain(|one| {
            let its = repository(&one.connection_id);
            let is_bound = bound.is_none_or(|bound| bound == one.connection_id) || its.is_some();
            // A code host's issues are searched in the project's own repository.
            is_bound && (!in_repositories(one.product) || its.is_some())
        });
        let pages = trackers.iter().map(|one| async {
            let at = match &from {
                None => Stopped::default(),
                // Read to its end by a page before.
                Some(next) => match next.0.get(&one.connection_id) {
                    Some(at) => at.clone(),
                    None => return Ok(None),
                },
            };
            let its = repository(&one.connection_id).filter(|_| in_repositories(one.product));
            page(one, its, query, at).await.map(Some)
        });
        let (mut failed, mut pages_read) = (Vec::new(), Vec::new());
        for read in join_all(pages).await {
            match read {
                Ok(page) => pages_read.extend(page),
                Err(why) => failed.push(why),
            }
        }
        let issues = newest(&mut pages_read, query.limit);
        let left = pages_read.iter();
        let left = left.filter_map(|page| Some((page.connection_id.clone(), page.stopped()?)));
        let left: BTreeMap<String, Stopped> = left.collect();
        Ok(FoundIssues {
            issues,
            failed,
            next: (!left.is_empty()).then_some(Next(left)),
        })
    }
}

fn in_repositories(product: Product) -> bool {
    tracker_capabilities(product).is_some_and(|its| its.repositories)
}

/// A page of one tracker's, or why it couldn't be searched.
async fn page(
    one: &Tracking,
    container: Option<String>,
    query: &IssueQuery,
    at: Stopped,
) -> Result<Page, String> {
    let name = info_of(one.product).name;
    let query = IssueQuery {
        container,
        cursor: at.at.clone(),
        ..query.clone()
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
    let page =
        page.map_err(|failed| format!("Couldn’t search {name}: {}.", failed_words(&failed)))?;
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

/// Why a tracker couldn't be read, inside a sentence.
fn failed_words(failed: &ConnectorFailed) -> String {
    if failed.reason == Reason::Unauthorized {
        return "it didn’t take Althar’s sign-in".to_owned();
    }
    let said = Pattern::new(r"[\s.]+$").without_first(&failed.message);
    if said.is_empty() {
        return failed.reason.as_str().to_owned();
    }
    said
}
