//! What an account's sessions said they are offered, as the store keeps them (`provider_sessions`): what stands in where an
//! account couldn't say as it was asked, and what one was offered around its asking that the asking didn't have.

use std::collections::{HashMap, HashSet};

use althar_agents::dates::date_parse;
use althar_agents::registry::Agent;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::{Connection, params};

use super::offered::{Offered, OfferedModel, Seen, images_in, models_of, reads_of, settings_in};
use crate::agents::accounts::Account;

/// Models by their ids, in the order each was first put here.
#[derive(Clone, Debug, Default)]
pub(super) struct ById(Vec<OfferedModel>);

impl ById {
    pub(super) fn get(&self, id: &str) -> Option<&OfferedModel> {
        self.0.iter().find(|model| model.id == id)
    }

    fn put(&mut self, model: OfferedModel) {
        match self.0.iter_mut().find(|one| one.id == model.id) {
            Some(there) => *there = model,
            None => self.0.push(model),
        }
    }

    pub(super) fn all(&self) -> &[OfferedModel] {
        &self.0
    }
}

/// The models an account's sessions offered around its asking. An agent that can't reach its maker as it is asked answers
/// with an older list of its own (Codex, where OpenAI's doesn't come in time), which mustn't hide a model its sessions
/// offer: those of the day before it was asked and those since. Sessions are read by id once they have said their settings,
/// which is as they start, not in the order they were made: `from` passes only those that can't say anything any more. The
/// model a session was put on is kept aside in `own`, and counts only once a turn on it went through since `start`: an agent
/// lists the model it is on whether the account is offered it or not, as Codex does.
#[derive(Clone, Debug)]
pub(super) struct Later {
    from: String,
    start: String,
    /// The sessions read, each with when it started.
    read: HashMap<String, String>,
    models: ById,
    own: ById,
}

impl Later {
    pub(super) fn since(from: String) -> Self {
        Self {
            start: from.clone(),
            from,
            read: HashMap::new(),
            models: ById::default(),
            own: ById::default(),
        }
    }

    pub(super) fn models(&self) -> &[OfferedModel] {
        self.models.all()
    }
}

/// Whether the sessions of an account are those with none too: those from before accounts were kept ran in the usual folder.
fn usual(account: &Account) -> bool {
    account.home.is_none()
}

/// Of the models sessions of an account were put on, since `from`, those a turn on went through.
fn ran_on(
    connection: &Connection,
    account: &Account,
    from: &str,
    session: Option<&str>,
) -> Result<Vec<String>, ReadError> {
    let ran: Vec<Option<String>> = rows(
        connection,
        "SELECT DISTINCT COALESCE(d.model, s.model) AS model
         FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
         WHERE s.agent_id = ?1 AND (s.account_id = ?2 OR (?3 AND s.account_id IS NULL)) AND s.started_at >= ?4
           AND d.state = 'completed' AND (?5 IS NULL OR s.id = ?5)",
        params![account.agent_id, account.id, usual(account), from, session],
        |row| row.get(0),
    )?;
    Ok(ran.into_iter().flatten().collect())
}

/// What an account offered when asked, and before those, any model one of its sessions offered around the asking that the
/// asking didn't: the one a session was put on only once a turn on it went through. With what is known of its sessions now,
/// and the models of `gone` one that started since lists again.
pub(super) fn with_later(
    connection: &Connection,
    agent: &Agent,
    account: &Account,
    mut later: Later,
    gone: &HashMap<String, i64>,
) -> Result<(Later, HashSet<String>), ReadError> {
    // Settings are '{}' until the session has started: those that said them, each read once, and those still starting, all in
    // one statement, so one that says them as this reads is in it one way or the other, never passed between two.
    let seen = rows(
        connection,
        "SELECT id, started_at, config <> '{}' AS said, (config = '{}' AND ended_at IS NULL) AS starting
         FROM provider_sessions
         WHERE agent_id = ?1 AND (account_id = ?2 OR (?3 AND account_id IS NULL)) AND started_at >= ?4",
        params![agent.id, account.id, usual(account), later.from],
        |row| {
            Ok(Seen {
                id: row.get(0)?,
                started_at: row.get(1)?,
                said: row.get::<_, Option<bool>>(2)? == Some(true),
                starting: row.get::<_, Option<bool>>(3)? == Some(true),
            })
        },
    )?;
    let (unread, from) = reads_of(&seen, &later.from, &later.read);
    let mut again = HashSet::new();
    for at in unread {
        let row = &seen[at];
        let one: Option<(Option<String>, Option<String>)> = first(
            connection,
            "SELECT config, model FROM provider_sessions WHERE id = ?1",
            [&row.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        later.read.insert(row.id.clone(), row.started_at.clone());
        let Some((config, put_on)) = one else {
            continue;
        };
        let said = models_of(agent, &settings_in(&config.unwrap_or_default()), None);
        for model in said.models {
            // A session that started listing it since a start found it gone: the account lists it again.
            let since = gone.get(&model.id).zip(date_parse(&row.started_at));
            if since.is_some_and(|(gone, started)| started > *gone) {
                again.insert(model.id.clone());
            }
            let own = put_on.as_ref() == Some(&model.id) || said.model.as_ref() == Some(&model.id);
            let kept = if own {
                &mut later.own
            } else {
                &mut later.models
            };
            if !model.efforts.is_empty() || kept.get(&model.id).is_none() {
                kept.put(model);
            }
        }
    }
    if !later.own.all().is_empty() {
        for id in ran_on(connection, account, &later.start, None)? {
            if let Some(model) = later.own.get(&id)
                && later.models.get(&id).is_none()
            {
                later.models.put(model.clone());
            }
        }
    }
    if from > later.from {
        later.read.retain(|_, at| *at >= from);
        later.from = from;
    }
    Ok((later, again))
}

/// What an account's latest session offered, for one that couldn't say when asked: the model it was put on only where a turn
/// on it went through. None where it has had no session.
pub(super) fn session_offer(
    connection: &Connection,
    agent: &Agent,
    account: &Account,
) -> Result<Option<Offered>, ReadError> {
    let latest: Option<(String, String, Option<String>, String)> = first(
        connection,
        "SELECT id, config, model, started_at FROM provider_sessions
         WHERE agent_id = ?1 AND (account_id = ?2 OR (?3 AND account_id IS NULL))
           AND config IS NOT NULL AND config <> '{}'
         ORDER BY started_at DESC LIMIT 1",
        params![agent.id, account.id, usual(account)],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let Some((id, config, put_on, started_at)) = latest else {
        return Ok(None);
    };
    let mut said = models_of(agent, &settings_in(&config), images_in(&config));
    let ran = ran_on(connection, account, &started_at, Some(&id))?;
    let on = said.model.clone();
    said.models.retain(|model| {
        let own = put_on.as_ref() == Some(&model.id) || on.as_ref() == Some(&model.id);
        !own || ran.contains(&model.id)
    });
    Ok((!said.models.is_empty()).then_some(said))
}

/// An agent's latest session: its settings as it started, and what it is on now, as the person last set it.
pub(super) struct Latest {
    pub(super) config: String,
    pub(super) model: Option<String>,
    pub(super) effort: Option<String>,
}

pub(super) fn latest(connection: &Connection, agent: &str) -> Result<Option<Latest>, ReadError> {
    first(
        connection,
        "SELECT config, model, effort FROM provider_sessions WHERE agent_id = ?1 AND config IS NOT NULL
         ORDER BY started_at DESC LIMIT 1",
        [agent],
        |row| {
            Ok(Latest {
                config: row.get(0)?,
                model: row.get(1)?,
                effort: row.get(2)?,
            })
        },
    )
}
