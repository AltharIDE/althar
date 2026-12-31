//! A write to a service, on the person's word (`write`, packages/runtime/src/coordinator/tools/integrationSupport.ts): sent
//! once. One whose answer was lost stays uncertain: nothing here can read back whether it was done, so it is never sent again.

use std::sync::Arc;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::Product;
use althar_connectors::service_api::{ApiRequest, ApiResponse, ServiceApi};
use althar_record::json::Json;
use althar_tools::failure::Failure;
use futures_util::future::BoxFuture;

use super::{Asked, Connected, Tools};
use crate::changes::records::json_of;
use crate::errands::taking::{self, Answer, Fresh, NotTaken, Now, Sending, Takes, ToDo};
use crate::failed::Failed;

const LOST: &str = "The earlier write’s answer was lost. Read the service to reconcile it; this tool will not submit it twice.";

/// How a target stands before it is written to: read now.
type Reads = Box<dyn FnMut() -> BoxFuture<'static, Result<Fresh, Failed>> + Send>;

/// The call that writes, answered in words for the agent.
type Acts = Box<dyn FnOnce() -> BoxFuture<'static, Result<String, ConnectorFailed>> + Send>;

/// A write to a service: what it is of, and what is sent.
pub(super) struct Write {
    pub tool: &'static str,
    pub target: String,
    /// What it asks, for the record: never a secret.
    pub request: Json,
    pub reads: Reads,
    pub acts: Acts,
}

struct Writing {
    reads: Reads,
    acts: Option<Acts>,
}

impl Takes for Writing {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        (self.reads)()
    }

    fn read_back(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(async {
            Ok(Fresh {
                reason: Some(LOST.to_owned()),
                ..fresh(Now::Unknown)
            })
        })
    }

    fn act<'a>(
        &'a mut self,
        _: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async move {
            let Some(acts) = self.acts.take() else {
                return Err(NotTaken::Unsent("It was asked for already.".to_owned()));
            };
            let call = async move { acts().await.map(Answer::Done) };
            sending.send(Box::new(|_| Ok(())), call).await
        })
    }
}

/// A target read now, with nothing more to say of it.
pub(super) fn fresh(now: Now) -> Fresh {
    Fresh {
        now,
        head: None,
        branch: None,
        pushed_by: None,
        reason: None,
        answer: None,
    }
}

/// A service's answer, whole, as JSON.
pub(super) fn serialized(answer: &ApiResponse) -> String {
    json_of(answer).text()
}

/// The same, of a write: one its service answers it didn't apply, as GraphQL does with no error, isn't done.
fn applied(product: Product, answer: &ApiResponse) -> Result<String, ConnectorFailed> {
    let results = answer
        .body
        .as_object()
        .into_iter()
        .flat_map(|body| body.values());
    let results = results.chain(answer.body.as_array().into_iter().flatten());
    let said_no =
        |result: &serde_json::Value| result.get("success") == Some(&serde_json::Value::Bool(false));
    if results.into_iter().any(said_no) {
        let words = "The service did not apply the requested change.";
        return Err(ConnectorFailed::new(product, Reason::Rejected, words));
    }
    Ok(serialized(answer))
}

/// The call of a write that is one request.
pub(super) fn sends(on: &Connected, request: ApiRequest) -> Acts {
    let (api, product) = (on.api.clone(), on.product);
    Box::new(move || Box::pin(requests(api, product, request)))
}

pub(super) async fn requests(
    api: Arc<dyn ServiceApi>,
    product: Product,
    request: ApiRequest,
) -> Result<String, ConnectorFailed> {
    applied(product, &api.request(&request).await?)
}

/// The same of an answer had some other way.
pub(super) fn is_applied(
    product: Product,
    answer: Result<ApiResponse, ConnectorFailed>,
) -> Result<String, ConnectorFailed> {
    applied(product, &answer?)
}

/// Reads whether the connection still signs in, asked of its account: by its adapter where `by_adapter`, else of its API.
pub(super) fn signed_in(on: &Connected, by_adapter: bool) -> Reads {
    let on = on.clone();
    Box::new(move || {
        let on = on.clone();
        Box::pin(async move {
            let asked = match (&on.adapters.host, &on.adapters.tracker) {
                (Some(host), _) if by_adapter => host.account().await.map(drop),
                (_, Some(tracker)) if by_adapter => tracker.account().await.map(drop),
                _ => on.api.request(&who_am_i(on.product)).await.map(drop),
            };
            asked.map_err(unready)?;
            Ok(fresh(Now::Ready))
        })
    })
}

/// A target that can't be read, as its service says: nothing is written to it.
pub(super) fn unready(failed: ConnectorFailed) -> Failed {
    Failed::Refused(failed.message.into())
}

/// The cheapest call a service has that says who signs in.
fn who_am_i(product: Product) -> ApiRequest {
    let path = match product {
        Product::Linear => {
            return ApiRequest {
                query: Some("query { viewer { id } }".to_owned()),
                ..ApiRequest::default()
            };
        }
        Product::Trello => "/members/me",
        Product::JiraCloud | Product::JiraDataCenter => "/myself",
        _ => "/user",
    };
    ApiRequest {
        path: Some(path.to_owned()),
        ..ApiRequest::default()
    }
}

impl Tools {
    /// Writes, on the word the call names: the person's message, or the step of an errand of theirs.
    pub(super) async fn write(&self, asked: &Asked, write: Write) -> Result<String, Failure> {
        let word = |name: &str| asked.text(name).map(str::to_owned);
        let todo = ToDo {
            asked: taking::Asked {
                tool: write.tool,
                message: word("message"),
                errand: word("errand"),
                step: word("step"),
                target: write.target,
                head: None,
                branch: None,
                request: write.request,
                recurs: false,
                lands_within: None,
            },
            by: Box::new(Writing {
                reads: write.reads,
                acts: Some(write.acts),
            }),
        };
        self.errands.execute(&asked.access, todo).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(body: serde_json::Value) -> ApiResponse {
        ApiResponse {
            status: 200,
            body,
            next: None,
        }
    }

    #[test]
    fn a_change_its_service_says_it_did_not_apply_is_not_done() {
        let refused = answer(serde_json::json!({ "result": { "success": false } }));
        let refused = applied(Product::Linear, &refused).unwrap_err();
        assert_eq!(refused.reason, Reason::Rejected);
        assert!(!crate::outward::lost(&refused));
        let done = answer(serde_json::json!({ "result": { "success": true, "n": 1.0 } }));
        assert_eq!(
            applied(Product::Linear, &done).unwrap(),
            r#"{"status":200,"body":{"result":{"success":true,"n":1}},"next":null}"#
        );
    }
}
