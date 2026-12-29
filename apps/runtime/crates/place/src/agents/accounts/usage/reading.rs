//! One account's usage, read as its agent's strategy says: from its own channel, from its provider's endpoint where no
//! session has said for a while, from its listing of sign-ins, or not at all, and why.

use althar_agents::dates::date_parse;
use althar_agents::programs::version::major_of;
use althar_agents::registry::{Agent, PaidBy, UsageRead as Way};
use althar_agents::sign_in::{SignInCheck, SignInStatus};
use althar_agents::usage::{
    AccountUsage, CredentialResolution, CredentialsRead, EndpointRead, EndpointSource, OPENCODE_GO,
    OpenCodeCredential, UsageAccount, UsageFault, UsagePair, UsageRead, UsageSource,
    UsageSourceSpec, go_readable, left_of, no_reading_of, opencode_cannot_list, plan_pair_of,
    resolve_opencode_credential, said, stops_work, usage_failure_of, usage_pairs,
};
use althar_rt_store::ActError;
use althar_wire::generated::UsageFaultKind;
use std::sync::Arc;

use super::held::{Dated, Fault, Held, Paid, dated, key_of, past};
use super::{HEARD_LATELY, Listing, PlanUsage};
use crate::agents::accounts::Account;

/// Why an account is read.
#[derive(Clone, Copy, Default)]
pub(super) struct Why {
    /// Steering wants it read again, whatever a session said lately.
    pub on_demand: bool,
    /// It has just reached its limit.
    pub after_limit: bool,
    /// Its listing of sign-ins is asked again too.
    pub refresh_listing: bool,
}

/// An account being read.
struct Reading<'a> {
    usage: &'a PlanUsage,
    account: &'a Account,
    agent: Arc<Agent>,
    check: SignInCheck,
    /// For a listing: which read of the account this is, and the check it goes by.
    lists: Option<(u64, Option<u64>)>,
    before: Option<Held>,
    why: Why,
}

/// The endpoint a plan's usage is read at, where it has one.
fn endpoint_of(
    pair: Option<&'static UsagePair>,
) -> Option<(&'static UsagePair, &'static EndpointSource)> {
    let pair = pair?;
    pair.sources.iter().find_map(|source| match source {
        UsageSourceSpec::Endpoint(source) => Some((pair, &**source)),
        _ => None,
    })
}

fn fault_kind(fault: UsageFault) -> UsageFaultKind {
    match fault {
        UsageFault::Expired => UsageFaultKind::Expired,
        UsageFault::SourceChanged => UsageFaultKind::SourceChanged,
        UsageFault::Unreachable => UsageFaultKind::Unreachable,
        UsageFault::NoSource => UsageFaultKind::NoSource,
    }
}

impl PlanUsage {
    /// Reads one account from its agent's source and keeps what it said.
    pub(super) async fn read_account(&self, account: &Account, why: Why) -> Result<(), ActError> {
        let Some(agent) = self.0.base.agents.find(&account.agent_id) else {
            return Ok(());
        };
        // How its usage is read is its strategy's; a listing of its sign-ins (OpenCode's) is costly, so it is kept and asked
        // again only when it is no longer what the sign-in check last read.
        let way = agent.strategy.usage;
        let generation = (way == Way::Listing).then(|| {
            let mut state = self.state();
            let generation = state.listing_reads.entry(account.id.clone()).or_default();
            *generation += 1;
            *generation
        });
        let listing = match generation {
            Some(_) if !why.refresh_listing => self.state().listings.get(&account.id).cloned(),
            _ => None,
        };
        let sign_ins = &self.0.sign_ins;
        let known = sign_ins.cached_marked(account);
        let known = known.filter(|(_, mark)| listing.as_ref().is_some_and(|one| one.mark == *mark));
        let (check, mark) = match known {
            Some((check, mark)) => (check, Some(mark)),
            None => sign_ins.marked(account, false).await,
        };
        let signed_out = check.status == SignInStatus::SignedOut;
        let key = check.paid_by == Some(PaidBy::Key);
        let reading = Reading {
            usage: self,
            account,
            check,
            lists: generation.map(|generation| (generation, mark)),
            before: self.state().held.get(&account.id).cloned(),
            why,
            agent,
        };
        if signed_out {
            let again = UsageFaultKind::SignInAgain;
            return reading.keep(reading.fault(again, said::SIGNED_OUT)).await;
        }
        if key && way != Way::Listing {
            return reading.keep(reading.key()).await;
        }
        match way {
            Way::Channel => reading.channel().await,
            Way::Sessions => reading.sessions().await,
            Way::Listing => {
                reading
                    .listing(listing.filter(|one| Some(one.mark) == mark))
                    .await
            }
            Way::Plan => reading.plan().await,
        }
    }
}

impl Reading<'_> {
    fn id(&self) -> &str {
        &self.account.id
    }

    /// Whether this is still the listing's latest read, of the sign-in it began with: a newer refresh or a forgotten
    /// connection owns its own result, even if this one finishes later.
    fn current(&self) -> bool {
        let Some((generation, mark)) = self.lists else {
            return true;
        };
        let latest = self.usage.state().listing_reads.get(self.id()).copied();
        let known = self.usage.0.sign_ins.cached_marked(self.account);
        latest == Some(generation) && mark.is_some() && known.map(|(_, mark)| mark) == mark
    }

    async fn keep(&self, next: Held) -> Result<(), ActError> {
        if self.lists.is_none() {
            return self.usage.keep(self.id(), next).await;
        }
        // The last look and the write go together, so an older write can't finish after a newer one.
        let _one = self.usage.0.listing_writes.lock().await;
        if !self.current() {
            return Ok(());
        }
        self.usage.keep(self.id(), next).await
    }

    /// A fault, with the reading held when it is kept: one a session said while the source was asked stays.
    fn fault(&self, kind: UsageFaultKind, message: &str) -> Held {
        let last = self.usage.state().held.get(self.id()).cloned();
        let last = last.unwrap_or_default();
        Held {
            agent_id: self.agent.id.clone(),
            fault: Some(Fault {
                kind,
                message: message.to_owned(),
            }),
            paid_by: None,
            no_reading: None,
            providers: None,
            ..last
        }
    }

    /// Paid with a key: nothing to read.
    fn key(&self) -> Held {
        Held {
            agent_id: self.agent.id.clone(),
            paid_by: Some(PaidBy::Key),
            ..Held::default()
        }
    }

    /// On a plan that reports no usage anyone can read: it says why, calmly.
    fn unread(&self, why: String) -> Held {
        Held {
            paid_by: Some(PaidBy::Plan),
            no_reading: Some(why),
            ..self.key()
        }
    }

    /// Its status says plan, but the sign-in its usage is read with isn't where its agent keeps it: what was heard stays, and
    /// an agent whose sessions say their windows says them after its next turn.
    fn unfound(&self) -> Held {
        let message = match self.agent.strategy.usage {
            Way::Sessions => said::AFTER_TURN,
            _ => said::NO_SIGN_IN,
        };
        self.fault(UsageFaultKind::NoDataYet, message)
    }

    /// What failed, in its own words, to the log only: the person is shown a short line (`said`). Once per change, as reads
    /// repeat.
    fn log_failure(&self, raw: Option<&str>) {
        let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
            return;
        };
        let mut state = self.usage.state();
        if state
            .failures
            .get(self.id())
            .is_some_and(|last| last == raw)
        {
            return;
        }
        state.failures.insert(self.id().to_owned(), raw.to_owned());
        drop(state);
        let (agent, account) = (&self.agent.id, self.id());
        tracing::warn!(agent, account, error = raw, "A usage reading failed");
    }

    /// What a source read; on a plan, where that is known by the reading alone (an agent whose status can't say).
    fn read(&self, usage: AccountUsage, paid_by: Option<PaidBy>) -> Held {
        let before = self.before.as_ref().and_then(|before| before.plan.clone());
        Held {
            agent_id: self.agent.id.clone(),
            source: Some(usage.source),
            plan: usage.plan.or(before),
            windows: dated(&usage.windows, &usage.observed_at),
            observed_at: Some(usage.observed_at),
            paid_by,
            ..Held::default()
        }
    }

    /// Its own channel, then its plan's endpoint.
    async fn channel(&self) -> Result<(), ActError> {
        let env = self.usage.0.accounts.env(self.account);
        let sources = &self.usage.0.sources;
        let asked = sources.channel(self.agent.clone(), env).await;
        let raw = match asked {
            // Its own channel read the plan's windows: it is on that plan, whether or not its status can say (Copilot's can't).
            UsageRead::Usage { usage } => {
                return self.keep(self.read(usage, Some(PaidBy::Plan))).await;
            }
            UsageRead::None => None,
            UsageRead::Failed { message } => {
                self.log_failure(Some(&message));
                Some(message)
            }
        };
        let pair = plan_pair_of(&self.agent.id);
        // Where its plan says why it has no reading beside its channel (Copilot's, whose answer is built from its SDK's types
        // and not yet seen against a real account), anything else it says is that, calmly, as before it was asked: never a
        // fault, whatever failed. Why it failed goes to the log.
        if let Some(why) = pair.and_then(no_reading_of) {
            return self.keep(self.unread(why.to_owned())).await;
        }
        let Some(raw) = raw else {
            let message = format!(
                "{} reported no plan window for this account.",
                self.agent.name
            );
            return self
                .keep(self.fault(UsageFaultKind::NoDataYet, &message))
                .await;
        };
        let failure = usage_failure_of(&raw);
        let kind = if failure.signed_out {
            UsageFaultKind::SignInAgain
        } else {
            UsageFaultKind::Unreachable
        };
        let failed = self.fault(kind, failure.said);
        // Its own channel couldn't answer, for another reason than its sign-in: its plan's endpoint instead (for Codex,
        // ChatGPT's own usage endpoint).
        match endpoint_of(pair) {
            Some(source) if !failure.signed_out => self.endpoint(source, failed).await,
            _ => self.keep(failed).await,
        }
    }

    /// What its sessions say, then its plan's endpoint.
    async fn sessions(&self) -> Result<(), ActError> {
        if !self.why.on_demand && self.heard_lately().await {
            return Ok(());
        }
        match endpoint_of(plan_pair_of(&self.agent.id)) {
            Some(source) => self.endpoint(source, self.unfound()).await,
            // With no endpoint, what its sessions said is all there is.
            None => Ok(()),
        }
    }

    /// Whether a session said its windows lately: fresher than the endpoint, which limits how often it is asked. Unless it
    /// holds a window no session has said as lately, or one whose reset has passed, as a model's own week only the endpoint
    /// says: that is read again, no more often than the reader asks, and waiting as long as the endpoint says. Out of usage,
    /// no session of it works to say otherwise: only the endpoint says the person reset their usage, topped up or changed
    /// plan, and what waits for the reset goes on as soon as it does.
    async fn heard_lately(&self) -> bool {
        let Some(before) = &self.before else {
            return false;
        };
        let now = self.usage.0.base.clock().now_millis();
        let lately = now - HEARD_LATELY.as_millis() as i64;
        let fresh = |one: &Dated| {
            !past(one.window.resets_at.as_deref(), now)
                && date_parse(&one.observed_at).is_some_and(|at| at > lately)
        };
        before.source == Some(UsageSource::AcpExtension)
            && !before.windows.is_empty()
            && before.windows.iter().all(fresh)
            && !before.full()
            && !self.usage.limited(self.id()).await
    }

    /// Its plan's endpoint, or why it has none.
    async fn plan(&self) -> Result<(), ActError> {
        use althar_agents::usage::Classification;
        let pair = plan_pair_of(&self.agent.id);
        if let Some(source) = endpoint_of(pair) {
            let none = match source.0.classification {
                Classification::Token => self.key(),
                _ => self.unfound(),
            };
            return self.endpoint(source, none).await;
        }
        let why = pair.and_then(no_reading_of).map(str::to_owned);
        let quiet = || {
            format!(
                "{} doesn’t report its usage to other apps.",
                self.agent.name
            )
        };
        self.keep(self.unread(why.unwrap_or_else(quiet))).await
    }

    /// A provider's usage endpoint, read with the account's own sign-in (ADR-062), from the account's home. With no sign-in
    /// for it there, `none` says what that is: for Kimi Code, a key; for an agent whose status said plan, a sign-in Althar
    /// couldn't find.
    async fn endpoint(
        &self,
        (pair, source): (&UsagePair, &EndpointSource),
        none: Held,
    ) -> Result<(), ActError> {
        let usage = self.usage;
        let (agent, accounts) = (&self.agent, &usage.0.accounts);
        let env = accounts.env(self.account);
        let variable = agent.home.variable.as_str();
        let own = env.get(variable).map(str::to_owned);
        let parent = usage.0.base.computer.env.get(variable);
        let named = own
            .as_deref()
            .or(parent)
            .is_some_and(|home| !home.is_empty());
        let account = UsageAccount {
            agent: agent.id.clone(),
            provider: pair.provider.clone(),
            home: own.unwrap_or_else(|| accounts.usual_of(agent)),
            named,
            agent_version: usage.version_of(agent).await,
        };
        let said = usage.state().sayings.get(self.id()).copied().unwrap_or(0);
        let asked = (usage.0.sources).endpoint(source.id.clone(), account, self.why.after_limit);
        let got = asked.await;
        if let EndpointRead::Fault {
            waiting: Some(waiting),
            ..
        } = &got
        {
            let retry_after = waiting.retry_after.as_deref().unwrap_or("none");
            let (agent, until) = (&agent.id, &waiting.until);
            tracing::info!(
                agent,
                retry_after,
                until,
                "A usage endpoint asked Althar to wait"
            );
        }
        // Kept one at a time with what sessions say, and against what is held by then: a session may have said its windows
        // meanwhile.
        let _one = usage.0.hearing.lock().await;
        let (fault, message, detail) = match got {
            EndpointRead::Usage { usage: got, .. } => {
                return self.keep(self.over(got, said)).await;
            }
            // A session said its windows while the endpoint was asked: they are fresher than why it couldn't answer.
            _ if usage.state().sayings.get(self.id()).copied().unwrap_or(0) != said => {
                return Ok(());
            }
            EndpointRead::None => return self.keep(none).await,
            EndpointRead::Fault {
                fault,
                message,
                detail,
                ..
            } => (fault, message, detail),
        };
        self.log_failure(detail.as_deref());
        let message = match fault {
            UsageFault::Expired => said::expired(&agent.name),
            _ => message,
        };
        self.keep(self.fault(fault_kind(fault), &message)).await
    }

    /// What an endpoint answered, over what is held. Window by window, the newer stays: one a session said while the endpoint
    /// was asked, which may yet answer with a later time, or since the answer's time, as when the reader gives its own from
    /// before it was asked to wait. The answer's others replace theirs, as a model's own week a session doesn't say; and a
    /// window it no longer has goes.
    fn over(&self, got: AccountUsage, said: u64) -> Held {
        let state = self.usage.state();
        let last = state.held.get(self.id());
        let saying = state.said_in.get(self.id());
        let at = date_parse(&got.observed_at);
        let newer = |one: &&Dated| {
            let since = date_parse(&one.observed_at) > at && at.is_some();
            let saying = saying.and_then(|saying| saying.get(&key_of(&one.window)));
            since || saying.is_some_and(|saying| *saying > said)
        };
        let newer: Vec<Dated> = last
            .map(|last| last.windows.iter().filter(newer).cloned().collect())
            .unwrap_or_default();
        let last = last.cloned().unwrap_or_default();
        drop(state);
        if newer.is_empty() {
            return self.read(got, None);
        }
        let stays = |one: &Dated| {
            newer
                .iter()
                .any(|kept| key_of(&kept.window) == key_of(&one.window))
        };
        let others = dated(&got.windows, &got.observed_at);
        let others: Vec<Dated> = others.into_iter().filter(|one| !stays(one)).collect();
        Held {
            agent_id: self.agent.id.clone(),
            source: last.source.or(Some(got.source)),
            plan: got.plan.or(last.plan),
            windows: newer.into_iter().chain(others).collect(),
            observed_at: last.observed_at.or(Some(got.observed_at)),
            ..Held::default()
        }
    }

    /// Its listing of the account's sign-ins, one a provider (OpenCode's).
    async fn listing(&self, listing: Option<Listing>) -> Result<(), ActError> {
        let usage = self.usage;
        let unclassified = |message: &str| self.fault(UsageFaultKind::CannotClassify, message);
        // Its listing is OpenCode 2's: on 1.x the command fails with its help, and what it can list says no plan from a key.
        let version = usage.version_of(&self.agent).await;
        let major = version.as_deref().and_then(major_of);
        if let Some(cannot) = opencode_cannot_list(&self.agent.name, major) {
            return self.keep(unclassified(&cannot)).await;
        }
        let env = usage.0.accounts.env(self.account);
        let credentials = match listing {
            Some(listing) => listing.credentials,
            None => {
                if !self.current() {
                    return Ok(());
                }
                usage.state().listings.remove(self.id());
                let sources = &usage.0.sources;
                let listed = sources.credentials(self.agent.clone(), env.clone()).await;
                if !self.current() {
                    return Ok(());
                }
                match listed {
                    CredentialsRead::Failed { message, detail } => {
                        self.log_failure(detail.as_deref());
                        return self.keep(unclassified(&message)).await;
                    }
                    CredentialsRead::Credentials { credentials } => {
                        if let Some((_, Some(mark))) = self.lists {
                            let credentials = credentials.clone();
                            let listing = Listing { mark, credentials };
                            usage.state().listings.insert(self.id().to_owned(), listing);
                        }
                        credentials
                    }
                }
            }
        };
        let providers = paid(&credentials);
        let has_go = credentials.iter().any(|one| one.provider == "opencode-go");
        let asked = if go_readable(&credentials) {
            usage.0.sources.go(self.agent.clone(), env).await
        } else {
            UsageRead::None
        };
        // Go refused its key lately, or OpenCode says it needs signing in, and nothing has put it right since: its models need
        // it signed in again first, though its key may be gone from the listing.
        let stand = usage.0.sign_ins.providers(self.account, &self.check).await;
        let refused = stand
            .unwrap_or_default()
            .iter()
            .any(|one| one.id == "opencode-go" && one.refused_at.is_some());
        if has_go || refused || matches!(asked, UsageRead::Usage { .. }) {
            return self.go(asked, providers, refused).await;
        }
        // A key needs nothing. A plan says why it has no reading, or that its sign-in isn't one Althar knows.
        let (mut unknown, mut unread) = (None, None);
        for credential in &credentials {
            match resolve_opencode_credential(credential) {
                CredentialResolution::Covered { pair } => {
                    if unread.is_none() && credential.pays == Some(PaidBy::Plan) {
                        unread = no_reading_of(pair).map(str::to_owned);
                    }
                }
                _ => {
                    unknown.get_or_insert_with(|| {
                        format!(
                            "OpenCode has a {} sign-in whose usage Althar cannot read yet.",
                            credential.provider
                        )
                    });
                }
            }
        }
        let next = match (unknown, unread) {
            (Some(unknown), _) => Held {
                paid_by: Some(PaidBy::Plan),
                ..unclassified(&unknown)
            },
            (None, Some(unread)) => self.unread(unread),
            (None, None) => self.key(),
        };
        self.keep(Held {
            providers: Some(providers),
            ..next
        })
        .await
    }

    /// OpenCode Go, which is the account's plan where it has Go's key, or its OpenCode Console sign-in reads Go's limits.
    async fn go(&self, asked: UsageRead, providers: Paid, refused: bool) -> Result<(), ActError> {
        let again = refused.then(|| Fault {
            kind: UsageFaultKind::SignInAgain,
            message: format!("{OPENCODE_GO} needs signing in again."),
        });
        let next = match asked {
            UsageRead::Usage { usage } => Held {
                source: Some(usage.source),
                windows: dated(&usage.windows, &usage.observed_at),
                observed_at: Some(usage.observed_at),
                fault: again,
                ..Held::default()
            },
            UsageRead::Failed { message } => {
                self.log_failure(Some(&message));
                // Its sign-in refused is told apart above, with its button: here only that the read failed.
                let failure = usage_failure_of(&message);
                let said = if failure.signed_out {
                    said::UNKNOWN
                } else {
                    failure.said
                };
                let failed = self.fault(UsageFaultKind::Unreachable, said);
                Held {
                    // Never read before: why is all there is to show, as for one connected and unread.
                    no_reading: failed.windows.is_empty().then(|| said.to_owned()),
                    fault: again.or_else(|| failed.fault.clone()),
                    ..failed
                }
            }
            // Connected, its usage unread: OpenCode reads it only through a Console sign-in.
            UsageRead::None => {
                let own = |pair: &&UsagePair| {
                    pair.agent == self.agent.id && pair.provider == "opencode-go"
                };
                let why = usage_pairs().iter().find(own).and_then(no_reading_of);
                let quiet = || format!("{OPENCODE_GO}’s usage can’t be read.");
                Held {
                    fault: again,
                    no_reading: Some(why.map_or_else(quiet, str::to_owned)),
                    ..Held::default()
                }
            }
        };
        self.keep(Held {
            agent_id: self.agent.id.clone(),
            plan: Some(OPENCODE_GO.to_owned()),
            paid_by: Some(PaidBy::Plan),
            providers: Some(providers),
            ..next
        })
        .await
    }
}

/// How each provider is paid, for what a task used of it (Spending): a turn is priced by the provider it ran on. A
/// provider with sign-ins paid two ways, or one Althar can't classify, is unknown: never taken for a key.
fn paid(credentials: &[OpenCodeCredential]) -> Paid {
    let mut providers = Paid::new();
    for credential in credentials {
        providers
            .entry(credential.provider.clone())
            .and_modify(|pays| *pays = pays.filter(|pays| credential.pays == Some(*pays)))
            .or_insert(credential.pays);
    }
    providers
}

impl Held {
    /// Whether one of its windows work stops at is used up.
    pub(super) fn full(&self) -> bool {
        let full = |one: &Dated| stops_work(&one.window) && left_of(&one.window) <= 0.0;
        self.windows.iter().any(full)
    }
}
