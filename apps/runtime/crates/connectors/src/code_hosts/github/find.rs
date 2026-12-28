//! Finding issues on GitHub: what its search is asked for, issues read by their numbers, which it can't search by, and those
//! on a project board or under a parent, which neither says.

use althar_kit::js::{Pattern, trim};
use url::form_urlencoded::Serializer;

use super::answers::IssueAnswer;
use super::issues::{Named, issue_ref};
use super::listing::words_in;
use super::{GITHUB_TRACKING, GitHub, PRODUCT};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::together;
use crate::json::{Num, number_in};
use crate::model::{
    Asked, Choice, Issue, IssueFilter, IssuePage, IssueQuery, StatusCategory, cant_find,
    in_issue_state, page_at,
};
use crate::shape::shape;

/// How far GitHub's search reads: its first thousand results.
const SEARCH_REACH: f64 = 1000.0;

/// How many issues are read at once.
const AT_ONCE: usize = 4;

shape! {
    struct FoundIssues {
        total_count: Num,
        items: Vec<IssueAnswer>,
    }
}

althar_kit::js::patterns! {
    /// An issue by its number alone.
    NUMBER = new(r"^#(\d+)$");
    /// Spaces.
    SPACES = new(r"\s+");
}

/// A status of GitHub's issues.
struct IssueStanding {
    id: &'static str,
    name: &'static str,
    /// Other words it answers to.
    also: &'static [&'static str],
    category: StatusCategory,
}

/// An issue's statuses on GitHub: open, or closed as done or as not planned, by the state reason each closes with.
const ISSUE_STATES: [IssueStanding; 3] = [
    IssueStanding {
        id: "open",
        name: "Open",
        also: &["reopened"],
        category: StatusCategory::Todo,
    },
    IssueStanding {
        id: "completed",
        name: "Closed",
        also: &["done", "completed"],
        category: StatusCategory::Done,
    },
    IssueStanding {
        id: "not_planned",
        name: "Closed as not planned",
        also: &["not planned", "cancelled", "canceled"],
        category: StatusCategory::Cancelled,
    },
];

/// Its statuses, to choose from.
pub(super) fn issue_states() -> Vec<Choice> {
    let choice = |state: &IssueStanding| Choice {
        id: state.id.to_owned(),
        name: state.name.to_owned(),
        also: Some(state.also.iter().map(|word| (*word).to_owned()).collect()),
        within: None,
    };
    ISSUE_STATES.iter().map(choice).collect()
}

/// How GitHub's search finds each set of its statuses, by their ids in order: all three need nothing.
fn status_search(statuses: &[&str]) -> Option<&'static str> {
    Some(match statuses {
        ["open"] => "is:open",
        // Closed without a reason is done, as an issue reads.
        ["completed"] => "is:closed -reason:\"not planned\"",
        ["not_planned"] => "is:closed reason:\"not planned\"",
        ["open", "completed"] => "-reason:\"not planned\"",
        ["open", "not_planned"] => "-reason:completed",
        ["completed", "not_planned"] => "is:closed",
        ["open", "completed", "not_planned"] => "",
        _ => return None,
    })
}

/// Two names alike, in any case.
pub(super) fn same(a: &str, b: &str) -> bool {
    trim(a).to_lowercase() == trim(b).to_lowercase()
}

/// Which of GitHub's statuses a query finds, by their ids: those its state allows, of those its status names or categories
/// pick.
pub fn statuses_of(query: &IssueQuery) -> Vec<&'static str> {
    let picked = |state: &&IssueStanding| {
        let wanted = query.status.as_ref();
        let wanted = wanted.filter(|wanted| wanted.names.len() + wanted.categories.len() > 0);
        let named = |name: &String| {
            let mut words = std::iter::once(&state.name).chain(state.also);
            words.any(|word| same(word, name))
        };
        in_issue_state(query.state, state.category)
            && wanted.is_none_or(|wanted| {
                wanted.categories.contains(&state.category) || wanted.names.iter().any(named)
            })
    };
    let states = ISSUE_STATES.iter().filter(picked);
    states.map(|state| state.id).collect()
}

/// The number a `#12` names.
fn number_alone(typed: &str) -> Option<&str> {
    let [_, number] = NUMBER.exec::<2>(typed)?;
    number
}

/// The `owner/repo#12` a key or ref names, `#12` in the container's repository; none where it names no GitHub issue.
fn issue_ref_of(typed: &str, container: Option<&str>) -> Option<String> {
    let key = trim(typed);
    if issue_ref(key).is_some() {
        return Some(key.to_owned());
    }
    Some(format!("{}#{}", container?, number_alone(key)?))
}

/// What a search names that GitHub's API alone says.
#[derive(Clone, Debug, Default)]
pub struct IssueSearchResolved {
    /// The assignee's login; none within for no one of the name.
    pub assignee: Option<Option<String>>,
    /// The project board's `owner/number`; none for no board of the name.
    pub project: Option<String>,
}

/// A login as it is typed, without its `@`.
fn login_typed(typed: &str) -> &str {
    let typed = trim(typed);
    typed.strip_prefix('@').unwrap_or(typed)
}

/// A value of a search's qualifier, quoted, so none of it is read as another.
fn quoted(value: &str) -> String {
    let value = value.replace('"', " ");
    format!("\"{}\"", trim(&SPACES.replace_all(&value, " ")))
}

/// What GitHub's search is asked for issues: issues alone, in a repository, or else those that involve the account, as GitHub
/// has no bound of its own; narrowed as the query says, by what was `resolved` of it. Each word of the text is quoted, so
/// none of it is read as a qualifier. None where it can find none: no status of GitHub's is asked for, or no one, or no
/// board, goes by the name, or the parent is no GitHub issue.
pub fn issue_search_of(
    query: &IssueQuery,
    login: &str,
    resolved: &IssueSearchResolved,
) -> Option<String> {
    let mine = query.mine == Some(true);
    let container = query.container.as_deref();
    let mut said = vec!["is:issue".to_owned()];
    said.push(match container {
        Some(container) => format!("repo:{container}"),
        // Those assigned to the account are bound already.
        None if mine => String::new(),
        None => format!("involves:{login}"),
    });
    said.push(status_search(&statuses_of(query))?.to_owned());
    if mine {
        said.push("assignee:@me".to_owned());
    }
    match &query.assignee {
        None => {}
        Some(None) => said.push("no:assignee".to_owned()),
        Some(Some(typed)) => {
            let typed = || Some(login_typed(typed).to_owned());
            let assignee = resolved.assignee.clone().unwrap_or_else(typed)?;
            if !assignee.is_empty() {
                said.push(format!("assignee:{assignee}"));
            }
        }
    }
    let labels = query.labels.iter().flatten();
    said.extend(labels.map(|label| format!("label:{}", quoted(label))));
    let milestone = query.milestone.as_deref();
    said.extend(milestone.map(|milestone| format!("milestone:{}", quoted(milestone))));
    if query.project.is_some() {
        said.push(format!("project:{}", resolved.project.as_ref()?));
    }
    if let Some(parent) = &query.parent {
        said.push(format!("parent-issue:{}", issue_ref_of(parent, container)?));
    }
    let since = query.updated_since.as_deref();
    said.extend(since.map(|since| format!("updated:>={}", trim(since))));
    let words = words_in(query.text.as_deref());
    said.extend(words.iter().map(|word| format!("\"{word}\"")));
    if !words.is_empty() {
        said.push("in:title,body".to_owned());
    }
    said.retain(|word| !word.is_empty());
    Some(said.join(" "))
}

/// The page a cursor says, from the first.
pub(crate) fn page_of_cursor(cursor: Option<&str>) -> Num {
    let page = cursor.and_then(number_in).map(Num);
    page.filter(|page| page.is_whole() && page.0 >= 1.0)
        .unwrap_or(Num(1.0))
}

/// A number typed where nothing says which repository it is in, or something that names no issue.
fn not_an_issue(typed: &str, alone: bool, number: &Pattern) -> ConnectorFailed {
    let key = trim(typed);
    let why = if alone && number.test(key) {
        format!("{typed} is a number in a repository: say which, or as owner/repo{key}")
    } else {
        format!("Not a GitHub issue: {typed}")
    };
    cant_find(PRODUCT, why)
}

impl GitHub {
    pub(super) async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        let nothing = || IssuePage {
            issues: Vec::new(),
            next: None,
        };
        let refused = GITHUB_TRACKING.unfindable(query);
        if !refused.is_empty() {
            let refused: Vec<&str> = refused.into_iter().map(IssueFilter::as_str).collect();
            let why = format!(
                "GitHub’s issues have no {} to find them by",
                refused.join(" or ")
            );
            return Err(cant_find(PRODUCT, why));
        }
        let container = query.container.as_deref();
        let repository = container.map(Named::repository).transpose()?;
        if let Some(parent) = &query.parent
            && issue_ref_of(parent, container).is_none()
        {
            return Err(not_an_issue(parent, container.is_none(), &NUMBER));
        }
        if query.project.is_some() && repository.is_none() {
            let why = "A GitHub project board is its owner’s: say the repository whose owner’s board it is";
            return Err(cant_find(PRODUCT, why));
        }
        if query.narrows(IssueFilter::Keys) {
            return self.find_by_keys(query).await;
        }
        if statuses_of(query).is_empty() {
            return Ok(nothing());
        }
        let mut resolved = IssueSearchResolved::default();
        if let Some(Named { owner, name }) = repository {
            if let Some(Some(typed)) = &query.assignee {
                let typed = login_typed(typed);
                resolved.assignee = Some(self.assignee_in(owner, name, typed).await?);
            }
            if let Some(title) = &query.project {
                let board = self.board_named(owner, title).await?;
                resolved.project = board.map(|board| format!("{owner}/{}", board.number));
            }
        }
        let login = if container.is_none() && query.mine != Some(true) {
            self.account().await?.login
        } else {
            String::new()
        };
        let Some(q) = issue_search_of(query, &login, &resolved) else {
            return Ok(nothing());
        };
        let page = page_of_cursor(query.cursor.as_deref());
        let n = query.limit.clamp(1, 100);
        let (each, number) = (n.to_string(), page.to_string());
        let search = Serializer::new(String::new())
            .append_pair("q", &q)
            .append_pair("sort", "updated")
            .append_pair("order", "desc")
            .append_pair("per_page", &each)
            .extend_pairs((page.0 > 1.0).then_some(("page", &number)))
            .finish();
        let at = format!("{}/search/issues?{search}", self.api);
        let found: FoundIssues = self.http.get(&at).await?;
        let issues = found.items.iter().filter(|one| !one.is_pull());
        let read = page.0 * Num::from(n).0;
        let more = read < found.total_count.0.min(SEARCH_REACH);
        Ok(IssuePage {
            issues: issues.map(|one| one.listed(container)).collect(),
            next: more.then(|| Num(page.0 + 1.0).to_string()),
        })
    }

    /// Issues by number, which GitHub's search can't find: each read on its own, narrowed as the query says, and paged.
    async fn find_by_keys(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        let container = query.container.as_deref();
        let mut refs: Vec<String> = Vec::new();
        for key in query.keys.iter().flatten() {
            let found = issue_ref_of(key, container);
            let found = found.ok_or_else(|| not_an_issue(key, true, &NUMBER))?;
            if !refs.contains(&found) {
                refs.push(found);
            }
        }
        let me = if query.mine == Some(true) {
            Some(self.account().await?.id)
        } else {
            None
        };
        let mut asking: Vec<Asked<'_, Option<Issue>>> = Vec::new();
        for reference in &refs {
            asking.push(Box::pin(async move {
                match self.read_issue(reference).await {
                    // A pull request is no issue.
                    Ok((found, issue)) => Ok((!found.is_pull()).then_some(issue)),
                    Err(refused) if refused.reason == Reason::NotFound => Ok(None),
                    Err(refused) => Err(refused),
                }
            }));
        }
        let read = together(AT_ONCE, asking).await?;
        // The board and the parent asked of each on their own; the rest as the issue reads.
        let rest = IssueQuery {
            project: None,
            parent: None,
            ..query.clone()
        };
        let read = read.into_iter().flatten();
        let read = read.filter(|issue| rest.matches(issue, me.as_deref()));
        let kept = self.on_board_and_under(read.collect(), query).await?;
        Ok(page_at(&kept, query.cursor.as_deref(), query.limit))
    }

    /// Of issues read by number, those on the owner's board of the name and those under the parent, where asked: an issue
    /// GitHub reads by number says neither, so the board's items of each, and the parent's sub-issues, are asked for instead.
    async fn on_board_and_under(
        &self,
        mut kept: Vec<Issue>,
        query: &IssueQuery,
    ) -> Result<Vec<Issue>, ConnectorFailed> {
        if let Some(parent) = &query.parent {
            let parent = issue_ref_of(parent, query.container.as_deref()).unwrap_or_default();
            let at = self.issue_at(&parent)?;
            let children: Vec<IssueAnswer> = self
                .pages(&format!("{at}/sub_issues?per_page=100&page="))
                .await?;
            let under: Vec<String> = children
                .iter()
                .map(|child| child.listed(None).reference.to_lowercase())
                .collect();
            kept.retain(|issue| under.contains(&issue.reference.to_lowercase()));
        }
        let Some(title) = query.project.as_ref().filter(|_| !kept.is_empty()) else {
            return Ok(kept);
        };
        let container = query.container.as_deref().unwrap_or_default();
        let owner = Named::repository(container)?.owner;
        let Some(board) = self.board_named(owner, title).await? else {
            return Ok(Vec::new());
        };
        let board = &board.id;
        let mut asking: Vec<Asked<'_, bool>> = Vec::new();
        for issue in &kept {
            asking.push(Box::pin(async move {
                let items = self.board_items(&issue.reference).await?;
                Ok(items.iter().any(|item| item.project.id == *board))
            }));
        }
        let on = together(AT_ONCE, asking).await?;
        let mut on = on.into_iter();
        kept.retain(|_| on.next() == Some(true));
        Ok(kept)
    }
}
