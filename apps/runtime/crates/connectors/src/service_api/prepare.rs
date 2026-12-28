//! A call checked before it is signed in. A GraphQL POST is a read only when its one operation is a query, so it is read
//! first; and what controls credentials, agents' authority, a repository's content or the verdict on their own work is kept
//! out of it.

use url::Url;

use super::graphql::{Operation, parse};
use super::{ApiPlan, ApiRequest, Namespace};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::without_trailing_slashes;
use crate::json::fields;
use crate::model::Product;
use crate::products::escapes::decode_component;

althar_kit::js::patterns! {
    /// Credentials, and what makes them.
    PRIVATE = any_case(r"(?:^|\/)(?:secrets|tokens?|access[_-]?tokens?|api[_-]?keys?|authorizations|hooks|webhooks|deploy[_-]?keys|runners|credentials)(?:\/|$)");
    /// Who may do what.
    ADMIN = any_case(r"(?:^|\/)(?:protection|rulesets?|collaborators|permissions|members|invitations|settings|variables|environments)(?:\/|$)");
    /// A repository's content.
    CODE = any_case(r"(?:^|\/)(?:contents|git|repository\/(?:files|commits|branches|tags)|src|commits|refs|branches|tags)(?:\/|$)");
    /// A verdict on a change.
    VERDICTS = any_case(r"(?:^|\/)(?:check-runs|check-suites|statuses|approve|approvals|request-changes|participants|merge|reviews)(?:\/|$)");
    /// A repository or a project itself.
    WHOLE = any_case(r"^\/(?:repos\/[^/]+\/[^/]+|projects\/[^/]+|repositories\/[^/]+\/[^/]+)\/?$");
    /// GraphQL's address.
    GRAPHQL = any_case(r"\/graphql\/?$");
    /// An escape.
    ESCAPED = any_case(r"%[0-9a-f]{2}");
    /// Credentials, over GraphQL.
    GRAPH_PRIVATE = any_case(r"secret|token|apikey|authorization|webhook|deploykey|credential|runner");
    /// Who may do what, over GraphQL.
    GRAPH_ADMIN = any_case(r"protection|ruleset|collaborator|permission|invitation|organizationmember|repositorysettings|^(?:(?:create|update|delete)Repository|(?:organization|team|user|oauthclient|oauthapplication)(?:Create|Update|Delete|Archive))$");
    /// A repository's content, over GraphQL.
    GRAPH_CODE = any_case(r"(?:create|update|delete)(?:commit|tree|blob|ref)|createcommitonbranch");
    /// A verdict on a change, over GraphQL.
    GRAPH_VERDICT = any_case(r"checkrun|checksuite|commitstatus|pullrequestreview|mergerequestrequestchanges|mergerequestapprove|merg(?:e|ing)pullrequest|enqueuepullrequest|pullrequestautomerge");
}

/// Why a call isn't made.
type Why = String;

fn no<T>(why: &str) -> Result<T, Why> {
    Err(why.to_owned())
}

fn url_of(read: Result<Url, url::ParseError>) -> Result<Url, Why> {
    read.map_err(|_| "Invalid URL".to_owned())
}

/// The root calls go under: the connection's own, or one of Jira's others beside it.
pub(super) fn root_of(
    value: &str,
    product: Product,
    namespace: Option<Namespace>,
) -> Result<Url, Why> {
    let mut root = url_of(Url::parse(&format!("{}/", without_trailing_slashes(value))))?;
    let Some(namespace) = namespace else {
        return Ok(root);
    };
    let jira = matches!(product, Product::JiraCloud | Product::JiraDataCenter);
    let path = root.path();
    let core = ["/rest/api/2/", "/rest/api/3/"]
        .iter()
        .find_map(|core| path.strip_suffix(core));
    let Some(before) = core.filter(|_| jira) else {
        return no("API namespaces are available only on Jira connections.");
    };
    let beside = match namespace {
        Namespace::Agile => "/rest/agile/1.0/",
        Namespace::ServiceDesk => "/rest/servicedeskapi/",
    };
    let path = format!("{before}{beside}");
    root.set_path(&path);
    Ok(root)
}

/// Checks a call, and says what would be sent: at the connection's own root, whatever path is asked for.
pub fn prepare_api(
    product: Product,
    api_root: &str,
    request: &ApiRequest,
) -> Result<ApiPlan, ConnectorFailed> {
    let plan = root_of(api_root, product, request.namespace).and_then(|root| {
        if root.scheme() != "https" && !matches!(root.host_str(), Some("localhost" | "127.0.0.1")) {
            return no("An API connection must use HTTPS.");
        }
        match &request.query {
            Some(query) => graphql(product, &root, request, query),
            None => rest(product, &root, request),
        }
    });
    plan.map_err(|why| ConnectorFailed::new(product, Reason::Rejected, why))
}

fn graphql(
    product: Product,
    root: &Url,
    request: &ApiRequest,
    query: &str,
) -> Result<ApiPlan, Why> {
    if request.namespace.is_some() {
        return no("GraphQL does not take a Jira API namespace.");
    }
    let method = request.method.as_deref();
    if request.path.is_some() || request.body.is_some() || method.is_some_and(|one| one != "POST") {
        return no(
            "A GraphQL call takes query and variables, without path, body or another method.",
        );
    }
    let path = root.path();
    let path = match product {
        Product::GitLab => match path.strip_suffix("api/v4/") {
            Some(before) => format!("{before}api/graphql"),
            None => path.to_owned(),
        },
        Product::Linear | Product::GitHub => match path.strip_suffix("api/v3/") {
            Some(before) => format!("{before}api/graphql"),
            None => format!("{path}graphql"),
        },
        _ => return no("This service has no GraphQL API."),
    };
    let document = parse(query)?;
    let [(operation, alone)] = document.operations.as_slice() else {
        return no("Send exactly one query or mutation, never a subscription.");
    };
    if *operation == Operation::Subscription {
        return no("Send exactly one query or mutation, never a subscription.");
    }
    let write = *operation == Operation::Mutation;
    if write && !alone {
        return no(
            "Send one mutation field per call so a partial batch cannot be mistaken for a failed write.",
        );
    }
    let kept = |name: &&String| {
        let writes = [&GRAPH_ADMIN, &GRAPH_CODE, &GRAPH_VERDICT];
        GRAPH_PRIVATE.test(name) || (write && writes.iter().any(|family| family.test(name)))
    };
    if let Some(name) = document.fields.iter().find(kept) {
        return Err(format!(
            "The API fallback cannot call {name}; use the dedicated tool where there is one."
        ));
    }
    let url = url_of(root.join(&path))?;
    let variables = request.variables.clone().unwrap_or_default();
    Ok(ApiPlan {
        method: "POST".to_owned(),
        path: url.path().to_owned(),
        url: url.into(),
        write,
        body: Some(fields([
            ("query", Some(query.into())),
            ("variables", Some(variables.into())),
        ])),
        graphql: true,
    })
}

fn forbidden(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\\' | '#') || c < ' ')
}

fn rest(product: Product, root: &Url, request: &ApiRequest) -> Result<ApiPlan, Why> {
    if product == Product::Linear {
        return no("Linear calls take a GraphQL query or mutation.");
    }
    let path = request.path.as_deref().unwrap_or_default();
    let under = path.strip_prefix('/').filter(|rest| !rest.starts_with('/'));
    let Some(under) = under.filter(|_| !forbidden(path)) else {
        return no(
            "Give a relative API path starting with one slash, without fragments or backslashes.",
        );
    };
    let bare = path.split('?').next().unwrap_or_default();
    let decoded = decode_component(bare).ok_or_else(|| "URI malformed".to_owned())?;
    if forbidden(&decoded) {
        return no("The decoded API path contains a forbidden character.");
    }
    if ESCAPED.test(&decoded) || decoded.split('/').any(|part| matches!(part, "." | "..")) {
        return no("API paths cannot contain traversal or double encoding.");
    }
    let method = request.method.as_deref().unwrap_or("GET").to_uppercase();
    let write = match method.as_str() {
        "GET" | "HEAD" => false,
        "POST" | "PATCH" | "PUT" | "DELETE" => true,
        _ => return no("Unsupported API method."),
    };
    if !write && request.body.is_some() {
        return no("A read takes no request body.");
    }
    if GRAPHQL.test(&decoded) {
        return no("GraphQL calls must use query so their operation can be checked.");
    }
    let writes = [&ADMIN, &CODE, &VERDICTS];
    let kept = write && (writes.iter().any(|family| family.test(&decoded)) || WHOLE.test(bare));
    if kept || PRIVATE.test(&decoded) {
        return no(
            "This API family is kept outside the fallback; use the dedicated tool where there is one.",
        );
    }
    let url = url_of(root.join(under))?;
    if url.origin() != root.origin() || !url.path().starts_with(root.path()) {
        return no("The API path leaves this connection.");
    }
    Ok(ApiPlan {
        method,
        path: path.to_owned(),
        url: url.into(),
        write,
        body: request.body.clone(),
        graphql: false,
    })
}
