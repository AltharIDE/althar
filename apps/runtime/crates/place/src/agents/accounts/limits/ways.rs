//! Which of an agent's accounts work can run on: those the project allows, in the order it has them picked, but the ones
//! signed out, out of usage or whose model's provider refused its sign-in.

use std::collections::HashSet;

use althar_agents::registry::Agent;
use althar_agents::registry::PaidBy;
use althar_agents::sign_in::{SignInCheck, SignInStatus};
use althar_kit::clock::iso_of_millis;
use althar_record::Lane;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::{AccountStrategy, UsageLimit};

use super::super::kept::Account;
use super::super::sign_ins::ProviderStands;
use super::{AccountRules, Limits, Marks, NEARLY_OUT, Out, Room};
use crate::agents::models::preferences::is_agent_off;

/// How long work waits on an account whose empty window gave no reset, in ms.
const UNKNOWN_RESET: i64 = 60 * 60 * 1000;

/// What a session is to run on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pick<'a> {
    /// The agent.
    pub agent_id: &'a str,
    /// The project whose rules hold it.
    pub project_id: Option<&'a str>,
    /// The thread it is of, whose own account it keeps while it can.
    pub thread_id: Option<&'a str>,
    /// The account given.
    pub account_id: Option<&'a str>,
    /// A sleeping session's account, if the project still allows it and it can run.
    pub prefer_account_id: Option<&'a str>,
    /// The model.
    pub model: Option<&'a str>,
    /// Before lowering a model, accounts above this remaining share are preferred; fixed-account mode still stays fixed.
    pub reserve: Option<f64>,
}

/// An agent's account, as far as work on it goes.
pub(super) struct Way {
    pub(super) account: Account,
    pub(super) check: SignInCheck,
    pub(super) marks: Marks,
}

/// The accounts in an order picked by chance.
fn shuffled(mut list: Vec<Account>) -> Vec<Account> {
    for last in (1..list.len()).rev() {
        let mut drawn = [0; 8];
        // Where the computer gives no chance, they stay in the person's order.
        if getrandom::fill(&mut drawn).is_err() {
            return list;
        }
        let drawn = usize::try_from(u64::from_le_bytes(drawn) % (last as u64 + 1));
        list.swap(last, drawn.unwrap_or_default());
    }
    list
}

/// Accounts in the order a project's strategy has new conversations go to them, by each one's room; the caller skips those
/// signed out or out of usage.
fn by_strategy<T>(
    list: &mut [T],
    strategy: AccountStrategy,
    reserve: Option<f64>,
    left: impl Fn(&T) -> Option<f64>,
) {
    let group = |one: &T| match left(one) {
        Some(left) if reserve.map_or(left < NEARLY_OUT, |reserve| left <= reserve) => 2,
        None if strategy == AccountStrategy::LeastRoom || reserve.is_some() => 1,
        _ => 0,
    };
    let most = |one: &T| left(one).unwrap_or(NEARLY_OUT);
    list.sort_by(|a, b| {
        if strategy == AccountStrategy::MostRoom && reserve.is_none() {
            return most(b).total_cmp(&most(a));
        }
        let priority = group(a).cmp(&group(b));
        if priority.is_ne() {
            return priority;
        }
        match strategy {
            AccountStrategy::MostRoom => most(b).total_cmp(&most(a)),
            // Unread accounts follow those with room; accounts already nearly out stay last.
            AccountStrategy::LeastRoom => {
                let [a_left, b_left] = [a, b].map(|one| left(one).unwrap_or(0.0));
                let order = a_left.total_cmp(&b_left);
                if group(a) == 2 {
                    order.reverse()
                } else {
                    order
                }
            }
            _ => priority,
        }
    });
}

impl Limits {
    pub(super) fn now(&self) -> i64 {
        self.0.base.clock().now_millis()
    }

    /// A project's rules; without a project, as if it moved work through every account by its room.
    pub(super) async fn rules(&self, project_id: Option<&str>) -> Result<AccountRules, ActError> {
        match project_id {
            Some(id) => self.0.parts.rules.of(id).await,
            None => Ok(AccountRules {
                rotates: true,
                strategy: AccountStrategy::MostRoom,
                only: Vec::new(),
                usage_limit: UsageLimit::Move,
            }),
        }
    }

    pub(super) async fn agent_off(&self, agent_id: &str) -> Result<bool, ActError> {
        let id = agent_id.to_owned();
        let reads = &self.0.base.reads;
        let off = move |connection: &rusqlite::Connection| is_agent_off(connection, &id);
        Ok(reads.run(Lane::Interactive, off).await?)
    }

    /// The agent's accounts the project allows, in the person's order: every one, unless its rules name some.
    pub(super) async fn allowed(
        &self,
        agent_id: &str,
        rules: &AccountRules,
    ) -> Result<Vec<Account>, ActError> {
        let list = self.0.parts.accounts.of(agent_id).await?;
        let only = rules.only.iter().find(|(agent, _)| agent == agent_id);
        let Some((_, only)) = only else {
            return Ok(list);
        };
        let kept: Vec<_> = list
            .iter()
            .filter(|one| only.contains(&one.id))
            .cloned()
            .collect();
        // A project left with none of an agent's accounts, as when the one it named was removed, has all of them back.
        Ok(if kept.is_empty() { list } else { kept })
    }

    /// What the store keeps of each account's usage.
    pub(crate) async fn marks(&self, accounts: &[Account]) -> Result<Vec<Marks>, ActError> {
        let of: Vec<_> = accounts
            .iter()
            .map(|one| (one.agent_id.clone(), one.id.clone()))
            .collect();
        let now = self.now();
        let read = self.0.base.reads.run(Lane::Interactive, move |connection| {
            let marks = of
                .iter()
                .map(|(agent, id)| Marks::of(connection, agent, id, now));
            marks.collect::<Result<Vec<_>, _>>()
        });
        Ok(read.await?)
    }

    pub(super) async fn marks_of(&self, account: &Account) -> Result<Marks, ActError> {
        let marks = self.marks(std::slice::from_ref(account)).await?;
        Ok(marks.into_iter().next().unwrap_or_default())
    }

    pub(super) async fn check(&self, account: &Account) -> SignInCheck {
        self.0.parts.sign_ins.account(account, false).await
    }

    /// The accounts work on the agent can run on here: those the project allows that aren't signed out. Where the project
    /// doesn't rotate, only the first of them, whose being out of usage puts the agent out.
    pub(super) async fn runnable(
        &self,
        agent_id: &str,
        rules: &AccountRules,
    ) -> Result<Vec<Way>, ActError> {
        let mut found = Vec::new();
        for account in self.allowed(agent_id, rules).await? {
            let check = self.check(&account).await;
            if check.status != SignInStatus::SignedOut {
                found.push((account, check));
                if !rules.rotates {
                    break;
                }
            }
        }
        let accounts: Vec<_> = found.iter().map(|(account, _)| account.clone()).collect();
        let marks = self.marks(&accounts).await?;
        let ways = found.into_iter().zip(marks);
        let ways = ways.map(|((account, check), marks)| Way {
            account,
            check,
            marks,
        });
        Ok(ways.collect())
    }

    /// Ways in the order the project's strategy has them, for a model.
    pub(super) fn ordered<'a>(
        &self,
        ways: &'a [Way],
        strategy: AccountStrategy,
        model: Option<&str>,
    ) -> Vec<&'a Way> {
        let now = self.now();
        let mut list: Vec<_> = ways.iter().collect();
        if strategy == AccountStrategy::Random {
            let order = shuffled(ways.iter().map(|way| way.account.clone()).collect());
            let at = |way: &&Way| order.iter().position(|one| one.id == way.account.id);
            list.sort_by_key(at);
        }
        let left = |way: &&Way| way.marks.room(model, now).map(|room| room.left_percent);
        by_strategy(&mut list, strategy, None, left);
        list
    }

    pub(crate) async fn providers(
        &self,
        account: &Account,
        check: &SignInCheck,
    ) -> Vec<ProviderStands> {
        let sign_ins = &self.0.parts.sign_ins;
        sign_ins.providers(account, check).await.unwrap_or_default()
    }

    /// How the model's provider stands on the account: 0 listed and working, 1 not listed or no provider of its own, 2
    /// refused lately.
    async fn provider_standing(&self, account: &Account, model: Option<&str>) -> u8 {
        let agent = self.0.base.agents.find(&account.agent_id);
        let through = agent
            .as_deref()
            .zip(model)
            .and_then(|(agent, model)| through(agent, model));
        let Some(through) = through else {
            return 1;
        };
        let check = self.check(account).await;
        let providers = self.providers(account, &check).await;
        match providers.iter().find(|one| one.id == through) {
            None => 1,
            Some(one) if one.refused_at.is_none() => 0,
            Some(_) => 2,
        }
    }

    /// Whether an agent is out: every account work could run on here is, until when the first of them is back.
    pub async fn out(
        &self,
        agent_id: &str,
        project_id: Option<&str>,
    ) -> Result<Option<Out>, ActError> {
        let rules = self.rules(project_id).await?;
        let mut first: Option<Out> = None;
        for way in self.runnable(agent_id, &rules).await? {
            let Some(out) = way.marks.out else {
                return Ok(None);
            };
            if first.as_ref().is_none_or(|first| out.until < first.until) {
                first = Some(out);
            }
        }
        Ok(first)
    }

    /// Whether one account is out of usage; an account that is gone isn't.
    pub async fn out_account(&self, account_id: &str) -> Result<Option<Out>, ActError> {
        let account = self.known(account_id).await?;
        Ok(match account {
            Some(account) => self.marks_of(&account).await?.out,
            None => None,
        })
    }

    async fn known(&self, account_id: &str) -> Result<Option<Account>, ActError> {
        match self.0.parts.accounts.get(account_id).await {
            Ok(account) => Ok(Some(account)),
            Err(ActError::Read(ReadError::NotFound { .. })) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// How much room an account's plan has, for a model where one is named; none where nothing is read.
    pub async fn room(
        &self,
        account_id: &str,
        model: Option<&str>,
    ) -> Result<Option<Room>, ActError> {
        Ok(match self.known(account_id).await? {
            Some(account) => self.marks_of(&account).await?.room(model, self.now()),
            None => None,
        })
    }

    /// Whether the project moves work through an agent's accounts.
    pub async fn rotates(&self, project_id: &str) -> Result<bool, ActError> {
        Ok(self.rules(Some(project_id)).await?.rotates)
    }

    /// Whether a new step on the agent should steer clear of it: every account work could run on here is out or nearly out,
    /// and one is only nearly out (one that is all out is `out`'s). The one with the most room left, to say how little; none
    /// where any has room, or isn't read.
    pub async fn nearly_out(
        &self,
        agent_id: &str,
        project_id: Option<&str>,
        model: Option<&str>,
    ) -> Result<Option<Room>, ActError> {
        let rules = self.rules(project_id).await?;
        // Of those that may offer the model: one known not to is no way to it, room or not.
        let lacking = self.lacking(agent_id, model);
        let mut most: Option<Room> = None;
        for way in self.runnable(agent_id, &rules).await? {
            if lacking.contains(&way.account.id) || way.marks.out.is_some() {
                continue;
            }
            let room = way.marks.room(model, self.now()).filter(Room::low);
            let Some(room) = room else {
                return Ok(None);
            };
            if most
                .as_ref()
                .is_none_or(|most| room.left_percent > most.left_percent)
            {
                most = Some(room);
            }
        }
        Ok(most)
    }

    /// The accounts of the agent known not to offer a model.
    pub(super) fn lacking(&self, agent_id: &str, model: Option<&str>) -> HashSet<String> {
        let models = &self.0.parts.models;
        model.map_or_else(HashSet::new, |model| models.lacking(agent_id, model))
    }

    /// Whether a lead's account, or every one it could run on, has nothing left: until when.
    pub async fn spent(
        &self,
        agent_id: &str,
        account_id: Option<&str>,
        model: Option<&str>,
        project_id: &str,
    ) -> Result<Option<Out>, ActError> {
        let marks = match account_id {
            None => {
                let rules = self.rules(Some(project_id)).await?;
                let ways = self.runnable(agent_id, &rules).await?;
                let out = self.out(agent_id, Some(project_id)).await?;
                if out.is_some() {
                    return Ok(out);
                }
                ways.into_iter().map(|way| way.marks).collect()
            }
            Some(id) => match self.known(id).await? {
                None => Vec::new(),
                Some(account) => vec![self.marks_of(&account).await?],
            },
        };
        let now = self.now();
        let mut first: Option<Room> = None;
        // The earliest reset read first; a reading without one last.
        let reset = |room: &Room| {
            let at = room
                .resets_at
                .as_deref()
                .and_then(althar_agents::dates::date_parse);
            at.unwrap_or(i64::MAX)
        };
        for one in marks {
            if let Some(out) = one.out {
                if account_id.is_some() {
                    return Ok(Some(out));
                }
                continue;
            }
            let room = one.room(model, now).filter(|room| room.left_percent <= 0.0);
            let Some(room) = room else {
                return Ok(None);
            };
            if first
                .as_ref()
                .is_none_or(|first| reset(&room) < reset(first))
            {
                first = Some(room);
            }
        }
        Ok(first.map(|room| Out {
            agent_id: agent_id.to_owned(),
            account_id: room.account_id,
            until: (room.resets_at.clone()).unwrap_or_else(|| iso_of_millis(now + UNKNOWN_RESET)),
            resets_at: room.resets_at,
        }))
    }

    /// The account a session on the agent runs on, of those the project allows and, where the model is named, not known not
    /// to offer it: the one given; else the thread's own, while it can and isn't nearly out; else, where the project
    /// rotates, by its strategy among those not signed out or out of usage; where it doesn't, the first not signed out;
    /// else the first. Where it doesn't rotate, an account out of usage is still the one work runs on: its limit is handled
    /// as the project says.
    pub async fn pick(&self, input: Pick<'_>) -> Result<Account, ActError> {
        let Pick {
            agent_id, model, ..
        } = input;
        let rules = self.rules(input.project_id).await?;
        // A model named runs on an account offered it: each plan has models of its own, and one known not to offer it is
        // passed. One not asked yet may.
        let lacking = self.lacking(agent_id, model);
        let all = self.allowed(agent_id, &rules).await?;
        let offers = |account: &Account| !lacking.contains(&account.id);
        let offered: Vec<_> = all.iter().filter(|one| offers(one)).cloned().collect();
        // Every account the project allows is known not to offer it, where another of the agent's is known to: it can't run
        // here, as the project keeps that one out. Where none is known to, the model may still be offered, as an agent's
        // older list leaves out what its maker offers now, so every one allowed is as before.
        if offered.is_empty() && !lacking.is_empty() {
            let every = self.0.parts.accounts.of(agent_id).await?;
            if every.iter().any(offers) {
                let id = model.unwrap_or(agent_id);
                return Err(ReadError::not_found("offered_model", id).into());
            }
        }
        // One given is the agent's own: another agent's would sign it in as someone else. Given but known not to offer the
        // model, as a choice read before its account said, the step goes to one of the agent's that may instead.
        if let Some(id) = input.account_id {
            let given = self.0.parts.accounts.get(id).await?;
            if given.agent_id != agent_id {
                return Err(ReadError::not_found("account", id).into());
            }
            if offers(&given) || offered.is_empty() {
                return Ok(given);
            }
        }
        let list = if offered.is_empty() { all } else { offered };
        let marks = self.marks(&list).await?;
        let of = |account: &Account| {
            list.iter()
                .position(|one| one.id == account.id)
                .map(|at| &marks[at])
        };
        let now = self.now();
        let left = |account: &Account| {
            let room = of(account).and_then(|marks| marks.room(model, now));
            room.map(|room| room.left_percent)
        };
        let out = |account: &Account| of(account).is_some_and(|marks| marks.out.is_some());
        // Sleeping sessions keep an eligible account even in fixed-account projects. Other starts keep the thread's account
        // only in rotating projects.
        let last = match (input.prefer_account_id, input.thread_id) {
            (Some(preferred), _) => Some(preferred.to_owned()),
            (None, Some(thread)) if rules.rotates => self.last_of(thread, agent_id).await?,
            _ => None,
        };
        if let Some(own) = last.and_then(|last| list.iter().find(|one| one.id == last)) {
            let room = left(own).is_none_or(|left| match input.reserve {
                None => left >= NEARLY_OUT,
                Some(reserve) => left > reserve,
            });
            // Not where the model's provider refused it lately (OpenCode Go's expired key): another account may have it
            // working.
            if self.check(own).await.status != SignInStatus::SignedOut
                && (!rules.rotates || (!out(own) && room))
                && self.provider_standing(own, model).await < 2
            {
                return Ok(own.clone());
            }
        }
        // Where it rotates, by the saved strategy; otherwise the first signed-in account.
        let mut ordered = list.clone();
        if rules.rotates {
            if rules.strategy == AccountStrategy::Random {
                ordered = shuffled(ordered);
            }
            by_strategy(&mut ordered, rules.strategy, input.reserve, |one| left(one));
        }
        // For a model through a provider with a sign-in of its own (OpenCode Go): the accounts that list it working first,
        // then those that don't list it, then those it refused lately, each in the order given.
        if ordered.len() > 1 {
            let mut standing = Vec::new();
            for account in ordered {
                standing.push((self.provider_standing(&account, model).await, account));
            }
            standing.sort_by_key(|(stands, _)| *stands);
            ordered = standing.into_iter().map(|(_, account)| account).collect();
        }
        for account in ordered {
            let signed_out = self.check(&account).await.status == SignInStatus::SignedOut;
            if !signed_out && !(rules.rotates && out(&account)) {
                return Ok(account);
            }
        }
        let first = list.into_iter().next();
        first.ok_or_else(|| ReadError::not_found("account", agent_id).into())
    }

    /// The account of the thread's latest session on the agent.
    async fn last_of(&self, thread: &str, agent: &str) -> Result<Option<String>, ActError> {
        let of = [thread.to_owned(), agent.to_owned()];
        let last = self.0.base.reads.run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT account_id FROM provider_sessions WHERE thread_id = ?1 AND agent_id = ?2
                 ORDER BY started_at DESC LIMIT 1",
                of,
                |row| row.get::<_, Option<String>>(0),
            )
        });
        Ok(last.await?.flatten())
    }
}

/// The provider a model goes through, where its agent has a sign-in for each.
pub(crate) fn through<'a>(agent: &Agent, model: &'a str) -> Option<&'a str> {
    agent.sign_in.providers.as_ref()?.of(model)
}

/// Whether a subscription pays for a model on an account: the account's, or its model's provider's, by how the providers
/// stand there.
pub(super) fn plan_pays(
    agent: &Agent,
    check: &SignInCheck,
    through: Option<&str>,
    providers: &[ProviderStands],
) -> bool {
    if check.paid_by == Some(PaidBy::Plan) {
        return true;
    }
    let Some(through) = through else {
        return false;
    };
    on_plan_provider(agent, Some(through))
        && providers
            .iter()
            .any(|one| one.id == through && one.refused_at.is_none())
}

/// Whether a model goes through a provider of the agent's that is a plan with limits of its own (OpenCode Go), whatever
/// pays for the rest.
pub(crate) fn on_plan_provider(agent: &Agent, through: Option<&str>) -> bool {
    let plans = agent.sign_in.providers.as_ref();
    let plans = plans
        .and_then(|providers| providers.plans.as_deref())
        .unwrap_or_default();
    through.is_some_and(|through| plans.iter().any(|one| one == through))
}
