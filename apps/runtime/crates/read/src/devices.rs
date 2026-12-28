//! The devices paired with the workspace (packages/runtime/src/api/clients/identities.ts, `list`).

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use althar_wire::generated::ClientPage;
use rusqlite::Connection;
use serde_json::json;

use crate::json::made;

/// A page of them by id, after one, and where the next page starts; one revoked is listed still, saying when.
pub fn clients(
    connection: &Connection,
    after: Option<&str>,
    limit: Option<i64>,
) -> Result<ClientPage, ReadError> {
    let limit = limit.unwrap_or(50);
    let mut clients = rows(
        connection,
        "SELECT c.device_id, d.name, c.public_key, c.role, c.revision, c.created_at, c.revoked_at
      FROM client_devices c JOIN devices d ON d.id = c.device_id
      WHERE c.device_id > ?1 ORDER BY c.device_id LIMIT ?2",
        (after.unwrap_or(""), limit.saturating_add(1)),
        |row| {
            Ok(json!({
                "deviceId": row.get::<_, String>(0)?,
                "name": row.get::<_, String>(1)?,
                "publicKey": row.get::<_, String>(2)?,
                "role": row.get::<_, String>(3)?,
                "revision": row.get::<_, i64>(4)?,
                "createdAt": row.get::<_, String>(5)?,
                "revokedAt": row.get::<_, Option<String>>(6)?,
            }))
        },
    )?;
    let page = usize::try_from(limit).unwrap_or(0);
    let more = clients.len() > page;
    clients.truncate(page);
    let next = clients
        .last()
        .filter(|_| more)
        .map(|last| last["deviceId"].clone());
    let page = json!({ "clients": clients, "next": next });
    made(|| "the paired devices".to_owned(), page)
}
