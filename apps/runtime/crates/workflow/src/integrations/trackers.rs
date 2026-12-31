//! An issue past what a read of it says: its whole discussion, its relations and its files; and Linear's documents, projects,
//! milestones, initiatives and updates.

use std::sync::{Arc, Mutex, PoisonError};

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::json::{Fields, Num};
use althar_connectors::model::Product;
use althar_connectors::products::escapes::encode_component;
use althar_connectors::service_api::{
    ApiRequest, DiscussedIssue, IssueDiscussion, comment_on_issue, issue_comment_request,
    read_issue_discussion,
};
use althar_connectors::trackers::linear::resources::{
    LinearRelation, LinearResource, RelationDirection, linear_relation_change,
    linear_relations_request,
};
use althar_connectors::trackers::tracker_capabilities;
use althar_record::fields;
use althar_record::json::{Json, sha256_hex_of};
use althar_tools::failure::Failure;
use serde_json::{Value, json};

use super::cleaning::without_secrets;
use super::files::attachment;
use super::sending::{Write, fresh, is_applied, requests, sends, serialized, signed_in, unready};
use super::{Asked, IssueOn, Kind, Tools, host_failed, refused};
use crate::changes::records::json_of;
use crate::drafts::Drafts;
use crate::errands::taking::Now;

/// What is done of one of Linear's resources.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Doing {
    List,
    Read,
    Save,
}

/// What is said on an issue: a comment again, in other words, or one in reply to another.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Said {
    Again,
    InReply,
}

fn get(path: String) -> ApiRequest {
    ApiRequest {
        path: Some(path),
        ..ApiRequest::default()
    }
}

/// So many of a page, as it was asked: 50 unless it says, and 100 at most.
fn page_of(asked: &Asked) -> f64 {
    asked.number("limit").unwrap_or(50.0).clamp(1.0, 100.0)
}

/// Fields as a service is sent them.
fn sent_as(fields: &Json) -> Fields {
    serde_json::from_str(&fields.text()).unwrap_or_default()
}

/// A resource's fields as an agent changes them: its words without its credit or what looks like a credential, but for what the
/// resource said already, as it was read (`was`).
fn data_of(drafts: &Drafts, given: &Json, was: &Fields) -> Fields {
    let fields = given.fields().unwrap_or_default().iter();
    let cleaned = fields.map(|(field, value)| {
        let value = match value {
            Json::Text(text) => {
                let said = was.get(field).and_then(Value::as_str).unwrap_or_default();
                Json::Text(drafts.anew(said, text))
            }
            other => without_secrets(other),
        };
        (field.clone(), value)
    });
    sent_as(&Json::Fields(cleaned.collect()))
}

impl IssueOn {
    fn discussed(&self) -> DiscussedIssue<'_> {
        DiscussedIssue {
            id: &self.issue.id,
            reference: &self.issue.reference,
        }
    }

    async fn discussion(&self, asked: &Asked) -> Result<IssueDiscussion, Failure> {
        let (product, api) = (self.on.product, self.on.api.as_ref());
        let limit = asked.number("limit").map(Num);
        let read =
            read_issue_discussion(product, api, self.discussed(), asked.text("cursor"), limit);
        read.await.map_err(host_failed)
    }

    async fn asks(&self, request: ApiRequest) -> Result<String, Failure> {
        let answer = self.on.api.request(&request).await;
        Ok(serialized(&answer.map_err(host_failed)?))
    }
}

impl Tools {
    pub(super) async fn reads_comments(self, asked: Asked) -> Result<String, Failure> {
        let found = self.issue_at(&asked).await?;
        Ok(json_of(&found.discussion(&asked).await?).text())
    }

    pub(super) async fn resource(self, doing: Doing, asked: Asked) -> Result<String, Failure> {
        let id = asked.text("id");
        if doing == Doing::Read && id.is_none() {
            return Err(refused("Name the resource ID."));
        }
        let data = asked
            .given
            .get("data")
            .filter(|data| data.fields().is_some_and(|fields| !fields.is_empty()));
        if doing == Doing::Save && data.is_none() {
            return Err(refused("Give data with the fields to save."));
        }
        let on = self
            .connected(asked.text("connection"), Kind::Linear)
            .await?;
        let entity = asked.text("entity").and_then(LinearResource::from_text);
        let unread = || refused("The arguments do not match this tool’s input.");
        let entity = entity.ok_or_else(unread)?;
        let request = match doing {
            Doing::Save => return self.saves(&asked, on, entity).await,
            Doing::Read => entity.read(id),
            Doing::List => {
                let filter = asked.given.get("filter").map(sent_as);
                let limit = page_of(&asked) as usize;
                entity.list(asked.text("cursor"), Some(limit), filter.as_ref())
            }
        };
        let answer = on.api.request(&request).await.map_err(host_failed)?;
        Ok(serialized(&answer))
    }

    /// Makes one of Linear's resources, or changes the one of an id, which is read first: what it said already goes back as it
    /// was.
    async fn saves(
        &self,
        asked: &Asked,
        on: super::Connected,
        entity: LinearResource,
    ) -> Result<String, Failure> {
        let id = asked.text("id").map(str::to_owned);
        let data = asked.given.get("data").cloned().unwrap_or(Json::Null);
        let was: Arc<Mutex<Fields>> = Arc::default();
        let reads = match id.clone() {
            None => signed_in(&on, false),
            Some(id) => {
                let (on, was) = (on.clone(), was.clone());
                Box::new(move || {
                    let (on, was, id) = (on.clone(), was.clone(), id.clone());
                    let reading: futures_util::future::BoxFuture<'static, _> =
                        Box::pin(async move {
                            let read = on.api.request(&entity.read(Some(&id))).await;
                            let read = read.map_err(unready)?;
                            let said = read.body.get("result").and_then(Value::as_object);
                            *was.lock().unwrap_or_else(PoisonError::into_inner) =
                                said.cloned().unwrap_or_default();
                            Ok(fresh(Now::Ready))
                        });
                    reading
                })
            }
        };
        let (drafts, given, named) = (self.drafts.clone(), data.clone(), id.clone());
        let (api, product) = (on.api.clone(), on.product);
        let write = Write {
            tool: "save_linear_resource",
            target: format!(
                "{}:{}:{}",
                on.connection_id,
                entity.as_str(),
                id.as_deref().unwrap_or("new")
            ),
            request: fields! {
                "entity" => entity.as_str(),
                "id" => id.as_deref(),
                "data" => without_secrets(&data),
            },
            reads,
            acts: Box::new(move || {
                let was = was.lock().unwrap_or_else(PoisonError::into_inner);
                let data = data_of(&drafts, &given, &was);
                let request = entity.save(named.as_deref(), Some(&data));
                Box::pin(requests(api, product, request))
            }),
        };
        self.write(asked, write).await
    }

    pub(super) async fn reads_relations(self, asked: Asked) -> Result<String, Failure> {
        let found = self.issue_at(&asked).await?;
        if found.on.product != Product::Linear {
            return Err(refused(
                "This relationship tool uses Linear; other trackers’ relationships can be reached with tracker_api.",
            ));
        }
        let way = asked
            .text("direction")
            .and_then(RelationDirection::from_text);
        let way = way.unwrap_or(RelationDirection::Outgoing);
        let request = linear_relations_request(&found.issue.id, way, asked.text("cursor"));
        found.asks(request).await
    }

    pub(super) async fn changes_relation(self, asked: Asked) -> Result<String, Failure> {
        let (related, remove) = (asked.text("related"), asked.text("remove"));
        let kind = asked.text("type").and_then(LinearRelation::from_text);
        if remove.is_none() && (related.is_none() || kind.is_none()) {
            return Err(refused(
                "Give related and type, or remove with a relation ID.",
            ));
        }
        let found = self.issue_at(&asked).await?;
        if found.on.product != Product::Linear {
            return Err(refused(
                "This relationship tool uses Linear; use tracker_api for other trackers.",
            ));
        }
        let id = found.issue.id.as_str();
        let to = (
            related.unwrap_or_default(),
            kind.unwrap_or(LinearRelation::Related),
        );
        let write = Write {
            tool: "change_issue_relation",
            target: found.issue.url.clone(),
            request: fields! {
                "issue" => id,
                "related" => related,
                "type" => kind.map(|kind| kind.as_str()),
                "remove" => remove,
            },
            reads: signed_in(&found.on, false),
            acts: sends(&found.on, linear_relation_change(id, to.0, to.1, remove)),
        };
        self.write(&asked, write).await
    }

    /// A comment written to by its id alone is read first, to be this issue's.
    pub(super) async fn says_on_issue(self, said: Said, asked: Asked) -> Result<String, Failure> {
        let found = self.issue_at(&asked).await?;
        let (product, api) = (found.on.product, found.on.api.as_ref());
        let comment = asked.text("comment").unwrap_or_default();
        let is_its = comment_on_issue(product, api, found.discussed(), comment).await;
        if !is_its.map_err(host_failed)? {
            return Err(refused("That comment belongs to another issue."));
        }
        let body = self.drafts.prose(asked.text("body").unwrap_or_default());
        let (tool, id, parent) = match said {
            Said::Again => ("edit_issue_comment", Some(comment), None),
            Said::InReply => ("reply_to_issue_comment", None, Some(comment)),
        };
        let request = issue_comment_request(product, found.discussed(), &body, id, parent);
        let request = request.map_err(host_failed)?;
        let write = Write {
            tool,
            target: format!("{} comment {comment}", found.issue.url),
            request: fields! {
                "issue" => found.issue.id.as_str(),
                "comment" => comment,
                "body" => body,
            },
            reads: signed_in(&found.on, false),
            acts: sends(&found.on, request),
        };
        self.write(&asked, write).await
    }

    pub(super) async fn reads_attachments(self, asked: Asked) -> Result<String, Failure> {
        let found = self.issue_at(&asked).await?;
        let id = encode_component(&found.issue.id);
        let request = match found.on.product {
            Product::JiraCloud | Product::JiraDataCenter => {
                let reference = encode_component(&found.issue.reference);
                get(format!("/issue/{reference}?fields=attachment"))
            }
            Product::Trello => get(format!("/cards/{id}/attachments")),
            // ClickUp gives a task's attachments with the task.
            Product::ClickUp => get(format!("/task/{id}")),
            // A repository's issues have their files linked in their comments.
            product if tracker_capabilities(product).is_some_and(|it| it.repositories) => {
                let read = found.discussion(&asked).await?;
                let mut said = fields! { "source" => "comments" };
                for (name, value) in json_of(&read).fields().unwrap_or_default() {
                    said.set_before(name, value.clone(), &[]);
                }
                return Ok(said.text());
            }
            _ => {
                let query = "query($id: String!, $first: Int!, $after: String) { issue(id: $id) { attachments(first: $first, after: $after) { nodes { id title subtitle url } pageInfo { hasNextPage endCursor } } } }";
                let variables = json!({
                    "id": found.issue.id,
                    "first": page_of(&asked) as u32,
                    "after": asked.text("cursor"),
                });
                ApiRequest {
                    query: Some(query.to_owned()),
                    variables: variables.as_object().cloned(),
                    ..ApiRequest::default()
                }
            }
        };
        found.asks(request).await
    }

    /// The receipt names the file and its digest, never what is in it.
    pub(super) async fn uploads(self, asked: Asked) -> Result<String, Failure> {
        let found = self.issue_at(&asked).await?;
        let of = self.files.agent_folder_of(&asked.access.thread_id);
        let (_, folder) = of.await.map_err(|error| self.failed(error))?;
        let path = asked.text("path").unwrap_or_default();
        let (filename, bytes) = attachment(folder, path).await.map_err(Failure::Refused)?;
        let media_type = asked
            .text("media_type")
            .unwrap_or("application/octet-stream");
        let request = fields! {
            "issue" => found.issue.id.as_str(),
            "filename" => filename.as_str(),
            "mediaType" => media_type,
            "sha256" => sha256_hex_of(&bytes),
        };
        let by_id = matches!(
            found.on.product,
            Product::Linear | Product::Trello | Product::ClickUp
        );
        let issue = match by_id {
            true => found.issue.id.clone(),
            false => found.issue.reference.clone(),
        };
        let (api, product) = (found.on.api.clone(), found.on.product);
        let media_type = media_type.to_owned();
        let write = Write {
            tool: "upload_issue_attachment",
            target: found.issue.url.clone(),
            request,
            reads: signed_in(&found.on, true),
            acts: Box::new(move || {
                Box::pin(async move {
                    let put = api.upload_attachment(&issue, &filename, &media_type, &bytes);
                    let put: Result<_, ConnectorFailed> = put.await;
                    is_applied(product, put)
                })
            }),
        };
        self.write(&asked, write).await
    }
}
