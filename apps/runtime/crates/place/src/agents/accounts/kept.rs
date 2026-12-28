//! The accounts as the record keeps them, `agent_accounts`: read in a read of any kind or in the transaction that writes
//! them, and an agent's usual one made where it has none.

use std::sync::Arc;

use althar_agents::paths::join;
use althar_agents::registry::Agent;
use althar_domain::{AggregateType, kinds};
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields, set, sql};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use rusqlite::types::Null;
use rusqlite::{Connection, Row};

use super::super::Base;
use super::warned_key;

/// What the usual folder's account is called until the person names it.
pub const USUAL: &str = "main";

/// One sign-in of an agent on this device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Its id, an `acc_…`.
    pub id: String,
    /// Its agent's.
    pub agent_id: String,
    /// What the person calls it.
    pub name: String,
    /// Its folder; none for the agent's usual one, its first account.
    pub home: Option<String>,
    /// Where it stands in the person's order.
    pub position: i64,
    /// What made its home, when Althar didn't.
    pub adopted_from: Option<String>,
    /// The host it signs in to, where its agent's sign-in takes one: the one kept for it, else the first its variables name
    /// here.
    pub sign_in_host: Option<String>,
}

/// The key the host an account signs in to is kept under.
pub(super) fn host_key(account_id: &str) -> String {
    format!("copilot.cli.host:{account_id}")
}

fn read(row: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        name: row.get(2)?,
        home: row.get(3)?,
        position: row.get(4)?,
        adopted_from: row.get(5)?,
        sign_in_host: row.get(6)?,
    })
}

/// An account as read, its host only where its agent's sign-in takes one.
fn with_host(base: &Base, agent: Option<&Agent>, mut account: Account) -> Account {
    let hosted = agent.and_then(|agent| agent.strategy.sign_in_host.as_ref());
    account.sign_in_host = hosted.and_then(|hosted| {
        let here = || {
            let mut named = hosted.variables.iter();
            named.find_map(|name| base.computer.env.said(name).map(str::to_owned))
        };
        account.sign_in_host.take().or_else(here)
    });
    account
}

/// One account in use, by its id.
pub(super) fn one(
    base: &Base,
    connection: &Connection,
    id: &str,
) -> Result<Option<Account>, ReadError> {
    let found = first(
        connection,
        "SELECT a.id, a.agent_id, a.name, a.home, a.position, a.adopted_from, h.value
            FROM agent_accounts a LEFT JOIN settings h ON h.key = 'copilot.cli.host:' || a.id
            WHERE a.id = ?1 AND a.device_id = ?2 AND a.removed_at IS NULL",
        [id, &base.instance.device_id],
        read,
    )?;
    Ok(found.map(|account| {
        let agent = base.agents.find(&account.agent_id);
        with_host(base, agent.as_deref(), account)
    }))
}

/// An agent's accounts, read and made: with what it is, where it is one there is.
#[derive(Clone)]
pub(super) struct Making {
    base: Base,
    pub agent_id: String,
    agent: Option<Arc<Agent>>,
}

impl Making {
    pub fn new(base: &Base, agent_id: &str, agent: Option<Arc<Agent>>) -> Self {
        Self {
            base: base.clone(),
            agent_id: agent_id.to_owned(),
            agent,
        }
    }

    fn native(&self) -> bool {
        let agent = self.agent.as_ref();
        agent.is_some_and(|agent| agent.native.is_some())
    }

    /// Those in use, in the person's order.
    pub fn rows(&self, connection: &Connection) -> Result<Vec<Account>, ReadError> {
        let accounts = rows(
            connection,
            "SELECT a.id, a.agent_id, a.name, a.home, a.position, a.adopted_from, h.value
            FROM agent_accounts a LEFT JOIN settings h ON h.key = 'copilot.cli.host:' || a.id
            WHERE a.device_id = ?1 AND a.agent_id = ?2 AND a.removed_at IS NULL
            ORDER BY a.position, a.created_at",
            [&self.base.instance.device_id, &self.agent_id],
            read,
        )?;
        let host = |account| with_host(&self.base, self.agent.as_deref(), account);
        Ok(accounts.into_iter().map(host).collect())
    }

    /// The agent's usual folder's account, where the person removed it; none where it is in use, or was never made.
    pub fn removed_usual(&self, connection: &Connection) -> Result<Option<Account>, ReadError> {
        let found = first(
            connection,
            "SELECT a.id, a.agent_id, a.name, a.home, a.position, a.adopted_from, NULL FROM agent_accounts a
            WHERE a.device_id = ?1 AND a.agent_id = ?2 AND a.home IS NULL AND a.removed_at IS NOT NULL
            ORDER BY a.removed_at DESC LIMIT 1",
            [&self.base.instance.device_id, &self.agent_id],
            read,
        )?;
        Ok(found.map(|account| with_host(&self.base, self.agent.as_deref(), account)))
    }

    /// Whether the agent's accounts, as read, leave something to make: a native agent's usual account to make its own, or
    /// the usual folder's account where it has none and the person didn't remove it, which stays removed.
    pub fn to_make(&self, connection: &Connection, known: &[Account]) -> Result<bool, ReadError> {
        let usual = known.iter().any(|account| account.home.is_none());
        if self.native() {
            return Ok(usual);
        }
        Ok(!usual && self.removed_usual(connection)?.is_none())
    }

    /// What `to_make` finds to make, made; the accounts as they are then.
    pub fn made(&self, writing: &Writing<'_>) -> Result<Vec<Account>, ActError> {
        let (known, to_make) = writing.read(|connection| {
            let known = self.rows(connection)?;
            let to_make = self.to_make(connection, &known)?;
            Ok::<_, ActError>((known, to_make))
        })?;
        if !to_make {
            return Ok(known);
        }
        if let Some(agent) = self.agent.as_ref().filter(|agent| agent.native.is_some()) {
            // Native accounts have no external default sign-in. Existing ids and names from the retired engine are kept, but
            // that account is made one that can be removed like every account Althar owns; the engine's credentials are never
            // taken over.
            let computer = &self.base.computer;
            let home = match &self.base.roots.accounts {
                None => agent.home.usual(computer, &computer.env, &computer.home),
                Some(root) => join(
                    computer.system,
                    &[root, &format!("{}-usual", self.agent_id)],
                ),
            };
            for account in known.iter().filter(|account| account.home.is_none()) {
                let set = set!("agent_accounts"; "home" => home.clone());
                let revision = writing.change(&account.id, &set)?;
                let payload = fields! { "home" => &home };
                self.record(
                    writing,
                    &account.id,
                    "agent_account.native_owned",
                    revision,
                    payload,
                )?;
            }
        } else {
            // The agent's usual folder is its first account; who it was seen as before accounts were kept goes with it.
            let usual = self.insert(writing, USUAL, None, None)?;
            writing.run(
                sql!(
                    "UPDATE principals SET account_id = ?1
              WHERE agent_id = ?2 AND device_id = ?3 AND account_id IS NULL"
                ),
                [&usual.id, &self.agent_id, &self.base.instance.device_id],
            )?;
        }
        writing.read(|connection| Ok(self.rows(connection)?))
    }

    /// The place after the last, in the person's order.
    fn next(&self, writing: &Writing<'_>) -> Result<i64, ActError> {
        let last: Option<Option<i64>> = writing.read(|connection| {
            first(
                connection,
                "SELECT max(position) AS position FROM agent_accounts
            WHERE device_id = ?1 AND agent_id = ?2 AND removed_at IS NULL",
                [&self.base.instance.device_id, &self.agent_id],
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        Ok(last.flatten().map_or(0, |last| last + 1))
    }

    /// Makes one, last in the person's order.
    pub fn insert(
        &self,
        writing: &Writing<'_>,
        name: &str,
        home: Option<&str>,
        adopted_from: Option<&str>,
    ) -> Result<Account, ActError> {
        let account = Account {
            id: writing.id::<kinds::AgentAccount>()?,
            agent_id: self.agent_id.clone(),
            name: name.to_owned(),
            home: home.map(str::to_owned),
            position: self.next(writing)?,
            adopted_from: adopted_from.map(str::to_owned),
            sign_in_host: None,
        };
        writing.insert(&set!("agent_accounts";
            "id" => account.id.clone(),
            "agent_id" => account.agent_id.clone(),
            "device_id" => self.base.instance.device_id.clone(),
            "name" => account.name.clone(),
            "home" => account.home.clone(),
            "position" => account.position,
            "adopted_from" => account.adopted_from.clone(),
            "created_at" => writing.timestamp()?,
        ))?;
        Ok(account)
    }

    /// Takes the usual folder's account the person removed back into use, as it was, with its name; none where there is none.
    pub fn restore_usual(&self, writing: &Writing<'_>) -> Result<Option<Account>, ActError> {
        let usual =
            writing.read(|connection| Ok::<_, ActError>(self.removed_usual(connection)?))?;
        let Some(mut usual) = usual else {
            return Ok(None);
        };
        // Last in the person's order, as an account added is.
        usual.position = self.next(writing)?;
        let set = set!("agent_accounts"; "removed_at" => Null, "position" => usual.position);
        let revision = writing.change(&usual.id, &set)?;
        let payload = fields! { "usual" => true };
        self.record(
            writing,
            &usual.id,
            "agent_account.restored",
            revision,
            payload,
        )?;
        Ok(Some(usual))
    }

    /// Marks one removed, and lets go of what was kept of its sign-in's warning (DEV-196).
    pub fn remove(&self, writing: &Writing<'_>, id: &str, payload: Json) -> Result<(), ActError> {
        let set = set!("agent_accounts"; "removed_at" => writing.timestamp()?);
        let revision = writing.change(id, &set)?;
        self.record(writing, id, "agent_account.removed", revision, payload)?;
        let key = warned_key(id);
        writing.run(sql!("DELETE FROM settings WHERE key = ?1"), [key])?;
        Ok(())
    }

    /// Records what happened to one, as the person's.
    pub fn record(
        &self,
        writing: &Writing<'_>,
        id: &str,
        kind: &'static str,
        revision: i64,
        payload: Json,
    ) -> Result<(), ActError> {
        writing.record(&Fact {
            project_id: None,
            aggregate_type: AggregateType::AgentAccount,
            aggregate_id: id,
            revision,
            kind,
            payload,
            actor_id: &self.base.instance.person_id,
            command_id: None,
        })?;
        Ok(())
    }
}
