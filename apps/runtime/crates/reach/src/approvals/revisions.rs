//! What an approved call acts on, as a challenge binds it (packages/runtime/src/api/clients/approvalRevisions.ts; ADR-119,
//! "Bound to the state it acts on"): read as the challenge is made, and again as the call comes, which is refused where it
//! changed. Only what the runtime reads: a call named by none of these binds no revision, and its challenge binds it by its
//! payload alone.
//!
//! - A call waiting on the person: the call, by its state and its row's revision, which moves with every change to it.
//! - A merge or a push: the task's pull requests, by each link's revision, which moves with what was last seen of it, its head
//!   and its checks. The head the person saw is in the payload besides, which the merge itself holds to.
//! - Confirming or revoking an approver, and revoking a connection's device: the row, by its revision.

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::ApprovalSubject;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

/// What a challenge binds of what a call acts on, and what the phone shows of it, as data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bound {
    pub subject: ApprovalSubject,
    pub revision: String,
    pub facts: Map<String, Value>,
}

/// What a call acts on now, as its challenge binds it.
pub fn bound(connection: &Connection, call: &str, payload: &Value) -> Result<Bound, ReadError> {
    let named = |field: &str| payload[field].as_str().unwrap_or_default().to_owned();
    match call {
        "Answer" | "AnswerQuestion" | "AnswerStuck" | "AnswerCheckout" | "FixWithCoordinator" => {
            attention(connection, named("attentionId"))
        }
        "Merge" | "MergeWhenGreen" | "Push" => {
            pull_requests(connection, named("taskId"), named("url"))
        }
        "ConfirmApprover" | "RevokeApprover" => approver(connection, &named("approverId")),
        "RevokeConnectionDevice" => device(connection, &named("deviceId")),
        _ => Ok(Bound::default()),
    }
}

fn facts(name: &str, said: Value) -> Map<String, Value> {
    Map::from_iter([(name.to_owned(), said)])
}

fn attention(connection: &Connection, id: String) -> Result<Bound, ReadError> {
    let sql = "SELECT project_id, task_id, thread_id, kind, state, revision FROM attention_requests WHERE id = ?1";
    let bound = first(connection, sql, [&id], |row| {
        let (kind, state): (String, String) = (row.get(3)?, row.get(4)?);
        Ok(Bound {
            subject: ApprovalSubject {
                project_id: Some(row.get(0)?),
                task_id: row.get(1)?,
                thread_id: row.get(2)?,
                attention_id: Some(id.clone()),
                ..ApprovalSubject::default()
            },
            revision: format!("attention:{id}:{state}:{}", row.get::<_, i64>(5)?),
            facts: facts("attention", json!({ "kind": kind, "state": state })),
        })
    })?;
    Ok(bound.unwrap_or_else(|| Bound {
        revision: format!("attention:{id}:gone"),
        subject: ApprovalSubject {
            attention_id: Some(id),
            ..ApprovalSubject::default()
        },
        facts: Map::new(),
    }))
}

fn pull_requests(
    connection: &Connection,
    task_id: String,
    url: String,
) -> Result<Bound, ReadError> {
    let sql = "SELECT id, project_id, url, state, revision FROM external_links
      WHERE task_id = ?1 AND kind = 'change' ORDER BY id";
    let links = rows(connection, sql, [&task_id], |row| {
        let shown =
            json!({ "url": row.get::<_, String>(2)?, "state": row.get::<_, Option<String>>(3)? });
        let revision = format!("{}@{}", row.get::<_, String>(0)?, row.get::<_, i64>(4)?);
        Ok((row.get::<_, String>(1)?, revision, shown))
    })?;
    let project_id = links.first().map(|(project_id, _, _)| project_id.clone());
    let (revisions, shown): (Vec<_>, Vec<_>) = links
        .into_iter()
        .map(|(_, revision, shown)| (revision, shown))
        .unzip();
    Ok(Bound {
        subject: ApprovalSubject {
            project_id,
            task_id: Some(task_id),
            pull_request: Some(url).filter(|url| !url.is_empty()),
            ..ApprovalSubject::default()
        },
        revision: format!("change:{}", revisions.join(",")),
        facts: facts("pullRequests", shown.into()),
    })
}

fn approver(connection: &Connection, id: &str) -> Result<Bound, ReadError> {
    let sql = "SELECT device_id, revision FROM approvers WHERE id = ?1";
    let bound = first(connection, sql, [id], |row| {
        let device_id: String = row.get(0)?;
        Ok(Bound {
            revision: format!("approver:{id}:{}", row.get::<_, i64>(1)?),
            facts: facts("approver", json!({ "deviceId": device_id })),
            ..Bound::default()
        })
    })?;
    Ok(bound.unwrap_or_else(|| Bound {
        revision: format!("approver:{id}:gone"),
        ..Bound::default()
    }))
}

fn device(connection: &Connection, id: &str) -> Result<Bound, ReadError> {
    let sql = "SELECT d.name, c.revision FROM client_devices c
      JOIN devices d ON d.id = c.device_id WHERE c.device_id = ?1";
    let bound = first(connection, sql, [id], |row| {
        let name: String = row.get(0)?;
        Ok(Bound {
            revision: format!("device:{id}:{}", row.get::<_, i64>(1)?),
            facts: facts("device", json!({ "name": name })),
            ..Bound::default()
        })
    })?;
    Ok(bound.unwrap_or_else(|| Bound {
        revision: format!("device:{id}:gone"),
        ..Bound::default()
    }))
}
