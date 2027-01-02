//! Calls past the model, signed in and bounded. No redirect is followed: neither a token nor a mutation is sent again
//! elsewhere.

use serde_json::Value;
use url::Url;

use super::prepare::{prepare_api, root_of};
use super::{ApiPlan, ApiRequest, ApiResponse, ServiceApi};
use crate::credentials::AdapterOptions;
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Answered, Envelope, Http, graphql_failure};
use crate::model::{Asked, Product};
use crate::shape::Shape as _;

althar_kit::js::patterns! {
    /// Where the next page is, in a `Link` header.
    NEXT = new(r#"<([^>]+)>;\s*rel="next""#);
}

/// A connection's API past the model.
pub struct Client {
    pub(super) product: Product,
    pub(super) options: AdapterOptions,
    http: Http,
}

impl Client {
    /// One for a connection, from what its adapter is made from.
    pub fn new(product: Product, options: AdapterOptions) -> Self {
        let http = Http::new(product, &options);
        let http = if product == Product::GitHub {
            http.with_headers(&[("x-github-api-version", "2022-11-28")])
        } else {
            http
        };
        Self {
            product,
            options,
            http,
        }
    }

    fn invalid(&self, message: &str) -> ConnectorFailed {
        ConnectorFailed::new(self.product, Reason::InvalidResponse, message)
    }

    async fn ask(&self, request: &ApiRequest) -> Result<ApiResponse, ConnectorFailed> {
        let plan = self.prepare(request)?;
        let body = plan.body.as_ref();
        let answer = self.http.request(&plan.method, &plan.url, body).await?;
        if plan.graphql {
            return self.graphql(&plan, answer);
        }
        let next = self.next(request, &plan, &answer);
        Ok(ApiResponse {
            status: answer.status,
            body: answer.body,
            next,
        })
    }

    fn graphql(&self, plan: &ApiPlan, answer: Answered) -> Result<ApiResponse, ConnectorFailed> {
        let envelope = Envelope::fits(&answer.body);
        let envelope = envelope.ok_or_else(|| self.invalid("The API did not return GraphQL."))?;
        let data = envelope.data.flatten().filter(|data| !data.is_null());
        if let Some(error) = envelope.errors.iter().flatten().next() {
            return Err(if plan.write && data.is_some() {
                self.invalid(
                    "GraphQL returned a partial mutation result; its outcome is uncertain.",
                )
            } else {
                graphql_failure(self.product, error, answer.status)
            });
        }
        let body = data.filter(|data| matches!(data, Value::Object(_) | Value::Array(_)));
        let body = body.ok_or_else(|| {
            self.invalid("GraphQL returned no data; a write’s outcome is uncertain.")
        })?;
        Ok(ApiResponse {
            status: answer.status,
            body,
            next: None,
        })
    }

    /// The next page's path under the same root; none for one elsewhere.
    fn next(&self, request: &ApiRequest, plan: &ApiPlan, answer: &Answered) -> Option<String> {
        let link = answer.headers.get("link")?;
        let [_, linked] = NEXT.exec::<2>(&link)?;
        let next = Url::parse(&plan.url).ok()?.join(linked?).ok()?;
        let root = root_of(&self.options.api_url, self.product, request.namespace).ok()?;
        let path = next.path().strip_prefix(root.path())?;
        let query = next.query().filter(|query| !query.is_empty());
        let query = query.map(|query| format!("?{query}")).unwrap_or_default();
        (next.origin() == root.origin()).then(|| format!("/{path}{query}"))
    }
}

impl ServiceApi for Client {
    fn prepare(&self, request: &ApiRequest) -> Result<ApiPlan, ConnectorFailed> {
        prepare_api(self.product, &self.options.api_url, request)
    }

    fn request<'a>(&'a self, request: &'a ApiRequest) -> Asked<'a, ApiResponse> {
        Box::pin(self.ask(request))
    }

    fn upload_attachment<'a>(
        &'a self,
        issue: &'a str,
        filename: &'a str,
        media_type: &'a str,
        bytes: &'a [u8],
    ) -> Asked<'a, ApiResponse> {
        Box::pin(self.attach(issue, filename, media_type, bytes))
    }
}
