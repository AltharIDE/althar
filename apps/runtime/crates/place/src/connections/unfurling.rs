//! The links in what the person said, unfurled on their message (`unfurlInput`, packages/runtime/src/connections/issues/
//! issues.ts): each to the issue or the change it is of, as it stands now, read through the connection that opens it. A
//! link to a host nobody connected, or that can't be read, stays the link it is.

use althar_connectors::model::ChangeState;
use althar_connectors::products::{LinkRef, links_in};
use althar_domain::ThreadItemKind;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::items::{Content, update_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use futures_util::stream::{self, StreamExt as _};
use rusqlite::Connection;
use serde::Serialize;

use super::Connections;

/// How many of a message's links are unfurled: its first.
const UNFURLED: usize = 5;

/// How many are read at once.
const AT_ONCE: usize = 3;

/// A message as the thread shows it.
struct Said {
    item_id: String,
    project_id: String,
    body: String,
    content: String,
}

fn said(connection: &Connection, command_id: &str) -> Result<Option<Said>, ReadError> {
    first(
        connection,
        "SELECT i.id, i.project_id, u.body, i.content FROM user_inputs u JOIN thread_items i ON i.user_input_id = u.id
            WHERE u.command_id = ?1 LIMIT 1",
        [command_id],
        |row| {
            Ok(Said {
                item_id: row.get(0)?,
                project_id: row.get(1)?,
                body: row.get(2)?,
                content: row.get(3)?,
            })
        },
    )
}

/// What a connector said, as the store keeps it.
fn kept(said: &impl Serialize) -> Json {
    let text = serde_json::to_string(said).unwrap_or_default();
    Json::parse(&text).unwrap_or(Json::Null)
}

impl Connections {
    /// Unfurls the links of the message a command said, on its own: nothing waits for it.
    pub fn unfurl_input(&self, command_id: &str) {
        let (connections, command_id) = (self.clone(), command_id.to_owned());
        let parts = &self.0.parts;
        let unfurling = async move {
            if let Err(error) = connections.unfurls(command_id).await {
                tracing::warn!(%error, "Could not unfurl a message’s links");
            }
        };
        let _ = (parts.background).fork("Connections.unfurl", &parts.scope, unfurling);
    }

    async fn unfurls(&self, command_id: String) -> Result<(), ActError> {
        let by = command_id.clone();
        let found = self.read(move |connection| said(connection, &by));
        let Some(message) = found.await? else {
            return Ok(());
        };
        let mut links = links_in(&message.body);
        links.truncate(UNFURLED);
        let read = stream::iter(links).map(|link| self.unfurl(link));
        let unfurled: Vec<Option<Json>> = read.buffered(AT_ONCE).collect().await;
        let unfurled: Vec<Json> = unfurled.into_iter().flatten().collect();
        if unfurled.is_empty() {
            return Ok(());
        }
        let written = self.0.parts.ledger.write(None, move |writing| {
            // Beside what else the message keeps, as it is by now: who sent it, and the pictures, files and comments it went
            // with.
            let Some(now) =
                writing.read(|connection| said(connection, &command_id).map_err(ActError::from))?
            else {
                return Ok(());
            };
            let Some(mut content) = Content::read(ThreadItemKind::UserMessage, &now.content) else {
                return Ok(());
            };
            content.set("text", now.body);
            content.set("links", Json::List(unfurled));
            update_item(writing, &now.project_id, &now.item_id, &content)?;
            Ok::<_, ActError>(())
        });
        written.await
    }

    /// What a link is of, as it stands; none where nothing connected says.
    async fn unfurl(&self, link: String) -> Option<Json> {
        let found = self.resolve(&link).await.ok().flatten()?;
        match &found.reference {
            LinkRef::Issue {
                product, reference, ..
            } => {
                let issue = found.adapters.tracker?.issue(reference).await.ok()?;
                Some(fields! {
                    "kind" => "issue",
                    "product" => product.as_str(),
                    "key" => issue.key,
                    "title" => issue.title,
                    "url" => issue.url,
                    "pasted" => link,
                    "status" => kept(&issue.status),
                    "priority" => kept(&issue.priority),
                    "container" => kept(&issue.container),
                })
            }
            LinkRef::Change {
                product,
                path,
                number,
                ..
            } => {
                let host = found.adapters.host?;
                let repository = host.repository(path).await.ok()?;
                let change = host.change(&repository, *number, false).await.ok()?;
                let words = host.words();
                let state = match change.state {
                    ChangeState::Open if change.draft => "draft".into(),
                    state => kept(&state),
                };
                Some(fields! {
                    "kind" => "change",
                    "product" => product.as_str(),
                    "key" => format!("{} {}{}", words.short, words.prefix, change.number),
                    "title" => change.title,
                    "url" => change.url,
                    "pasted" => link,
                    "state" => state,
                    "repository" => path.join("/"),
                })
            }
        }
    }
}
