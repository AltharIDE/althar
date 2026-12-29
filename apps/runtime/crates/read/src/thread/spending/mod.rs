//! What a task, or the coordinator's day, used of each account its agents ran on (packages/runtime/src/read/usage/
//! spending.ts, ADR-084): on a plan, the share of its week it took; paid per use, the dollars it spent; and its tokens.
//!
//! An account that mixes providers, each paid its own way (OpenCode's), has a line for each provider its turns ran on.
//!
//! How an account is paid is held in memory and may first be read from the store, so it is asked between two reads: the
//! turns, then their weeks.

mod took;
#[cfg(test)]
mod vectors;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use althar_agents::registry::{Agent, PaidBy, UsageRead};
use althar_agents::usage::{UsagePair, no_reading_of, usage_pairs};
use althar_kit::clock::iso_of_millis;
use althar_kit::js::date_parse;
use althar_rt_place::agents::Agents;
use althar_rt_place::agents::accounts::usage::{Paid, PaidFor, PlanUsage};
use althar_rt_place::agents::models::facts::{Facts, ModelFacts, fact_for};
use althar_rt_place::agents::models::names::Named;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError};
use rusqlite::{Connection, Row, params};
use serde_json::{Value, json};

use self::took::{
    SessionSpend, TurnSpan, WeekReading, at_list_prices, bounding, spent_of, tokens_in, took_of,
};
use crate::Queries;
use crate::cards::whole;

/// What says what the accounts' use came to: the agents, how each account is paid, and what models cost.
#[derive(Clone)]
pub struct Paying {
    pub agents: Agents,
    pub plan_usage: PlanUsage,
    pub facts: ModelFacts,
}

/// Whose usage: a task's, every thread of it; or one thread's since a time, as the coordinator's day.
#[derive(Clone, Debug)]
pub enum SpendingOf {
    Task(String),
    Thread { id: String, since: String },
}

/// OpenCode Go, whose week is the OpenCode account's own: the only plan Plan usage reads of an OpenCode account.
const GO: &str = "opencode-go";
/// ChatGPT through OpenCode: the same plan Codex reads, by its sign-in.
const CHATGPT: &str = "openai";

/// Why a plan's share can't be known, said on its "—".
mod why {
    /// A plan whose week was never read.
    pub const UNREAD: &str = "Althar hasn’t read this plan’s week yet.";
    /// A plan read with no week, only a month (Copilot's premium requests).
    pub const NO_WEEK: &str =
        "This plan counts by the month, and Althar shows a task’s share of a week.";
    /// OpenCode Go, where its pair says no more.
    pub const GO: &str = "OpenCode Go doesn’t report its usage to Althar.";
    /// ChatGPT through OpenCode, with no Codex on a ChatGPT plan here.
    pub const NO_CODEX: &str =
        "Althar reads ChatGPT’s week through Codex, which isn’t signed in to a ChatGPT plan here.";
    /// ChatGPT through OpenCode, with a Codex sign-in here whose plan hasn't been read.
    pub const CODEX_UNREAD: &str =
        "Althar reads ChatGPT’s week through Codex, and hasn’t read Codex’s plan yet.";
    /// ChatGPT through OpenCode, with Codex on several.
    pub const SEVERAL_CODEX: &str = "Codex is signed in to several ChatGPT plans here, and Althar can’t tell which one OpenCode used.";
    /// Paid per use, with no price for the model and no cost said.
    pub const UNPRICED: &str =
        "The agent didn’t say what it cost, and no price is known for its model.";
}

/// How a provider an agent reaches is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pays {
    Plan,
    Key,
    /// A sign-in Althar can't classify.
    Unknown,
    /// The listing hasn't been read.
    Unread,
}

impl From<PaidBy> for Pays {
    fn from(by: PaidBy) -> Self {
        match by {
            PaidBy::Plan => Self::Plan,
            PaidBy::Key => Self::Key,
        }
    }
}

fn plan_pair(agent_id: &str, provider: &str) -> Option<&'static UsagePair> {
    let is_its = |one: &&UsagePair| {
        one.agent == agent_id && one.provider == provider && one.pays == PaidBy::Plan
    };
    usage_pairs().iter().find(is_its)
}

/// How a provider an agent reaches is paid (OpenCode's `provider/model`): its own always as they are (Zen and Go), the
/// rest as the account's listing says, and per use where it doesn't list it: a provider OpenCode has no sign-in for runs
/// on a key. A sign-in Althar can't classify is a plan where one is declared for its provider, else unknown; before the
/// listing is read, unread. Neither is ever taken for a key.
fn provider_pays(agent: &Agent, provider: &str, listed: Option<&Paid>) -> Pays {
    let always = (agent.sign_in.providers.as_ref()).and_then(|providers| providers.always.as_ref());
    if let Some(own) = always.and_then(|always| always.get(provider)) {
        return (*own).into();
    }
    match listed.map(|listed| listed.get(provider)) {
        None => Pays::Unread,
        Some(None) => Pays::Key,
        Some(Some(Some(by))) => (*by).into(),
        Some(Some(None)) if plan_pair(&agent.id, provider).is_some() => Pays::Plan,
        Some(Some(None)) => Pays::Unknown,
    }
}

/// A turn of those asked about, on an account.
#[derive(Clone, Debug)]
struct Turn {
    ran: Ran,
    session_id: String,
    account_id: String,
    reported_cost: Option<f64>,
    reported_currency: Option<String>,
}

/// A turn as any is read: what ran it and when.
#[derive(Clone, Debug)]
struct Ran {
    id: String,
    agent_id: String,
    model: Option<String>,
    /// The session's model, where a turn didn't say its own: which provider it ran on.
    session_model: Option<String>,
    usage: Option<String>,
    from_at: String,
    to_at: Option<String>,
}

const RAN: &str = "d.id, s.agent_id, d.model, s.model, d.usage, coalesce(d.delivered_at, d.requested_at), d.ended_at";

impl Ran {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            agent_id: row.get(1)?,
            model: row.get(2)?,
            session_model: row.get(3)?,
            usage: row.get(4)?,
            from_at: row.get(5)?,
            to_at: row.get(6)?,
        })
    }

    fn span(&self, now: i64, ours: bool) -> TurnSpan {
        let time = |at: &str| date_parse(at).map_or(f64::NAN, |at| at as f64);
        TurnSpan {
            from: time(&self.from_at),
            to: self.to_at.as_deref().map_or(now as f64, time),
            tokens: tokens_in(self.usage.as_deref()),
            ours,
        }
    }
}

#[derive(Debug)]
struct Account {
    name: String,
    /// Whether its agent has more than one here.
    several: bool,
}

/// What the first read found.
#[derive(Debug, Default)]
struct Asked {
    turns: Vec<Turn>,
    accounts: HashMap<String, Account>,
    session_tokens: HashMap<String, f64>,
    /// The accounts on each one's device that may draw on the ChatGPT week, in their order, with whose they are.
    drawing: HashMap<String, Vec<(String, String)>>,
}

/// A list for `json_each`.
fn list<'a>(ids: impl IntoIterator<Item = &'a String>) -> String {
    Value::from_iter(ids.into_iter().cloned()).to_string()
}

fn asked(connection: &Connection, of: &SpendingOf, agents: &Its) -> Result<Asked, ReadError> {
    let (which, id, since) = match of {
        SpendingOf::Task(id) => (
            "d.thread_id IN (SELECT id FROM threads WHERE task_id = ?1) AND ?2 = ''",
            id,
            "",
        ),
        SpendingOf::Thread { id, since } => {
            ("d.thread_id = ?1 AND d.requested_at >= ?2", id, &**since)
        }
    };
    let turns = rows(
        connection,
        &format!(
            "SELECT {RAN}, d.provider_session_id, s.account_id, s.reported_cost, s.reported_currency
             FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
             WHERE s.account_id IS NOT NULL AND {which}
             ORDER BY coalesce(d.delivered_at, d.requested_at), d.rowid"
        ),
        params![id, since],
        |row| {
            Ok(Turn {
                ran: Ran::read(row)?,
                session_id: row.get(7)?,
                account_id: row.get(8)?,
                reported_cost: row.get(9)?,
                reported_currency: row.get(10)?,
            })
        },
    )?;
    if turns.is_empty() {
        return Ok(Asked::default());
    }
    let account_ids: BTreeSet<&String> = turns.iter().map(|turn| &turn.account_id).collect();
    let session_ids: BTreeSet<&String> = turns.iter().map(|turn| &turn.session_id).collect();
    let accounts = rows(
        connection,
        "SELECT a.id, a.name, (SELECT count(*) FROM agent_accounts o
           WHERE o.agent_id = a.agent_id AND o.device_id = a.device_id AND o.removed_at IS NULL) > 1
         FROM agent_accounts a WHERE a.id IN (SELECT value FROM json_each(?1))",
        [list(account_ids.iter().copied())],
        |row| {
            let (name, several) = (row.get(1)?, row.get(2)?);
            Ok((row.get::<_, String>(0)?, Account { name, several }))
        },
    )?;
    // A session's own cost is all of it: the share of its tokens these turns had, where some of it is the day before.
    let session_tokens = rows(
        connection,
        "SELECT provider_session_id, sum(coalesce(json_extract(usage, '$.totalTokens'), 0))
         FROM turn_deliveries WHERE provider_session_id IN (SELECT value FROM json_each(?1))
         GROUP BY provider_session_id",
        [list(session_ids)],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let draws = agents
        .0
        .iter()
        .filter(|one| owns_week(one) || reaches_week(one));
    let draws: Vec<String> = draws.map(|one| one.id.clone()).collect();
    let mut drawing = HashMap::new();
    if !draws.is_empty() {
        for id in account_ids {
            let here = rows(
                connection,
                "SELECT c.id, c.agent_id FROM agent_accounts c JOIN agent_accounts o ON o.device_id = c.device_id
                 WHERE o.id = ?1 AND c.agent_id IN (SELECT value FROM json_each(?2)) AND c.removed_at IS NULL
                 ORDER BY c.position",
                params![id, list(&draws)],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            drawing.insert(id.clone(), here);
        }
    }
    Ok(Asked {
        accounts: accounts.into_iter().collect(),
        session_tokens: session_tokens.into_iter().collect(),
        drawing,
        turns,
    })
}

/// An agent whose plan is ChatGPT's, whose week others draw on too (its strategy's `sharesWeek`: Codex).
fn owns_week(agent: &Agent) -> bool {
    agent.strategy.shares_week.as_deref() == Some(CHATGPT)
}

/// An agent that reaches ChatGPT through a sign-in of its own among its providers', listed one by one (OpenCode).
fn reaches_week(agent: &Agent) -> bool {
    agent.strategy.usage == UsageRead::Listing
}

/// The agents there are, as this read has them.
struct Its(Vec<Arc<Agent>>);

impl Its {
    fn find(&self, id: &str) -> Option<&Agent> {
        self.0
            .iter()
            .find(|agent| agent.id == id)
            .map(|agent| &**agent)
    }

    /// The provider within its agent a turn ran on, for an agent that reaches several (OpenCode): empty where its model
    /// doesn't say. None for the rest.
    fn provider_of<'a>(&self, turn: &'a Ran) -> Option<&'a str> {
        let providers = self.find(&turn.agent_id)?.sign_in.providers.as_ref()?;
        let model = turn.model.as_deref().or(turn.session_model.as_deref());
        Some(model.and_then(|model| providers.of(model)).unwrap_or(""))
    }

    /// A turn that draws on the ChatGPT week: Codex's own, or OpenCode's through its ChatGPT sign-in.
    fn is_on_chat_gpt(&self, turn: &Ran) -> bool {
        self.find(&turn.agent_id).is_some_and(|agent| {
            owns_week(agent) || (reaches_week(agent) && self.provider_of(turn) == Some(CHATGPT))
        })
    }
}

/// What each line is worked out from, on the second read.
struct Weighing<'a> {
    connection: &'a Connection,
    asked: &'a Asked,
    agents: &'a Its,
    paid: &'a HashMap<String, PaidFor>,
    facts: &'a Facts,
    now: i64,
}

impl Weighing<'_> {
    /// The share of one account's week the turns took: from its readings around them, shared with every turn that ran on
    /// the accounts `alongside` then and `counts` says draws on that week. None where the week was never read.
    fn share_of(
        &self,
        week_of: &str,
        alongside: &[String],
        counts: impl Fn(&Ran) -> bool,
        its: &[&Turn],
    ) -> Result<Option<f64>, ReadError> {
        let ours: HashSet<&str> = its.iter().map(|turn| turn.ran.id.as_str()).collect();
        let spans = its.iter().map(|turn| turn.ran.span(self.now, true));
        let (from, to) = spans.fold((f64::INFINITY, f64::NEG_INFINITY), |(from, to), span| {
            (from.min(span.from), to.max(span.to))
        });
        let all = rows(
            self.connection,
            "SELECT used_percent, resets_at, observed_at FROM plan_usage_weeks WHERE account_id = ?1
             ORDER BY observed_at",
            [week_of],
            |row| {
                Ok(WeekReading {
                    used_percent: row.get(0)?,
                    resets_at: row.get(1)?,
                    at: date_parse(&row.get::<_, String>(2)?).map_or(f64::NAN, |at| at as f64),
                })
            },
        )?;
        let readings = bounding(&all, from, to);
        let (Some(first), Some(last)) = (readings.first(), readings.last()) else {
            return Ok(None);
        };
        let mut accounts = vec![week_of.to_owned()];
        accounts.extend_from_slice(alongside);
        let around = rows(
            self.connection,
            &format!(
                "SELECT {RAN} FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
                 WHERE s.account_id IN (SELECT value FROM json_each(?1))
                   AND coalesce(d.delivered_at, d.requested_at) <= ?2 AND (d.ended_at IS NULL OR d.ended_at >= ?3)"
            ),
            params![list(&accounts), iso_of_millis(last.at as i64), iso_of_millis(first.at as i64)],
            Ran::read,
        )?;
        let counted = around.iter().filter(|turn| counts(turn));
        let spans: Vec<TurnSpan> = counted
            .map(|turn| turn.span(self.now, ours.contains(turn.id.as_str())))
            .collect();
        Ok(took_of(readings, &spans))
    }

    /// The ChatGPT week an account draws on, by the device it's on: Codex's, where Codex is on the one ChatGPT plan here,
    /// with the OpenCode accounts here whose ChatGPT sign-in is a plan, which draw on it too. Else why there's none.
    fn chat_gpt_week(&self, account_id: &str) -> Result<(String, Vec<String>), &'static str> {
        let (mut on_plan, mut unread, mut through) = (Vec::new(), false, Vec::new());
        for (id, agent_id) in self.asked.drawing.get(account_id).into_iter().flatten() {
            let held = self.paid.get(id);
            if self.agents.find(agent_id).is_some_and(reaches_week) {
                let providers = held.and_then(|held| held.providers.as_ref());
                if providers.and_then(|all| all.get(CHATGPT)) == Some(&Some(PaidBy::Plan)) {
                    through.push(id.clone());
                }
                continue;
            }
            match held {
                None => unread = true,
                Some(held) if held.by == PaidBy::Plan => on_plan.push(id.clone()),
                Some(_) => {}
            }
        }
        // A Codex sign-in not yet read may be on a plan too: until it is, which week isn't known.
        match on_plan.pop() {
            Some(_) if !on_plan.is_empty() => Err(why::SEVERAL_CODEX),
            _ if unread => Err(why::CODEX_UNREAD),
            Some(owner) => Ok((owner, through)),
            None => Err(why::NO_CODEX),
        }
    }

    /// The dollars of the turns: each session's own figure where its agent said one in dollars, else its turns at list
    /// prices.
    fn spent(&self, agent: Named<'_>, its: &[&Turn]) -> (Option<f64>, bool) {
        let mut sessions: Vec<(&str, Vec<&Turn>)> = Vec::new();
        for turn in its {
            match sessions.iter_mut().find(|(id, _)| *id == turn.session_id) {
                Some((_, mine)) => mine.push(turn),
                None => sessions.push((&turn.session_id, vec![turn])),
            }
        }
        let spends = sessions.iter().map(|(id, mine)| {
            let first = mine.first();
            let in_dollars = first.is_some_and(|turn| {
                let currency = turn.reported_currency.as_deref();
                currency.is_none_or(|currency| currency.eq_ignore_ascii_case("USD"))
            });
            if let Some(cost) = first
                .and_then(|turn| turn.reported_cost)
                .filter(|_| in_dollars)
            {
                let all = self.asked.session_tokens.get(*id).copied().unwrap_or(0.0);
                let share = tokens(mine);
                return SessionSpend::Said(if all > 0.0 { cost * share / all } else { cost });
            }
            let price = |turn: &&Turn| {
                let model = turn.ran.model.as_deref().unwrap_or("");
                let model = Named {
                    id: model,
                    name: model,
                };
                let price = fact_for(self.facts, agent, model).and_then(|fact| fact.price);
                at_list_prices(turn.ran.usage.as_deref(), price)
            };
            SessionSpend::Turns(mine.iter().map(price).collect())
        });
        spent_of(&spends.collect::<Vec<_>>())
    }

    /// An account's line, or one of its providers'.
    fn line(
        &self,
        account_id: &str,
        provider: Option<&str>,
        its: &[&Turn],
    ) -> Result<Value, ReadError> {
        let agent_id = its.first().map_or("", |turn| turn.ran.agent_id.as_str());
        let agent_name = self
            .agents
            .find(agent_id)
            .map_or(agent_id, |agent| &agent.name);
        let account = self.asked.accounts.get(account_id);
        let mut models: Vec<&str> = Vec::new();
        for model in its.iter().filter_map(|turn| turn.ran.model.as_deref()) {
            if !models.contains(&model) {
                models.push(model);
            }
        }
        let named = Named {
            id: agent_id,
            name: agent_name,
        };
        let use_of = match provider {
            None => self.used(account_id, named, its)?,
            Some(provider) => self.used_through(account_id, provider, named, its)?,
        };
        let mut line = json!({
            "accountId": account_id,
            "agentId": agent_id,
            "agentName": agent_name,
            "accountName": account.map_or(agent_name, |account| account.name.as_str()),
            "several": account.is_some_and(|account| account.several),
            "models": models,
            "tokens": tokens(its),
        });
        // Its tokens by model, as a task's usage reads by model, its helpers' sessions too (ADR-087).
        if models.len() > 1 {
            let by_model = models.iter().map(|model| {
                let its = its
                    .iter()
                    .filter(|turn| turn.ran.model.as_deref() == Some(*model));
                json!({ "model": model, "tokens": tokens(&its.copied().collect::<Vec<_>>()) })
            });
            line["byModel"] = by_model.collect();
        }
        // A model OpenCode named without its provider: the agent's own line, priced per use.
        if let Some(provider) = provider.filter(|provider| !provider.is_empty()) {
            line["provider"] = provider.into();
        }
        let (paid_by, plan, took, spent, estimated, why) = match use_of {
            Used::Plan { plan, took, why } => ("plan", plan, took, None, true, why),
            Used::Key { spent, estimated } => (
                "key",
                None,
                None,
                spent,
                estimated,
                why::UNPRICED.to_owned(),
            ),
        };
        line["paidBy"] = paid_by.into();
        line["plan"] = plan.into();
        line["took"] = took.into();
        line["spent"] = spent.into();
        line["estimated"] = estimated.into();
        if took.is_none() && spent.is_none() {
            line["why"] = why.into();
        }
        whole(&mut line);
        Ok(line)
    }

    /// What the turns used of an account paid one way.
    fn used(&self, account_id: &str, agent: Named<'_>, its: &[&Turn]) -> Result<Used, ReadError> {
        let held = self.paid.get(account_id);
        // On a plan: the share of its week, from the readings around these turns, among every turn on the account then;
        // and, Codex's, every OpenCode turn here through the same ChatGPT plan.
        let shares = self.agents.find(agent.id).is_some_and(owns_week)
            && held.is_some_and(|held| held.by == PaidBy::Plan);
        let week = if shares {
            self.chat_gpt_week(account_id).ok()
        } else {
            None
        };
        let took = match week.filter(|(owner, _)| owner == account_id) {
            Some((_, through)) => {
                let counts = |turn: &Ran| self.agents.is_on_chat_gpt(turn);
                self.share_of(account_id, &through, counts, its)?
            }
            None => self.share_of(account_id, &[], |_| true, its)?,
        };
        // Where nothing was read of how it is paid, a week kept for it says a plan.
        if !held.map_or(took.is_some(), |held| held.by == PaidBy::Plan) {
            return Ok(self.on_key(agent, its));
        }
        let no_week = held.is_some_and(|held| held.no_week);
        let unread = if no_week { why::NO_WEEK } else { why::UNREAD };
        let no_reading = held.and_then(|held| held.no_reading.clone());
        Ok(Used::Plan {
            plan: held.and_then(|held| held.plan.clone()),
            took,
            why: no_reading.unwrap_or_else(|| unread.to_owned()),
        })
    }

    /// What the turns used through a provider of its own: priced by how it is paid, whatever pays for the agent's others.
    fn used_through(
        &self,
        account_id: &str,
        provider: &str,
        agent: Named<'_>,
        its: &[&Turn],
    ) -> Result<Used, ReadError> {
        let held = self.paid.get(account_id);
        let listed = held.and_then(|held| held.providers.as_ref());
        let entry = self.agents.find(agent.id);
        let pays = entry.map_or(Pays::Unread, |entry| provider_pays(entry, provider, listed));
        let no_reading = plan_pair(agent.id, provider).and_then(no_reading_of);
        let name = agent.name;
        let (took, why) = match pays {
            Pays::Key => return Ok(self.on_key(agent, its)),
            Pays::Unread => (
                None,
                format!("Althar hasn’t read how {name}’s {provider} sign-in is paid yet."),
            ),
            Pays::Unknown => (
                None,
                format!("Althar can’t tell how {name}’s {provider} sign-in is paid."),
            ),
            Pays::Plan if provider == GO => {
                // Go's week is the account's own, which only its turns on Go draw on.
                let counts = |turn: &Ran| {
                    turn.agent_id == agent.id && self.agents.provider_of(turn) == Some(provider)
                };
                let took = self.share_of(account_id, &[], counts, its)?;
                (took, no_reading.unwrap_or(why::GO).to_owned())
            }
            // The ChatGPT plan Codex reads: its week, which Codex's turns and these draw on alike, where Codex is on the
            // one plan here.
            Pays::Plan if provider == CHATGPT => match self.chat_gpt_week(account_id) {
                Err(why) => (None, why.to_owned()),
                Ok((owner, mut alongside)) => {
                    alongside.push(account_id.to_owned());
                    let counts = |turn: &Ran| self.agents.is_on_chat_gpt(turn);
                    let took = self.share_of(&owner, &alongside, counts, its)?;
                    (took, why::UNREAD.to_owned())
                }
            },
            Pays::Plan => {
                let own = format!("{provider} doesn’t report its usage to Althar.");
                (None, no_reading.map_or(own, str::to_owned))
            }
        };
        Ok(Used::Plan {
            plan: None,
            took,
            why,
        })
    }

    fn on_key(&self, agent: Named<'_>, its: &[&Turn]) -> Used {
        let (spent, estimated) = self.spent(agent, its);
        Used::Key { spent, estimated }
    }
}

/// What turns used of an account: a plan's share, or why none is known, or dollars.
enum Used {
    Plan {
        plan: Option<String>,
        took: Option<f64>,
        why: String,
    },
    Key {
        spent: Option<f64>,
        /// Priced at list prices, not said by its agent.
        estimated: bool,
    },
}

fn tokens(its: &[&Turn]) -> f64 {
    its.iter()
        .map(|turn| tokens_in(turn.ran.usage.as_deref()))
        .sum()
}

/// What the turns asked about used of each account they ran on, in the order the accounts were first used.
pub async fn spending(
    queries: &Queries,
    lane: Lane,
    paying: &Paying,
    of: SpendingOf,
) -> Result<Vec<Value>, ActError> {
    let agents = Arc::new(Its(paying.agents.all()));
    let its = agents.clone();
    let found = queries.read(lane, move |connection, _| asked(connection, &of, &its));
    let found = found.await?;
    if found.turns.is_empty() {
        return Ok(Vec::new());
    }
    let drawing = found.drawing.values().flatten().map(|(id, _)| id);
    let ids: BTreeSet<&String> = (found.turns.iter().map(|turn| &turn.account_id))
        .chain(drawing)
        .collect();
    let mut paid = HashMap::new();
    for id in ids {
        if let Some(held) = paying.plan_usage.paid_by(id).await? {
            paid.insert(id.clone(), held);
        }
    }
    let facts = paying.facts.all();
    let lines = queries.read(lane, move |connection, reading| {
        let weighing = Weighing {
            connection,
            asked: &found,
            agents: &agents,
            paid: &paid,
            facts: &facts,
            now: reading.clock.now_millis(),
        };
        // Each account's turns, and an agent's that reaches several providers by the provider each ran on, in the order
        // first used.
        let mut parts: Vec<(&str, Option<&str>, Vec<&Turn>)> = Vec::new();
        for turn in &found.turns {
            let provider = agents.provider_of(&turn.ran);
            let same = |part: &&mut (&str, Option<&str>, Vec<&Turn>)| {
                part.0 == turn.account_id && part.1 == provider
            };
            match parts.iter_mut().find(same) {
                Some((_, _, its)) => its.push(turn),
                None => parts.push((&turn.account_id, provider, vec![turn])),
            }
        }
        (parts.iter())
            .map(|(account_id, provider, its)| weighing.line(account_id, *provider, its))
            .collect()
    });
    Ok(lines.await?)
}
