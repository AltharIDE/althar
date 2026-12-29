//! Another agent at work on a pull request (DEV-206; packages/runtime/src/workflow/changes/othersAtWork.ts): since the
//! failure of its checks that Althar's lead hasn't started on, in a run of failures, a bot pushed a commit to it, or
//! someone asked a bot that fixes code on it by mentioning it: a coding agent its host names (`Hosting::coding_agents`), or
//! a bot that pushed to the pull request before. A review or triage bot asked comments, and holds nothing. The failure is
//! that agent's first: the lead doesn't start fixing it, for up to [`OTHERS_WAIT`] from the first time it held back in the
//! run, and the thread says so; failing still then, the lead fixes it, and the thread says that too. Checks that pass
//! meanwhile end the wait with nothing to fix, a push by the person starts the run again, and the person speaking to the
//! lead ends the wait: they can always have it take them. How a host writes a mention, and whether a commit's author is a
//! bot, its adapter says (`Hosting::mentions`, `CodeHost::made_by`).

use std::collections::HashSet;

use althar_connectors::dates::date_parse;
use althar_connectors::model::{Hosting, Person};
use althar_kit::js::{patterns, trim};
use althar_kit::time::span_of;
use althar_record::fields;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::policy::bots::{bot_login, bot_name, known_agents, reviewer_bot};
use althar_rt_read::standing::OTHERS_WAIT;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

use super::heard::line;
use super::look::Look;
use crate::failed::Failed;

patterns! {
    /// What GitHub puts after an app's name.
    BOT = new(r"(?i)\[bot\]$");
}

/// An agent at work, as the thread names it: its account, and what it is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub login: String,
    pub name: String,
}

/// Who made a commit: one, a bot or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Maker {
    pub agent: Agent,
    pub bot: bool,
}

/// What an agent is called: as Althar knows it, as its host names it, or from its account.
pub fn agent_of(login: &str, name: Option<&str>) -> Agent {
    let own = name.map(|name| trim(&BOT.replace_all(name, "")).to_owned());
    let own = own.filter(|name| !name.is_empty());
    Agent {
        login: login.to_owned(),
        name: reviewer_bot(login)
            .or(own)
            .unwrap_or_else(|| bot_name(login)),
    }
}

/// Whether two accounts are the same, as a host gives them in any case: `Copilot` is `copilot`.
fn same(one: &str, other: &str) -> bool {
    bot_login(one) == bot_login(other)
}

/// The agent words ask, mentioning it as their host reads a mention: a coding agent its host names, one Althar knows, or one
/// of `bots`, those that spoke on the pull request or pushed to it. None where they ask none.
pub fn asked_in(hosting: &Hosting, body: &str, bots: &[Agent]) -> Option<Agent> {
    let mentions = |login: &str| (hosting.mentions)(body, login);
    let coding = hosting.coding_agents.iter().copied();
    if let Some(known) = coding.chain(known_agents()).find(|login| mentions(login)) {
        return Some(agent_of(known, None));
    }
    let bot = bots.iter().find(|bot| mentions(&bot.login))?;
    Some(agent_of(&bot.login, Some(&bot.name)))
}

/// Whether an agent asked fixes code: a coding agent its host names, or one of `pushers`, the bots that pushed to the pull
/// request. Asked, a review or triage bot only comments.
pub fn fixes_code(hosting: &Hosting, agent: &Agent, pushers: &[Agent]) -> bool {
    let mut coding = hosting.coding_agents.iter();
    coding.any(|login| same(login, &agent.login))
        || pushers.iter().any(|one| same(&one.login, &agent.login))
}

/// What listening kept as `kind` of an agent on a pull request since `since`, in the order it heard it.
fn kept(
    connection: &Connection,
    link_id: &str,
    kind: &str,
    since: &str,
) -> Result<Vec<(Agent, Json)>, ReadError> {
    let kept: Vec<String> = rows(
        connection,
        "SELECT payload FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = ?2
          AND observed_at >= ?3 ORDER BY observed_at, rowid",
        [link_id, kind, since],
        |row| row.get(0),
    )?;
    let read = kept.iter().filter_map(|kept| {
        let kept = Json::parse(kept).ok()?;
        let agent = Agent {
            login: kept.text_of("login")?.to_owned(),
            name: kept.text_of("name")?.to_owned(),
        };
        Some((agent, kept))
    });
    Ok(read.collect())
}

/// The agents someone asked on a pull request since `since`, latest first, as listening kept each ask.
fn asks_since(
    connection: &Connection,
    link_id: &str,
    since: &str,
) -> Result<Vec<Agent>, ReadError> {
    let asks = kept(connection, link_id, "bot_asked", since)?;
    Ok(asks.into_iter().rev().map(|(agent, _)| agent).collect())
}

/// What was kept as asking a bot on a pull request, by the words that asked: `asked:comment:12`.
pub fn asks_kept(connection: &Connection, link_id: &str) -> Result<HashSet<String>, ReadError> {
    let asks = kept(connection, link_id, "bot_asked", "")?;
    let ids = asks.iter().filter_map(|(_, kept)| kept.text_of("id"));
    Ok(ids.map(str::to_owned).collect())
}

/// The bots that spoke on a pull request, in any look: who a mention there may ask, with those that pushed to it.
pub fn spoken_bots(connection: &Connection, link_id: &str) -> Result<Vec<Agent>, ReadError> {
    let heard = kept(connection, link_id, "bot_heard", "")?;
    Ok(heard.into_iter().map(|(agent, _)| agent).collect())
}

/// The heads of a pull request Althar didn't push, as listening saw their checks: someone else's, the person's or a bot's.
fn heads_of(connection: &Connection, link_id: &str) -> Result<Vec<String>, ReadError> {
    let kept: Vec<(String, String)> = rows(
        connection,
        "SELECT kind, payload FROM observations WHERE subject_type = 'external_link' AND subject_id = ?1
          AND kind IN ('checks', 'checks_running', 'pushed') ORDER BY observed_at, rowid",
        [link_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let sha = |payload: &str| Some(Json::parse(payload).ok()?.text_of("sha")?.to_owned());
    let (pushed, seen): (Vec<_>, Vec<_>) = kept.iter().partition(|(kind, _)| kind == "pushed");
    let ours: HashSet<String> = pushed.iter().filter_map(|(_, kept)| sha(kept)).collect();
    let mut theirs: Vec<String> = Vec::new();
    for head in seen.iter().filter_map(|(_, kept)| sha(kept)) {
        if !ours.contains(&head) && !theirs.contains(&head) {
            theirs.push(head);
        }
    }
    Ok(theirs)
}

/// Said as Althar's lead holds back from failed checks, for another agent at work on the pull request.
fn waiting_line(who: &str, name: &str) -> String {
    let wait = span_of(OTHERS_WAIT);
    format!("{who} is at work on {name}, so the lead waits up to {wait} before fixing the checks.")
}

/// Said as the lead goes ahead, the checks failing still once it waited.
fn went_ahead_line(who: &str, name: &str) -> String {
    let wait = span_of(OTHERS_WAIT);
    format!(
        "The checks on {name} still fail after {wait} waiting for {who}, so the lead is fixing them now."
    )
}

impl Look<'_> {
    /// Who made each of `heads`, as the host says (`CodeHost::made_by`): asked of it once a commit, and kept. A head whose
    /// author it can't say, or that it couldn't be asked about, is left out.
    async fn makers_on(&self, heads: Vec<String>) -> Result<Vec<Maker>, Failed> {
        let id = self.link.id.clone();
        let kept = self
            .read(move |connection| kept(connection, &id, "made_by", ""))
            .await?;
        let mut found = Vec::new();
        for head in heads {
            // The last kept of a commit, as a map made of them has it.
            let known = kept.iter().rev();
            let mut known = known.filter(|(_, kept)| kept.text_of("sha") == Some(&head));
            if let Some((agent, kept)) = known.next() {
                found.push(Maker {
                    agent: agent.clone(),
                    bot: kept.get("bot") == Some(&Json::Bool(true)),
                });
                continue;
            }
            let Ok(Some(made)) = self.host.made_by(self.repository, &head).await else {
                continue;
            };
            let Person {
                login, name, bot, ..
            } = made;
            let agent = agent_of(&login, name.as_deref());
            let payload = fields! {
                "login" => agent.login.as_str(),
                "name" => agent.name.as_str(),
                "bot" => bot,
                "sha" => head.as_str(),
            };
            self.hear("made_by", format!("made:{head}"), payload, None)
                .await?;
            found.push(Maker { agent, bot });
        }
        Ok(found)
    }

    /// The bots that pushed to a pull request: those a mention asks to fix code there, wherever they are.
    pub(super) async fn pushers(&self) -> Result<Vec<Agent>, Failed> {
        let id = self.link.id.clone();
        let heads = self
            .read(move |connection| heads_of(connection, &id))
            .await?;
        let makers = self.makers_on(heads).await?;
        let bots = makers.into_iter().filter(|made| made.bot);
        Ok(bots.map(|made| made.agent).collect())
    }

    /// Whether its lead holds back from the checks that failed on `sha`, the pull request's head, for another agent at work
    /// on it: since the failure it hasn't started on, someone asked a bot that fixes code on it (`asked`, as just heard, or
    /// kept before), or a bot made a head someone else pushed. It holds back from the first time it did in the run for
    /// [`OTHERS_WAIT`], the thread saying so as it starts; past that, the lead goes ahead, the thread saying so once. The
    /// person speaking to the lead since it held back, it goes ahead as they tell it, and nothing more is said.
    pub(super) async fn others_first(&self, sha: &str, asked: &[Agent]) -> Result<bool, Failed> {
        let Some(fixing) = self.fixing().await? else {
            return Ok(false);
        };
        if fixing.failed_since.is_none() || fixing.spoke_since_wait {
            return Ok(false);
        }
        let waited = fixing.waited_from.clone();
        if let Some(from) = waited.as_deref()
            && date_parse(from).is_some_and(|at| self.of.now() - at >= OTHERS_WAIT)
        {
            let (id, since) = (self.link.id.clone(), from.to_owned());
            let first = self
                .read(move |connection| kept(connection, &id, "checks_waiting", &since))
                .await?;
            let who = first
                .first()
                .map_or("the other agent", |(who, _)| &who.name);
            let said = line(went_ahead_line(who, self.name));
            self.hear(
                "checks_waited",
                format!("waited:{from}"),
                fields! { "sha" => sha },
                Some(said),
            )
            .await?;
            return Ok(false);
        }
        let mut asks: Vec<Agent> = Vec::new();
        if let Some(from) = fixing.asks_from.clone() {
            asks.extend(asked.iter().rev().cloned());
            let id = self.link.id.clone();
            let before = self
                .read(move |connection| asks_since(connection, &id, &from))
                .await?;
            asks.extend(before);
        }
        // A coding agent its host names, asked; else a bot that pushed a head since; else a bot asked that pushed to it before.
        let hosting = self.host.hosting();
        let mut who = asks
            .iter()
            .find(|ask| fixes_code(hosting, ask, &[]))
            .cloned();
        if who.is_none() {
            let makers = self.makers_on(fixing.others.clone()).await?;
            who = makers
                .into_iter()
                .find(|made| made.bot)
                .map(|made| made.agent);
        }
        if who.is_none() && !asks.is_empty() {
            let pushers = self.pushers().await?;
            who = asks
                .into_iter()
                .find(|ask| fixes_code(hosting, ask, &pushers));
        }
        let Some(who) = who else {
            return Ok(false);
        };
        let payload = fields! {
            "sha" => sha,
            "login" => who.login.as_str(),
            "name" => who.name.as_str(),
        };
        let said = waited
            .is_none()
            .then(|| line(waiting_line(&who.name, self.name)));
        self.hear("checks_waiting", format!("waiting:{sha}"), payload, said)
            .await?;
        Ok(true)
    }
}
