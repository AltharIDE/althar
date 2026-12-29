//! A request decided: by the rules here, the coordinator ([`super::judging`]) or the person ([`super::asking`]), and
//! withdrawn where whoever asked goes before it is.

use std::sync::Arc;

use althar_agents::connection::{Decided, PermissionDecision, PermissionRequest};
use althar_domain::{AggregateType, kinds};
use althar_kit::background::Latch;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::follow_ups::{CallClosed, Outcome};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::first;
use althar_rt_store::tools::calls::essentials;
use althar_rt_store::{ActError, Lane};
use althar_rules::always::{TallyKind, tally_kind_of};
use althar_rules::context::{RuleContext, Verdict};
use althar_rules::decide::{decide_inside, runs_inside};
use althar_rules::reader::{ReaderOptions, ReaderVerdict, decide_reader};
use tokio::sync::OnceCell;

use super::asked::{Asked, allowed, json, refused, settled, word};
use super::asking::{Ask, Why};
use super::judging::Judged;
use super::kept::{self, Deciding as Recorded};
use super::sessions::{Release, release_session};
use super::waiting::{Action, CallOf, Deciding};
use super::{Permissions, RequestContext, Role, Shared, could_not_decide};

/// A request from its first moment until its agent has the answer: let go of before then, it is withdrawn.
struct Held {
    shared: Arc<Shared>,
    deciding: Arc<Deciding>,
    decided: bool,
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.decided {
            self.shared.state.decided(&self.deciding.request_id);
            return;
        }
        self.deciding.stopped.open();
        let (shared, deciding) = (self.shared.clone(), self.deciding.clone());
        // Known as being decided until it is withdrawn, so whoever ends its session waits for it.
        let withdraw = async move {
            shared.withdraw(&deciding).await;
            shared.state.decided(&deciding.request_id);
        };
        // Whoever let go of it may be anywhere, so the runtime's threads do it.
        let _on = self.shared.handle.enter();
        let Self { shared, .. } = self;
        (shared.parts.background).fork("Permissions.withdraw", &shared.parts.scope, withdraw);
    }
}

impl Permissions {
    /// Decides a request: the connection's `on_permission`. None where its session's requests were withdrawn meanwhile.
    /// Let go of before it is decided, as where its turn is stopped, it is withdrawn, its call with it.
    pub async fn decide(
        &self,
        context: RequestContext,
        request: PermissionRequest,
    ) -> Option<PermissionDecision> {
        let shared = &self.shared;
        let request_id = match shared
            .parts
            .ledger
            .making()
            .id::<kinds::PermissionRequest>()
        {
            Ok(id) => id,
            Err(error) => {
                tracing::error!(error = %error, "Could not decide a permission request");
                return Some(could_not_decide());
            }
        };
        let deciding = Arc::new(Deciding {
            project_id: context.project_id.clone(),
            thread_id: context.thread_id.clone(),
            session_id: context.session_id.clone(),
            request_id,
            stopped: Latch::default(),
            withdrawn: OnceCell::new(),
        });
        shared.state.decide(deciding.clone());
        let mut held = Held {
            shared: shared.clone(),
            deciding: deciding.clone(),
            decided: false,
        };
        let decided = tokio::select! {
            biased;
            // Whoever stopped it withdraws it.
            () = deciding.stopped.wait() => None,
            decided = shared.decided(&deciding, context, request) => Some(decided),
        };
        let decided = match decided {
            Some(Err(error)) => {
                tracing::error!(error = %error, "Could not decide a permission request");
                // Its call never stays open for an agent that was answered.
                shared.withdraw(&deciding).await;
                Some(could_not_decide())
            }
            Some(Ok(decision)) => Some(decision),
            None => None,
        };
        held.decided = true;
        decided
    }

    /// Withdraws every request a session is still waiting on, as when its agent has gone. What was set aside belongs to
    /// the person now, not to the session: its end leaves it open to answer.
    pub async fn withdraw_all(&self, session_id: &str) {
        for deciding in self.shared.state.deciding_of(session_id) {
            deciding.stopped.open();
            self.shared.withdraw(&deciding).await;
        }
    }
}

/// What was withdrawn of a request.
enum Withdrawn {
    /// Its call, by its id, and the request with it.
    Call(String),
    /// The request alone, which had no call open, or nothing.
    Request,
    /// Nothing: its call is the person's.
    Persons,
}

impl Shared {
    /// Writes for a request being decided, unless it was withdrawn: its withdrawing comes after everything of it.
    pub(super) async fn write<T: Send + 'static>(
        &self,
        deciding: &Arc<Deciding>,
        body: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        let deciding = deciding.clone();
        (self.parts.ledger)
            .write(None, move |writing| {
                if deciding.stopped.is_open() {
                    return Err(ErrorCode::AttentionClosed.into());
                }
                body(writing)
            })
            .await
    }

    /// Ends a request without a decision: the turn was cancelled or the session ended. Only the first does anything, and
    /// whoever asks after waits for it; one answered meanwhile stays answered.
    async fn withdraw(&self, deciding: &Arc<Deciding>) {
        (deciding.withdrawn)
            .get_or_init(|| self.withdraw_now(deciding))
            .await;
    }

    async fn withdraw_now(&self, deciding: &Arc<Deciding>) {
        let call = match self.state.call_of(&deciding.request_id) {
            CallOf::Persons => return,
            CallOf::Its(attention_id) => Some(attention_id),
            CallOf::None => None,
        };
        let waited = call.clone();
        let (of, system_id) = (deciding.clone(), self.parts.instance.system_id.clone());
        let withdrawn = (self.parts.ledger)
            .write::<_, ActError>(None, move |writing| {
                let mut withdrawn = None;
                if let Some(attention_id) = call
                    && let Some((stands, payload)) = kept::call(writing, &attention_id)?
                    && stands == "open"
                {
                    // Set aside just before: it is the person's by then, whatever becomes of its session.
                    if payload.get("setAside") == Some(&Json::Bool(true)) {
                        return Ok(Withdrawn::Persons);
                    }
                    let set = set!("attention_requests";);
                    let by = "Permissions.withdraw";
                    kept::withdrawn(writing, &of.project_id, &attention_id, by, set, &system_id)?;
                    withdrawn = Some(attention_id);
                }
                let state: Option<String> = writing.read(|connection| {
                    first(
                        connection,
                        "SELECT state FROM permission_requests WHERE id = ?1",
                        [&of.request_id],
                        |row| row.get(0),
                    )
                    .map_err(ActError::from)
                })?;
                if state.as_deref() == Some("open") {
                    let cancelled = ("cancelled", "permission_request.cancelled");
                    kept::move_request(
                        writing,
                        &of.project_id,
                        &of.request_id,
                        cancelled,
                        None,
                        &system_id,
                    )?;
                }
                if withdrawn.is_some() {
                    release_session(writing, &of.session_id, Release::Everything)?;
                }
                Ok(withdrawn.map_or(Withdrawn::Request, Withdrawn::Call))
            })
            .await;
        if let Some(attention_id) = waited
            && !matches!(withdrawn, Ok(Withdrawn::Persons))
        {
            self.state.over(&attention_id);
        }
        match withdrawn {
            Ok(Withdrawn::Persons | Withdrawn::Request) => {}
            Ok(Withdrawn::Call(attention_id)) => {
                self.parts.live.tell(LiveEvent::AttentionClosed(CallClosed {
                    thread_id: deciding.thread_id.clone(),
                    attention_id,
                    outcome: Outcome::Withdrawn,
                    set_aside: None,
                }));
            }
            Err(error) => {
                tracing::error!(error = %error, "Could not withdraw a permission request");
            }
        }
    }

    /// Decides a request, recorded as it is received and as it is decided.
    async fn decided(
        self: &Arc<Self>,
        deciding: &Arc<Deciding>,
        context: RequestContext,
        request: PermissionRequest,
    ) -> Result<PermissionDecision, ActError> {
        let request_id = deciding.request_id.clone();
        let (asked, inside) = (self.parts.cpu)
            .run(Lane::Interactive, move || {
                let asked = Asked::of(context, request, request_id);
                // A shell command the session's sandbox holds runs there without being read (ADR-071).
                let hold = asked.context.sandbox.as_ref();
                let inside = hold.is_some_and(|hold| runs_inside(&asked.read, hold));
                (Arc::new(asked), inside)
            })
            .await;
        self.received(deciding, &asked).await?;
        match &asked.context.rules {
            Role::Reader(options) => {
                let options = options.clone();
                self.for_a_reader(deciding, &asked, options, inside).await
            }
            Role::Task(rules) => {
                let rules = self.where_its_shell_is(&asked, (**rules).clone()).await;
                self.for_a_lead(deciding, &asked, rules, inside).await
            }
        }
    }

    /// Records a request as it is received.
    async fn received(&self, deciding: &Arc<Deciding>, asked: &Arc<Asked>) -> Result<(), ActError> {
        let (asked, system_id) = (asked.clone(), self.parts.instance.system_id.clone());
        self.write(deciding, move |writing| {
            let (context, request) = (&asked.context, &asked.request);
            // The rules read the whole input; the record keeps its command and paths (07), and names what it left out.
            let given = request.raw_input.clone().map(Json::from);
            let mut kept = essentials(given.as_ref());
            if !kept.cut.is_empty() {
                let cut = kept.cut.iter().map(Json::from).collect();
                kept.input.set_before("_cut", Json::List(cut), &[]);
            }
            writing.insert(&set!("permission_requests";
                "id" => asked.request_id.clone(),
                "project_id" => context.project_id.clone(),
                "provider_session_id" => context.session_id.clone(),
                "tool_call_id" => request.tool_call_id.clone(),
                "tool_kind" => word(&request.kind),
                "title" => request.title.clone(),
                "raw_input" => kept.input.text(),
                "options" => json(&request.options).text(),
                "action_digest" => asked.digest.clone(),
                "state" => "open".to_owned(),
                "received_at" => writing.timestamp()?,
            ))?;
            writing.record(&Fact {
                project_id: Some(&context.project_id),
                aggregate_type: AggregateType::PermissionRequest,
                aggregate_id: &asked.request_id,
                revision: 1,
                kind: "permission_request.received",
                payload: fields! {
                    "title" => request.title.as_str(),
                    "kind" => word(&request.kind),
                },
                actor_id: &system_id,
                command_id: None,
            })?;
            Ok(())
        })
        .await
    }

    /// A lead's rules with where its shell is now, where its agent says: what a command names relatively is read from
    /// there.
    async fn where_its_shell_is(&self, asked: &Arc<Asked>, mut rules: RuleContext) -> RuleContext {
        let Some(shell) = asked.context.shell.clone().filter(|_| asked.runs()) else {
            return rules;
        };
        if let Some(shell) = self.parts.cpu.run(Lane::Interactive, move || shell()).await {
            rules.shell = Some(shell);
        }
        rules
    }

    /// Answers a role that only reads, at once: allowed, or refused with a reason it reads.
    async fn for_a_reader(
        self: &Arc<Self>,
        deciding: &Arc<Deciding>,
        asked: &Arc<Asked>,
        options: ReaderOptions,
        inside: bool,
    ) -> Result<PermissionDecision, ActError> {
        let (of, machine) = (asked.clone(), self.parts.machine.clone());
        let decision = (self.parts.cpu)
            .run(Lane::Interactive, move || {
                if !inside {
                    return match decide_reader(&of.read, &options, &machine) {
                        ReaderVerdict::Allow => allowed("This role may do this."),
                        ReaderVerdict::Deny { reason } => refused(reason),
                    };
                }
                match decide_inside(&of.read, None, &machine) {
                    Verdict::Allow { .. } => allowed("It runs inside the sandbox."),
                    Verdict::Deny { reason } => refused(reason),
                    Verdict::Ask { .. } | Verdict::Judge { .. } => refused(""),
                }
            })
            .await;
        let kind = if inside {
            TallyKind::Credentials
        } else {
            TallyKind::Reader
        };
        let by = self.parts.instance.system_id.clone();
        let decided = (decision, by, kind);
        self.decide_as(deciding, asked, None, decided).await
    }

    /// Records a decision nobody was asked for: it, once it is kept. A lead's comes with its `rules`, which say where its
    /// shell is, and so which repository its push goes from.
    async fn decide_as(
        self: &Arc<Self>,
        deciding: &Arc<Deciding>,
        asked: &Arc<Asked>,
        rules: Option<&RuleContext>,
        (decision, actor_id, kind): (PermissionDecision, String, TallyKind),
    ) -> Result<PermissionDecision, ActError> {
        let pass = match rules {
            Some(rules) => self.pass_for(asked, rules, &decision).await,
            None => None,
        };
        let (shared, asked) = (self.clone(), asked.clone());
        self.write(deciding, move |writing| {
            let recorded = Recorded {
                kind: Some(kind),
                pass,
                ..Recorded::by(&actor_id, &decision)
            };
            shared.record(writing, &asked, recorded)?;
            Ok(decision)
        })
        .await
    }

    /// Decides a lead's request. The rules first, the allow rules among them: the coordinator judges only what none of
    /// them answers, and the person what is left.
    async fn for_a_lead(
        self: &Arc<Self>,
        deciding: &Arc<Deciding>,
        asked: &Arc<Asked>,
        rules: RuleContext,
        inside: bool,
    ) -> Result<PermissionDecision, ActError> {
        let mut ruled = self.by_rules(asked, &rules, inside).await?;
        let (of, context) = (asked.clone(), ruled.context.clone());
        let machine = self.parts.machine.clone();
        let count = move || tally_kind_of(&of.read, &context, &machine);
        let kind = self.parts.cpu.run(Lane::Interactive, count).await;
        // A call its lead went on without, and the person has since allowed: it goes through once, short of what is never
        // allowed.
        let denied = matches!(ruled.verdict, Verdict::Deny { .. });
        if !denied && self.state.take_granted(&Action::of(asked)) {
            let decision = allowed("Allowed by the person while you went on without it.");
            let by = self.parts.instance.person_id.clone();
            let decided = (decision, by, kind);
            return self.decide_as(deciding, asked, Some(&rules), decided).await;
        }
        if matches!(ruled.verdict, Verdict::Judge { .. }) {
            ruled = match self.judged(deciding, asked, &rules, ruled, kind).await? {
                Judged::Decided(decision) => return Ok(decision),
                Judged::Left(ruled) => *ruled,
            };
        }
        // What the rules refuse outright, such as an agent changing things on the code host, is answered at once with what
        // to do instead; what they let through, by the allow rules where they did, goes through.
        if let Some(mut settled) = settled(&ruled.verdict, &ruled.policy_id) {
            // What the sandbox holds says so on the record, not that a rule let it through.
            if inside && settled.decision.decision == Decided::Allow {
                settled.decision = allowed("It runs inside the sandbox.");
                settled.cited = None;
            }
            let pass = self.pass_for(asked, &rules, &settled.decision).await;
            let (shared, asked) = (self.clone(), asked.clone());
            return self
                .write(deciding, move |writing| {
                    let system_id = &shared.parts.instance.system_id;
                    let recorded = Recorded {
                        kind: Some(kind),
                        cited: settled.cited.as_ref(),
                        pass,
                        ..Recorded::by(system_id, &settled.decision)
                    };
                    shared.record(writing, &asked, recorded)?;
                    Ok(settled.decision)
                })
                .await;
        }
        let Verdict::Ask { reason, held } = &ruled.verdict else {
            return Ok(could_not_decide());
        };
        let why = Why {
            reason: reason.clone(),
            held: *held,
        };
        let ask = Ask {
            why,
            rules,
            ruled,
            inside,
            kind,
        };
        self.ask_the_person(deciding, asked, ask).await
    }
}
