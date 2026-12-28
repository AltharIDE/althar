//! A connection's API past the model, and what is made of it: a host's own ways of asking for what the model hasn't.

use althar_connectors::errors::NotCalled;
use althar_connectors::model::ChangeRequest;
use althar_connectors::products::product_info;
use althar_connectors::service_api::{
    ApiRequest, Client, DiscussedIssue, ServiceApi as _, comment_on_issue, read_issue_discussion,
};
use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::adapters::{bytes, text};
use crate::replay::{Play, Stage, Step, ended, read};

/// A connection's API, being played.
pub struct Service(Client);

impl Service {
    /// The API a case is made of: `serviceApi <product>`.
    pub fn of(stage: &Stage, make: &str, options: &Value) -> Option<Box<dyn Play>> {
        let product = product_info(make.strip_prefix("serviceApi ")?)?.product;
        let client = Client::new(product, stage.options(options));
        Some(Box::new(Self(client)))
    }

    async fn hosting(&self, step: &Step) -> Option<Value> {
        let (product, what) = step.call.strip_prefix("hosting ")?.split_once('.')?;
        let calls = product_info(product)?.hosting?.calls;
        let input = &step.input;
        let at = || text(&input[0]);
        let asked: Result<Value, NotCalled> = match what.strip_prefix("calls.")? {
            "reviewers" => {
                let (reviewers, teams): (Vec<String>, Vec<String>) =
                    (read(&input[1]), read(&input[2]));
                let asked = calls.reviewers(&self.0, at(), &reviewers, &teams).await;
                asked.map(as_json)
            }
            "resolve" => {
                let resolved = read(&input[3]);
                let (url, thread) = (text(&input[1]), text(&input[2]));
                let asked = calls.resolve(&self.0, at(), url, thread, resolved).await;
                asked.map(as_json)
            }
            "draft" => {
                let change = change_of(&input[1]);
                calls.draft(&self.0, at(), &change).await.map(as_json)
            }
            "search" => {
                let (page, limit) = (read(&input[1]), read(&input[2]));
                let found = calls.search(&self.0, at(), page, limit)?.await;
                found.map(Value::Object)
            }
            _ => return None,
        };
        ended(asked)
    }
}

fn as_json(request: ApiRequest) -> Value {
    serde_json::to_value(request).expect("a request is JSON")
}

/// The issue a case discusses.
pub fn discussed(kept: &Value) -> DiscussedIssue<'_> {
    DiscussedIssue {
        id: text(&kept["id"]),
        reference: text(&kept["ref"]),
    }
}

/// A change as these cases name one: what they leave out is nothing they ask of.
fn change_of(kept: &Value) -> ChangeRequest {
    let mut whole = serde_json::json!({
        "id": "", "body": "", "source": "", "target": "", "headSha": null, "author": null,
        "additions": null, "deletions": null, "changedFiles": null, "updatedAt": "",
    });
    let fields = whole.as_object_mut().expect("fields");
    fields.extend(kept.as_object().expect("a change").clone());
    read(&whole)
}

impl Play for Service {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        Box::pin(async move {
            let input = &step.input;
            match step.call.as_str() {
                "request" => ended(self.0.request(&read(&input[0])).await),
                "uploadAttachment" => {
                    let file = bytes(&input[3]);
                    let (issue, name, media) = (text(&input[0]), text(&input[1]), text(&input[2]));
                    ended(self.0.upload_attachment(issue, name, media, &file).await)
                }
                "readIssueDiscussion" => {
                    let product = product_info(text(&input[0]))?.product;
                    let options = input.get(2).cloned().unwrap_or_default();
                    let cursor = options["cursor"].as_str();
                    let limit = read(&options["limit"]);
                    let issue = discussed(&input[1]);
                    ended(read_issue_discussion(product, &self.0, issue, cursor, limit).await)
                }
                "commentOnIssue" => {
                    let product = product_info(text(&input[0]))?.product;
                    let (issue, comment) = (discussed(&input[1]), text(&input[2]));
                    ended(comment_on_issue(product, &self.0, issue, comment).await)
                }
                _ => self.hosting(step).await,
            }
        })
    }
}
