//! The connections as the store keeps them: which product, which instance, which account, and the name the token is kept
//! under, never the token.

use althar_connectors::checks::access::SignedInBy;
use althar_connectors::model::{Product, Workspace};
use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Cause, Fact, Writing, fields, set};
use althar_rt_store::{ActError, ReadError};
use rusqlite::{Connection, Row as Kept};

use super::offered::{CliTool, Connectors};
use super::{ConnectionError, Connections};

/// Where a connection stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Signed in.
    Ready,
    /// It needs its person to sign in again.
    ReauthRequired,
    /// Disconnected.
    Removed,
}

impl State {
    /// It as the store has it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::ReauthRequired => "reauth_required",
            Self::Removed => "removed",
        }
    }
}

/// The tool whose sign-in a connection's token is a copy of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CopyOf {
    /// This one's.
    Tool(CliTool),
    /// None: it was signed in otherwise.
    Nothing,
    /// It was made before Althar noted it.
    Unnoted,
}

/// A connection, as it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub id: String,
    /// Its product: one this build doesn't know where a newer Althar made it.
    pub product: String,
    pub web_url: String,
    pub api_url: String,
    pub account_login: String,
    pub account_name: Option<String>,
    pub account_id: String,
    pub auth: SignedInBy,
    pub cli: CopyOf,
    pub credential_ref: String,
    pub state: State,
    pub revision: i64,
    /// The workspace its sign-in reaches, by the key its links carry; none where it reaches more, or was made before Althar
    /// noted it.
    pub workspace: Option<Workspace>,
}

/// The connection's columns, for `read`.
const COLUMNS: &str = "id, product, web_url, api_url, account_login, account_name, account_id, auth, cli, credential_ref, state, revision, workspace_key, workspace_name";

fn read(row: &Kept<'_>) -> rusqlite::Result<Row> {
    let workspace_key: Option<String> = row.get(12)?;
    let workspace_name: Option<String> = row.get(13)?;
    let (auth, cli, state): (String, Option<String>, String) =
        (row.get(7)?, row.get(8)?, row.get(10)?);
    Ok(Row {
        id: row.get(0)?,
        product: row.get(1)?,
        web_url: row.get(2)?,
        api_url: row.get(3)?,
        account_login: row.get(4)?,
        account_name: row.get(5)?,
        account_id: row.get(6)?,
        auth: SignedInBy::from_text(&auth).unwrap_or(SignedInBy::Token),
        cli: match cli.as_deref() {
            None => CopyOf::Unnoted,
            Some(tool) => CliTool::from_text(tool).map_or(CopyOf::Nothing, CopyOf::Tool),
        },
        credential_ref: row.get(9)?,
        state: match state.as_str() {
            "ready" => State::Ready,
            "removed" => State::Removed,
            _ => State::ReauthRequired,
        },
        revision: row.get(11)?,
        workspace: workspace_key.map(|key| Workspace {
            name: workspace_name.unwrap_or_else(|| key.clone()),
            key,
        }),
    })
}

/// A connection as the person has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionInfo {
    /// Its id.
    pub id: String,
    /// Its product.
    pub product: String,
    /// What its product is called.
    pub name: String,
    /// The instance it is on.
    pub web_url: String,
    /// The service's own id of the account.
    pub account_id: String,
    /// The name the account goes by there.
    pub login: String,
    /// Its person's.
    pub account_name: Option<String>,
    /// How it was signed in.
    pub auth: SignedInBy,
    /// Where it stands.
    pub state: State,
    /// The workspace its sign-in reaches, where it reaches only one (ADR-059); none where it doesn't, or isn't known yet.
    pub workspace: Option<Workspace>,
}

/// Who a connection signs in as: whom a new sign-in of it must be.
#[derive(Clone, Debug)]
pub(super) struct SameAs {
    pub id: String,
    pub login: String,
    pub workspace: Option<Workspace>,
}

impl Row {
    /// Its product, where this build knows it.
    pub fn known(&self) -> Option<Product> {
        Product::from_text(&self.product)
    }

    /// Who it signs in as.
    pub fn same_as(&self) -> SameAs {
        SameAs {
            id: self.account_id.clone(),
            login: self.account_login.clone(),
            workspace: self.workspace.clone(),
        }
    }

    /// What its product is called, where this build knows it.
    pub fn name(&self, connectors: &Connectors) -> &str {
        let known = self.known().and_then(|product| connectors.of(product));
        known.map_or(&self.product, |one| one.info.name)
    }

    /// It as the person has it.
    pub fn info(&self, connectors: &Connectors) -> ConnectionInfo {
        ConnectionInfo {
            id: self.id.clone(),
            product: self.product.clone(),
            name: self.name(connectors).to_owned(),
            web_url: self.web_url.clone(),
            account_id: self.account_id.clone(),
            login: self.account_login.clone(),
            account_name: self.account_name.clone(),
            auth: self.auth,
            state: self.state,
            workspace: self.workspace.clone(),
        }
    }

    /// Whether it has changed since it was read as this: signed in again, needing it, or removed.
    pub fn moved_on(&self, connection: &Connection) -> rusqlite::Result<bool> {
        Ok(one(connection, &self.id)?.is_none_or(|now| now.revision != self.revision))
    }

    /// Its state moves on, with a fact the window hears, and what more there is to say of why.
    pub fn move_to(
        &self,
        writing: &Writing<'_>,
        state: State,
        kind: &'static str,
        actor_id: &str,
        said: Json,
    ) -> Result<(), ActError> {
        let moved = set!("connections"; "state" => state.as_str().to_owned(), "updated_at" => writing.timestamp()?);
        let revision = writing.change(&self.id, &moved)?;
        let mut payload = vec![("product".to_owned(), Json::from(self.product.clone()))];
        if let Json::Fields(more) = said {
            payload.extend(more);
        }
        let payload = Json::Fields(payload);
        Ok(record(
            writing, &self.id, revision, kind, payload, actor_id,
        )?)
    }
}

/// Records a fact of a connection.
pub(super) fn record(
    writing: &Writing<'_>,
    id: &str,
    revision: i64,
    kind: &'static str,
    payload: Json,
    actor_id: &str,
) -> Result<(), althar_record::WriteError> {
    writing.record(&Fact {
        project_id: None,
        aggregate_type: AggregateType::Connection,
        aggregate_id: id,
        revision,
        kind,
        payload,
        actor_id,
        command_id: None,
    })
}

/// A device's connections, oldest first, those disconnected left out.
pub(super) fn all(connection: &Connection, device_id: &str) -> rusqlite::Result<Vec<Row>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM connections WHERE device_id = ?1 AND state <> 'removed' ORDER BY created_at"
    );
    let mut statement = connection.prepare_cached(&sql)?;
    statement.query_map([device_id], read)?.collect()
}

/// One, by its id; none where it is gone.
pub(super) fn one(connection: &Connection, id: &str) -> rusqlite::Result<Option<Row>> {
    let sql = format!("SELECT {COLUMNS} FROM connections WHERE id = ?1 AND state <> 'removed'");
    let mut statement = connection.prepare_cached(&sql)?;
    statement.query_map([id], read)?.next().transpose()
}

/// The one a sign-in renews: of the same account there, in the same workspace, or one made before Althar kept workspaces.
pub(super) fn of_account(
    connection: &Connection,
    device_id: &str,
    (product, web_url, account_id): (&str, &str, &str),
    workspace_key: Option<&str>,
) -> rusqlite::Result<Option<Row>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM connections
            WHERE device_id = ?1 AND product = ?2 AND web_url = ?3 AND account_id = ?4
              AND (workspace_key IS NULL OR workspace_key = ?5) AND state <> 'removed'
            ORDER BY workspace_key IS NULL LIMIT 1"
    );
    let mut statement = connection.prepare_cached(&sql)?;
    let given = (device_id, product, web_url, account_id, workspace_key);
    statement.query_map(given, read)?.next().transpose()
}

impl Connections {
    /// The connections on this device.
    pub(super) async fn rows(&self) -> Result<Vec<Row>, ReadError> {
        let device_id = self.0.parts.instance.device_id.clone();
        self.read(move |connection| Ok(all(connection, &device_id)?))
            .await
    }

    /// One, refused where it is gone.
    pub(super) async fn row(&self, connection_id: &str) -> Result<Row, ReadError> {
        let id = connection_id.to_owned();
        self.read(move |connection| {
            one(connection, &id)?.ok_or_else(|| ReadError::not_found("connection", id))
        })
        .await
    }

    /// Keeps the workspace a connection's sign-in reaches, where it said one Althar didn't keep: one made before Althar kept
    /// workspaces, or one renamed since. Nothing else of it changes.
    pub(super) async fn learn_workspace(
        &self,
        row: &Row,
        workspace: &Workspace,
        cause: Option<Cause>,
    ) -> Result<(), ConnectionError> {
        if row.workspace.as_ref() == Some(workspace) {
            return Ok(());
        }
        let (row, workspace) = (row.clone(), workspace.clone());
        let system_id = self.0.parts.instance.system_id.clone();
        let learnt = self.0.parts.ledger.write(cause, move |writing| {
            let kept = set!("connections"; "workspace_key" => workspace.key.clone(), "workspace_name" => workspace.name);
            let revision = writing.change(&row.id, &kept)?;
            let payload = fields! { "product" => row.product.clone(), "workspace" => workspace.key };
            let kind = "connection.workspace_learned";
            record(writing, &row.id, revision, kind, payload, &system_id)
        });
        Ok(learnt.await?)
    }
}
