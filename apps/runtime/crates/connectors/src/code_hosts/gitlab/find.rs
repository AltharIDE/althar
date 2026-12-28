//! Finding issues on GitLab: what its issues list is asked for, and issues read one by one by the numbers a search names, where
//! they aren't all one project's.

use althar_kit::js::trim;
use url::form_urlencoded::Serializer;

use super::answers::IssueAnswer;
use super::issues::{ISSUE_STATES, issue_ref, project_in};
use super::{GITLAB_TRACKING, GitLab, PRODUCT};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::together;
use crate::json::Num;
use crate::model::{
    Asked, Issue, IssueFilter, IssuePage, IssueQuery, StatusCategory, alike, cant_find,
    in_issue_state, page_at, page_of_cursor,
};

/// How many issues are read at once.
const AT_ONCE: usize = 4;

althar_kit::js::patterns! {
    /// An issue by its number alone.
    NUMBER = new(r"^#(\d+)$");
}

/// GitLab's two states, as its issues list asks for them, with the category each is read as and its status in
/// `ISSUE_STATES`.
const LISTED_STATES: [(&str, StatusCategory, &str); 2] = [
    ("opened", StatusCategory::Todo, "reopen"),
    ("closed", StatusCategory::Done, "close"),
];

/// Which of GitLab's states a query finds: those its state allows, of those its status names or categories pick.
pub fn issue_states_of(query: &IssueQuery) -> Vec<&'static str> {
    let wanted = query.status.as_ref();
    let wanted = wanted.filter(|wanted| wanted.names.len() + wanted.categories.len() > 0);
    let picked = |(_, category, id): &&(&str, StatusCategory, &str)| {
        let state = ISSUE_STATES.iter().find(|state| state.id == *id);
        let words = state.map(|state| (state.name, state.also));
        let named = |name: &String| {
            words.is_some_and(|(own, also)| {
                let mut words = std::iter::once(&own).chain(also);
                words.any(|word| alike(word, name))
            })
        };
        in_issue_state(query.state, *category)
            && wanted.is_none_or(|wanted| {
                wanted.categories.contains(category) || wanted.names.iter().any(named)
            })
    };
    let states = LISTED_STATES.iter().filter(picked);
    states.map(|(state, ..)| *state).collect()
}

/// The `group/project#12` a key or ref names, `#12` in the container's project; none where it names no GitLab issue.
fn issue_ref_of(typed: &str, container: Option<&str>) -> Option<String> {
    let key = trim(typed);
    if issue_ref(key).is_some() {
        return Some(key.to_owned());
    }
    let [_, number] = NUMBER.exec::<2>(key)?;
    Some(format!("{}#{}", container?, number?))
}

/// The numbers keys give in a project, as `#12` or its own `path#12`; none where one is in another, or is no GitLab issue.
fn iids_in(keys: &[String], container: Option<&str>) -> Option<Vec<Num>> {
    let container = container?;
    let number = |key: &String| {
        let reference = issue_ref_of(key, Some(container))?;
        let (path, number) = issue_ref(&reference)?;
        alike(path, container).then_some(number)
    };
    keys.iter().map(number).collect()
}

/// What a search names that GitLab's API alone says.
#[derive(Clone, Debug, Default)]
pub struct IssueParamsResolved {
    /// The assignee's username, in the project; none within where no one there goes by the name.
    pub assignee: Option<Option<String>>,
}

/// A username as it is typed, without its `@`.
fn login_typed(typed: &str) -> &str {
    let typed = trim(typed);
    typed.strip_prefix('@').unwrap_or(typed)
}

/// What GitLab's issues list is asked: everywhere and anyone's, those the account made, as GitLab's bound is those it made or
/// those it is assigned, never both at once (those it is assigned are `mine`); narrowed as the query says, by what was
/// `resolved` of it. None where it can find none (no state of GitLab's is asked for, or no one goes by the name), or where its
/// keys aren't all the project's: those are read one by one.
pub fn issue_params_of(
    query: &IssueQuery,
    resolved: &IssueParamsResolved,
) -> Option<Vec<(&'static str, String)>> {
    let states = issue_states_of(query);
    let container = query.container.as_deref();
    let iids = match &query.keys {
        Some(keys) if query.narrows(IssueFilter::Keys) => iids_in(keys, container)?,
        _ => Vec::new(),
    };
    let assignee = match &query.assignee {
        Some(Some(typed)) => {
            let typed = || Some(login_typed(typed).to_owned());
            resolved.assignee.clone().unwrap_or_else(typed)?
        }
        _ => String::new(),
    };
    let scope = if query.mine == Some(true) {
        "assigned_to_me"
    } else if container.is_none() {
        "created_by_me"
    } else {
        "all"
    };
    let state = match states.as_slice() {
        [] => return None,
        [one] => one,
        _ => "all",
    };
    let mut params = vec![("scope", scope.to_owned()), ("state", state.to_owned())];
    let text = trim(query.text.as_deref().unwrap_or_default());
    if !text.is_empty() {
        params.push(("search", text.to_owned()));
    }
    // GitLab finds those with every label it is given.
    let labels = query.labels.iter().flatten();
    let labels: Vec<&str> = labels.map(|label| trim(label)).collect();
    if !labels.is_empty() {
        params.push(("labels", labels.join(",")));
    }
    if let Some(milestone) = &query.milestone {
        params.push(("milestone", trim(milestone).to_owned()));
    }
    if query.assignee == Some(None) {
        params.push(("assignee_id", "None".to_owned()));
    } else if !assignee.is_empty() {
        params.push(("assignee_username", assignee));
    }
    if let Some(since) = &query.updated_since {
        params.push(("updated_after", trim(since).to_owned()));
    }
    params.extend(iids.iter().map(|iid| ("iids[]", iid.to_string())));
    params.push(("order_by", "updated_at".to_owned()));
    params.push(("sort", "desc".to_owned()));
    params.push(("per_page", query.limit.clamp(1, 100).to_string()));
    let page = page_of_cursor(query.cursor.as_deref());
    if page.0 > 1.0 {
        params.push(("page", page.to_string()));
    }
    Some(params)
}

/// A page of nothing.
fn nothing() -> IssuePage {
    IssuePage {
        issues: Vec::new(),
        next: None,
    }
}

impl GitLab {
    pub(super) async fn find(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        let refused = GITLAB_TRACKING.unfindable(query);
        if !refused.is_empty() {
            let refused: Vec<&str> = refused.into_iter().map(IssueFilter::as_str).collect();
            let why = format!(
                "GitLab’s issues have no {} to find them by",
                refused.join(" or ")
            );
            return Err(cant_find(PRODUCT, why));
        }
        let container = query.container.as_deref();
        let path = container.map(project_in).transpose()?;
        let keys = query.keys.as_deref().unwrap_or_default();
        if query.narrows(IssueFilter::Keys) && iids_in(keys, container).is_none() {
            return self.find_by_keys(query).await;
        }
        if issue_states_of(query).is_empty() {
            return Ok(nothing());
        }
        let mut resolved = IssueParamsResolved::default();
        if let (Some(Some(typed)), Some(path)) = (&query.assignee, path) {
            let typed = login_typed(typed);
            resolved.assignee = Some(self.assignee_in(path, typed).await?);
        }
        let Some(params) = issue_params_of(query, &resolved) else {
            return Ok(nothing());
        };
        let search = Serializer::new(String::new()).extend_pairs(params).finish();
        let on = path.map_or_else(|| self.api.clone(), |path| self.project_at(path));
        let issues: Vec<IssueAnswer> = self.http.get(&format!("{on}/issues?{search}")).await?;
        let page = page_of_cursor(query.cursor.as_deref());
        let more = issues.len() >= query.limit.clamp(1, 100);
        let issue = |found: &IssueAnswer| match container {
            Some(container) => found.issue(container),
            None => found.issue(&found.container(&self.web)),
        };
        Ok(IssuePage {
            issues: issues.iter().map(issue).collect(),
            // A page short of what was asked is the last.
            next: more.then(|| Num(page.0 + 1.0).to_string()),
        })
    }

    /// Issues by number in projects other than the container, or with none: each read on its own, narrowed as the query says,
    /// and paged.
    async fn find_by_keys(&self, query: &IssueQuery) -> Result<IssuePage, ConnectorFailed> {
        let mut refs: Vec<String> = Vec::new();
        for key in query.keys.iter().flatten() {
            let found = issue_ref_of(key, query.container.as_deref()).ok_or_else(|| {
                let alone = trim(key);
                let why = if NUMBER.test(alone) {
                    format!("{key} is a number in a project: say which, or as group/project{alone}")
                } else {
                    format!("Not a GitLab issue: {key}")
                };
                cant_find(PRODUCT, why)
            })?;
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
                match self.issue(reference).await {
                    Ok(issue) => Ok(Some(issue)),
                    Err(refused) if refused.reason == Reason::NotFound => Ok(None),
                    Err(refused) => Err(refused),
                }
            }));
        }
        let read = together(AT_ONCE, asking).await?.into_iter().flatten();
        let read = read.filter(|issue| query.matches(issue, me.as_deref()));
        let read: Vec<Issue> = read.collect();
        Ok(page_at(&read, query.cursor.as_deref(), query.limit))
    }
}
