//! The authenticated APIs themselves (`code_host_api`, `tracker_api`), for what no tool of its own does: a call is checked and
//! known to read or write before it is sent, and a write goes without what looks like a credential.

use althar_connectors::service_api::ApiRequest;
use althar_record::fields;
use althar_record::json::Json;
use althar_tools::failure::Failure;

use super::cleaning::raw_without_secrets;
use super::sending::{Write, sends, serialized, signed_in};
use super::{Asked, Kind, Tools, host_failed, refused};

fn request_of(given: &Json) -> Result<ApiRequest, Failure> {
    let unread = |_| refused("The arguments do not match this tool’s input.");
    serde_json::from_str(&given.text()).map_err(unread)
}

impl Tools {
    pub(super) async fn calls(
        self,
        tool: &'static str,
        kind: Kind,
        asked: Asked,
    ) -> Result<String, Failure> {
        let on = self.connected(asked.text("connection"), kind).await?;
        let mut given = asked.given.clone();
        for beside in ["connection", "message", "errand", "step"] {
            given.remove(beside);
        }
        let request = request_of(&given)?;
        let plan = on.api.prepare(&request).map_err(host_failed)?;
        if !plan.write {
            let answer = on.api.request(&request).await.map_err(host_failed)?;
            return Ok(serialized(&answer));
        }
        let sent = raw_without_secrets(&given);
        let id = on.connection_id.as_str();
        let mut kept = fields! { "connection" => id };
        for (name, value) in sent.fields().unwrap_or_default() {
            kept.set_before(name, value.clone(), &[]);
        }
        let write = Write {
            tool,
            target: format!("{id}:{}", plan.path),
            request: kept,
            reads: signed_in(&on, true),
            acts: sends(&on, request_of(&sent)?),
        };
        self.write(&asked, write).await
    }
}
