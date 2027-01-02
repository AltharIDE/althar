//! A request that waits for the person: its call opened, with what an "always" would keep, and its agent held until they
//! answer.

use std::sync::Arc;

use althar_agents::connection::PermissionDecision;
use althar_domain::{ProviderSessionState, kinds};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::states::attention::open_attention;
use althar_record::{Writing, fields, set};
use althar_rt_store::live::{CallOpened, LiveEvent};
use althar_rt_store::{ActError, Lane};
use althar_rules::always::{TallyKind, always_of};
use althar_rules::context::RuleContext;
use althar_rules::irreversible::irreversible_of;
use althar_rules::tools::plain_title;

use super::Shared;
use super::asked::{Asked, json, settled, word};
use super::kept::{By, said_of_call};
use super::now::Ruled;
use super::sessions::{move_session, state_of};
use super::waiting::{Deciding, Waiting};

/// Why the person is asked, and whether a rule keeps it for them.
pub(super) struct Why {
    pub reason: String,
    pub held: bool,
}

/// A lead's request that the rules leave to the person.
pub(super) struct Ask {
    pub why: Why,
    /// What the rules read it in, before the project's.
    pub rules: RuleContext,
    pub ruled: Ruled,
    pub inside: bool,
    pub kind: TallyKind,
}

/// What a request's call keeps, as its card reads it.
fn payload_of(
    asked: &Asked,
    why: &Why,
    irreversible: Option<Json>,
    always: Json,
    kind: TallyKind,
) -> Json {
    let paths = asked.read.every_path().into_iter().map(Json::from);
    fields! {
        "title" => plain_title(&asked.request.title),
        "kind" => word(&asked.request.kind),
        "command" => asked.read.command(),
        "paths" => Json::List(paths.collect()),
        "reason" => why.reason.as_str(),
        "held" => why.held,
        // What its card says, where the rules read it as what can't be undone (ADR-097).
        "irreversible" if irreversible,
        "always" => always,
        // What it is counted as (ADR-071), beside the kind of tool call it is.
        "counted" => word(&kind),
    }
}

impl Shared {
    /// Opens the call and waits for its answer, whoever gives it.
    pub(super) async fn ask_the_person(
        self: &Arc<Self>,
        deciding: &Arc<Deciding>,
        asked: &Arc<Asked>,
        ask: Ask,
    ) -> Result<PermissionDecision, ActError> {
        let Ask {
            why,
            rules,
            ruled,
            inside,
            kind,
        } = ask;
        // What an "always" would keep, where it would hold.
        let (of, read, machine) = (
            asked.clone(),
            ruled.context.clone(),
            self.parts.machine.clone(),
        );
        let (always, irreversible) = (self.parts.cpu)
            .run(Lane::Interactive, move || {
                let always = always_of(&of.read, &read, &machine);
                (always, irreversible_of(&of.read, &read, &machine))
            })
            .await;
        let irreversible = irreversible.as_ref().map(json);
        let payload = payload_of(asked, &why, irreversible, json(&always), kind);
        let attention_id = (self.parts.ledger.making()).id::<kinds::AttentionRequest>()?;
        let (waiting, told) = Waiting::new(asked.clone(), rules.clone(), always, inside, kind);
        let waiting = Arc::new(waiting);
        // Held before its call can be read, so an answer to it finds it.
        if !(self.state).wait(&attention_id, waiting.clone(), deciding) {
            return Err(ErrorCode::AttentionClosed.into());
        }
        let opened = self.open(deciding, asked, &attention_id, payload, why.reason.clone());
        if let Err(error) = opened.await {
            self.state.over(&attention_id);
            return Err(error);
        }
        // The rules, or the task's switch, may have changed while the call was being made, and been decided again without
        // it: then it is decided again now.
        let context = &asked.context;
        let now = (self.rules_now(&context.project_id, context.task_id.as_deref())).await?;
        if now.policy_id != ruled.policy_id || now.project.mode != ruled.project.mode {
            let again = self.by_rules(asked, &rules, inside).await?;
            if let Some(settled) = settled(&again.verdict, &again.policy_id) {
                self.settle(&attention_id, &waiting, settled, None).await?;
            }
        }
        if self.state.waiting(&attention_id).is_some() {
            self.parts.live.tell(LiveEvent::AttentionNeeded(CallOpened {
                thread_id: context.thread_id.clone(),
                attention_id,
                title: plain_title(&asked.request.title),
                reason: why.reason,
            }));
        }
        match told.await {
            Ok(decision) => Ok(decision),
            // Withdrawn: whoever withdrew it says so, and nothing more is decided here.
            Err(_) => Err(ErrorCode::AttentionClosed.into()),
        }
    }

    /// Records the call, and its session as waiting on it.
    async fn open(
        &self,
        deciding: &Arc<Deciding>,
        asked: &Arc<Asked>,
        attention_id: &str,
        payload: Json,
        reason: String,
    ) -> Result<(), ActError> {
        let (asked, attention_id) = (asked.clone(), attention_id.to_owned());
        let instance = self.parts.instance.clone();
        let open = move |writing: &Writing<'_>| -> Result<(), ActError> {
            let context = &asked.context;
            let columns = set!("attention_requests";
                "id" => attention_id.clone(),
                "project_id" => context.project_id.clone(),
                "task_id" if context.task_id.clone(),
                "permission_request_id" => asked.request_id.clone(),
                "kind" => "permission".to_owned(),
                "addressee_actor_id" => instance.person_id,
                "payload" => payload.text(),
                "action_digest" => asked.digest.clone(),
                "created_at" => writing.timestamp()?,
            );
            open_attention(writing, columns, "Permissions.decideRequest")?;
            let by = By {
                actor_id: &instance.system_id,
                command_id: None,
            };
            said_of_call(
                writing,
                &context.project_id,
                &attention_id,
                (1, "attention_request.opened"),
                Some(fields! { "reason" => reason }),
                by,
            )?;
            if state_of(writing, &context.session_id)?.as_deref() != Some("waiting_approval") {
                let set = set!("provider_sessions";);
                let to = ProviderSessionState::WaitingApproval;
                move_session(writing, &context.session_id, to, set, "Permissions.ask")?;
            }
            Ok(())
        };
        self.write(deciding, open).await
    }
}
