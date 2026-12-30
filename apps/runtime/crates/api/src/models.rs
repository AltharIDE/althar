//! Which agents and models there are to work with, of the `models` area (packages/runtime/src/api/models.ts): the models,
//! with what the person prefers of them and the room each has; downloading an agent; the agents a person connects
//! themselves; and how often each missed a report.

use std::sync::Arc;

use althar_kit::errors::ErrorCode;
use althar_record::{WriteError, Writing};
use althar_rt_place::agents::installs::catalog::{AgentCatalog, ConnectionRefused};
use althar_rt_place::agents::models::missed::missed_reports;
use althar_rt_place::agents::models::preferences;
use althar_rt_place::agents::models::rooms::model_rooms;
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::sessions::leading::Pick;
use althar_rt_sessions::turning_off::{AgentSwitch, turn_agent_off};
use althar_rt_store::{ActError, ReadError};
use althar_rt_workflow::model_moves::{self, Kept};
use althar_wire::generated::{
    AcpCatalog, AcpConnection, AgentModels, ApiError, CheckAcpConnectionPayload,
    GetAgentCatalogPayload, GetModelRoomsPayload, InstallAgentPayload, KeepTheModelPayload,
    MissedReports, ModelRoom, RemoveAcpConnectionPayload, SaveAcpConnectionPayload,
    SetAgentOffPayload, SetAgentPayload, SetDefaultEffortPayload, SetEffortPayload,
    SetModelBlockedPayload, SetModelPayload, UndoTheModelMovePayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::{Answered, Failure};
use althar_wire::wire::Float;
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::commanded::{Commanded, act};
use crate::errors::{act_failed, coded_with, read_failed};
use crate::{Asked, read};

/// `GetModels`.
pub async fn get_models((services, caller, _): Asked<NoPayload>) -> Answered<Vec<AgentModels>> {
    let catalog = services.agents.models.catalog().await;
    let catalog = catalog.map_err(act_failed(caller.rules.tag))?;
    Ok(catalog.into_iter().map(Into::into).collect())
}

/// `GetModelRooms`.
pub async fn get_model_rooms(
    (services, caller, payload): Asked<GetModelRoomsPayload>,
) -> Answered<Vec<ModelRoom>> {
    let rooms = model_rooms(&services.agents.limits, payload.project_id.as_deref()).await;
    let rooms = rooms.map_err(act_failed(caller.rules.tag))?;
    Ok(rooms.into_iter().map(Into::into).collect())
}

/// `GetMissedReports`.
pub async fn get_missed_reports(asked: Asked<NoPayload>) -> Answered<Vec<MissedReports>> {
    read("GetMissedReports", asked, |connection, reading, _| {
        let missed = missed_reports(connection, reading.clock.now_millis())?;
        let one = missed.into_iter().map(|missed| MissedReports {
            agent_id: missed.agent_id,
            model: missed.model,
            count: (missed.count as f64).into(),
            extra: Default::default(),
        });
        Ok(one.collect())
    })
    .await
}

/// Writes what the person prefers of an agent there is, and tells the windows of it.
async fn prefer<P: Send + 'static>(
    asked: Commanded<P>,
    agent_id: fn(&P) -> &str,
    write: impl FnOnce(&Writing<'_>, &P) -> Result<(), WriteError> + Send + 'static,
) -> Answered<()> {
    let known = asked
        .services
        .agents
        .base
        .agents
        .get(agent_id(&asked.payload));
    known.map_err(asked.failed())?;
    act(asked, move |writing, asked| {
        let given = &asked.payload;
        preferences::prefer(writing, agent_id(given), |writing| write(writing, given))?;
        Ok(())
    })
    .await
}

/// `SetDefaultEffort`.
pub async fn set_default_effort(asked: Commanded<SetDefaultEffortPayload>) -> Answered<()> {
    prefer(
        asked,
        |given| &given.agent_id,
        |writing, given| {
            preferences::set_default_effort(writing, &given.agent_id, &given.model, &given.effort)
        },
    )
    .await
}

/// `SetModelBlocked`.
pub async fn set_model_blocked(asked: Commanded<SetModelBlockedPayload>) -> Answered<()> {
    prefer(
        asked,
        |given| &given.agent_id,
        |writing, given| {
            preferences::set_model_blocked(writing, &given.agent_id, &given.model, given.blocked)
        },
    )
    .await
}

/// What turning an agent off reaches here.
struct Turning(Arc<Commanded<SetAgentOffPayload>>);

impl AgentSwitch for Turning {
    type Error = Failure;

    fn set_off<'a>(&'a self, agent_id: &'a str, off: bool) -> BoxFuture<'a, Answered<()>> {
        let asked = Commanded {
            services: self.0.services.clone(),
            caller: self.0.caller.clone(),
            command_id: self.0.command_id.clone(),
            payload: agent_id.to_owned(),
        };
        Box::pin(prefer(
            asked,
            |agent_id| agent_id,
            move |writing, agent_id| preferences::set_agent_off(writing, agent_id, off),
        ))
    }

    fn leave<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, Answered<()>> {
        Box::pin(async move {
            self.0.services.sessions.leave_agent(agent_id).await;
            Ok(())
        })
    }

    fn retell(&self) -> BoxFuture<'_, Answered<()>> {
        Box::pin(async move {
            self.0.services.agents.plan_usage.retell().await;
            Ok(())
        })
    }
}

/// `SetAgentOff`: the agent turned off as a whole, or on again. Off, each session on it hands its thread on from its next
/// turn; and the plan's view is told again: that wakes what waits on its reset to go where its work goes now, and takes a
/// warning to sign in to it from the window's bar.
pub async fn set_agent_off(asked: Commanded<SetAgentOffPayload>) -> Answered<()> {
    let (agent_id, off) = (asked.payload.agent_id.clone(), asked.payload.off);
    let over = Turning(Arc::new(asked));
    turn_agent_off(&over, &agent_id, off).await?;
    // What waits for one turned off goes to it once it is on again.
    over.0.services.sessions.agent_turned(&agent_id);
    Ok(())
}

/// Has a lead picked lead a thread from its next turn. A thread whose agents don't run here is refused whole.
async fn lead_picked<P>(asked: &Commanded<P>, pick: Pick) -> Answered<()> {
    let sessions = &asked.services.sessions;
    match sessions.may_run(&pick.thread_id).await {
        // No session is on a thread that isn't there, which is what it says.
        Ok(()) | Err(ActError::Read(ReadError::NotFound { .. })) => {}
        Err(error) => return Err(asked.failed()(error)),
    }
    let chosen = sessions.choose_lead(pick).await;
    chosen.map(drop).map_err(asked.failed())
}

/// `SetModel`.
pub async fn set_model(asked: Commanded<SetModelPayload>) -> Answered<()> {
    let given = &asked.payload;
    let pick = Pick {
        thread_id: given.thread_id.clone(),
        agent_id: given.agent_id.clone(),
        model: Some(given.model.clone()),
        effort: None,
    };
    lead_picked(&asked, pick).await
}

/// `SetEffort`.
pub async fn set_effort(asked: Commanded<SetEffortPayload>) -> Answered<()> {
    let given = &asked.payload;
    let pick = Pick {
        thread_id: given.thread_id.clone(),
        agent_id: given.agent_id.clone(),
        model: None,
        effort: Some(given.effort.clone()),
    };
    lead_picked(&asked, pick).await
}

/// `SetAgent`.
pub async fn set_agent(asked: Commanded<SetAgentPayload>) -> Answered<()> {
    let given = &asked.payload;
    let pick = Pick {
        thread_id: given.thread_id.clone(),
        agent_id: Some(given.agent_id.clone()),
        ..Pick::default()
    };
    lead_picked(&asked, pick).await
}

/// `KeepTheModel`: kept, it leads the task's thread again from its next turn, where a session is on it.
pub async fn keep_the_model(asked: Commanded<KeepTheModelPayload>) -> Answered<()> {
    let (sessions, failed) = (asked.services.sessions.clone(), asked.failed());
    let kept = act(asked, |writing, asked| {
        model_moves::keep(writing, &asked.payload.item_id)
    });
    let Kept {
        thread_id,
        agent_id,
        model,
    } = kept.await?;
    let Some(thread_id) = thread_id else {
        return Ok(());
    };
    let on = sessions.on(&thread_id);
    let led = if on.is_some_and(|on| on.agent.id == agent_id) {
        let pick = Pick {
            thread_id,
            model: Some(model),
            ..Pick::default()
        };
        match sessions.choose_lead(pick).await {
            // Over by now, with none to lead.
            Err(ActError::Refused(code)) if *code == ErrorCode::NoSession => Ok(()),
            chosen => chosen.map(drop),
        }
    } else {
        let lead = LeadChoice {
            agent_id,
            model: Some(model),
            effort: None,
        };
        sessions.lead_by(&thread_id, lead).await.map(drop)
    };
    led.map_err(failed)
}

/// `UndoTheModelMove`.
pub async fn undo_the_model_move(asked: Commanded<UndoTheModelMovePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        model_moves::undo(writing, &asked.payload.item_id)
    })
    .await
}

/// `InstallAgent`: installed, it is asked its models again.
pub async fn install_agent(asked: Commanded<InstallAgentPayload>) -> Answered<()> {
    let agents = &asked.services.agents;
    let agent_id = &asked.payload.agent_id;
    let agent = agents.base.agents.get(agent_id).map_err(asked.failed())?;
    if let Err(failed) = agents.installs.install(&agent, None).await {
        tracing::warn!(
            agent = failed.agent_id,
            reason = failed.reason,
            "An agent couldn't be downloaded"
        );
        return Err(ApiError::new("InstallFailed", &failed.summary).into());
    }
    agents.models.forget(agent_id);
    Ok(())
}

/// One type as another whose JSON is the same: the catalog's own and the contract's.
fn as_wire<T: DeserializeOwned>(tag: &'static str, own: &impl Serialize) -> Answered<T> {
    let read = serde_json::to_value(own).and_then(serde_json::from_value);
    read.map_err(|error| read_failed(tag)(ReadError::unreadable(tag, error)))
}

/// `GetAgentCatalog`.
pub async fn get_agent_catalog(
    (services, caller, payload): Asked<GetAgentCatalogPayload>,
) -> Answered<AcpCatalog> {
    let catalog = services.agents.catalog.read(payload.refresh == Some(true));
    as_wire(caller.rules.tag, &catalog)
}

/// The agents a person connects as a command changes them: what it writes names who asked and the command.
fn catalog<P>(asked: &Commanded<P>) -> AgentCatalog {
    asked.services.agents.catalog.caused(asked.cause())
}

/// The revision a change of the connections is in, or why it wasn't made.
fn changed(outcome: Result<i64, ConnectionRefused>) -> Answered<Float> {
    match outcome {
        Ok(revision) => Ok((revision as f64).into()),
        Err(ConnectionRefused { why, said }) => {
            let code = ErrorCode::AgentConnectionRefused { why };
            Err(Failure::Fail(coded_with(
                "AcpConnectionRefused",
                &code,
                said,
            )))
        }
    }
}

/// `SaveAcpConnection`.
pub async fn save_acp_connection(asked: Commanded<SaveAcpConnectionPayload>) -> Answered<Float> {
    let connection: &AcpConnection = &asked.payload.connection;
    let connection = as_wire(asked.caller.rules.tag, connection)?;
    changed(catalog(&asked).save(connection).await)
}

/// `CheckAcpConnection`.
pub async fn check_acp_connection(asked: Commanded<CheckAcpConnectionPayload>) -> Answered<Float> {
    changed(catalog(&asked).check(&asked.payload.agent_id).await)
}

/// `RemoveAcpConnection`.
pub async fn remove_acp_connection(
    asked: Commanded<RemoveAcpConnectionPayload>,
) -> Answered<Float> {
    changed(catalog(&asked).remove(&asked.payload.agent_id).await)
}
