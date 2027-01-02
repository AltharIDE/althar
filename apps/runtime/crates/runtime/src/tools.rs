//! The tools Althar gives its agents, as this runtime answers them (`Errands.toolsHost`, packages/runtime/src/connections/
//! errands/errands.ts): what is read here is served, and each other is refused by its name, as not here yet
//! (apps/runtime/owedTools.json).

use std::sync::Arc;

use althar_kit::background::{Background, Scope};
use althar_record::Ledger;
use althar_record::json::Json;
use althar_rt_api::errors::{act_failed, change_failed};
use althar_rt_coordinator::tools as doing;
use althar_rt_coordinator::tools::planner::Planning;
use althar_rt_place::agents::services::AgentServices;
use althar_rt_read::tools::{Named, handlers, session};
use althar_rt_read::{Connection, Queries, Reading};
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::items::{AltharCall, keep_althar_call};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rt_workflow::drafts::tools::{self as filing, IssueTools};
use althar_rt_workflow::errands::taking::ToDo;
use althar_rt_workflow::errands::tools::{self as keeping, ErrandTools};
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::integrations::{self as reaching, IntegrationTools};
use althar_rt_workflow::pull_requests::tools::{self as pulling, PullRequestTools};
use althar_rt_workflow::runs::tools::{self as running, RunTools};
use althar_tools::access::{Access, Turn};
use althar_tools::catalog::Catalog;
use althar_tools::failure::{Failure, Fault, Says};
use althar_tools::guards::Situation;
use althar_tools::json::written;
use althar_tools::registry::{self, Registry};
use althar_tools::server::{Called, Host, ToolServer};
use althar_wire::server::Failure as CallFailed;
use futures_util::future::BoxFuture;

/// What the tools ask of the runtime they are served in.
struct Served {
    queries: Queries,
    ledger: Ledger,
    errands: ErrandTools,
}

impl Served {
    async fn read<T: Send + 'static>(
        &self,
        access: &Access,
        read: impl FnOnce(&Connection, &Reading, &Access) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, Failure> {
        let access = access.clone();
        let read = self
            .queries
            .read(Lane::Background, move |connection, reading| {
                read(connection, reading, &access)
            });
        // It has no words but its own.
        read.await
            .map_err(|error| Failure::Failed(Fault::of("SqlError", &error.to_string())))
    }
}

impl Host for Served {
    /// What an asked-for tool would do, on a read of its own, once the person's word for it stands.
    type Action = ToDo;

    fn turn<'a>(&'a self, access: &'a Access) -> BoxFuture<'a, Result<Turn, Failure>> {
        Box::pin(self.read(access, |connection, _, access| {
            session::turn(connection, access)
        }))
    }

    fn situation<'a>(&'a self, access: &'a Access) -> BoxFuture<'a, Result<Situation, Failure>> {
        Box::pin(self.read(access, session::situation))
    }

    fn execute<'a>(
        &'a self,
        _: &'a str,
        access: &'a Access,
        action: ToDo,
    ) -> BoxFuture<'a, Result<String, Failure>> {
        Box::pin(self.errands.execute(access, action))
    }

    fn called<'a>(&'a self, called: &'a Called) -> BoxFuture<'a, ()> {
        let called = called.clone();
        let kept = self.ledger.write(None, move |writing| {
            let access = &called.access;
            // What an agent sent is JSON, so it reads as what the record keeps.
            let input = Json::parse(&written(&called.input)).unwrap_or(Json::Null);
            let call = AltharCall {
                tool: &called.tool,
                input: &input,
                error: called.error.as_deref(),
            };
            keep_althar_call(
                writing,
                &access.project_id,
                &access.thread_id,
                &access.session_id,
                call,
            )
        });
        Box::pin(async move {
            // The thread says a little less of the call, which is answered all the same.
            let kept: Result<(), ActError> = kept.await;
            if let Err(error) = kept {
                tracing::debug!(%error, "A call to one of Althar's tools wasn't kept on its agent's own");
            }
        })
    }
}

/// The runtime's words for what failed under a tool, as a window hears them.
fn worded(error: ActError) -> Fault {
    let message = Some(error.to_string());
    said_of(act_failed("an agent's tool")(error), message)
}

/// The same, for what of a task's change didn't go.
pub fn change_worded(error: Failed) -> Fault {
    let message = Some(error.to_string());
    said_of(change_failed("an agent's tool")(error), message)
}

fn said_of(failed: CallFailed, message: Option<String>) -> Fault {
    match failed {
        CallFailed::Fail(said) => Fault {
            kind: said.reason,
            words: Some(said.message),
            message,
            answered: false,
        },
        CallFailed::Die(_) => Fault {
            message,
            ..Fault::default()
        },
    }
}

/// The runtime's words for its errors, as the tools say them.
pub const SAYS: Says = Says(worded);

/// The agents as the runtime has them.
struct Names(AgentServices);

impl Named for Names {
    fn agent(&self, id: &str) -> String {
        let agent = self.0.base.agents.find(id);
        agent.map_or_else(|| id.to_owned(), |agent| agent.name.clone())
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelNames, ActError>> {
        Box::pin(ModelNames::read(&self.0.limits))
    }
}

/// Why the tools couldn't be served.
pub type NoTools = Box<dyn std::error::Error + Send + Sync>;

/// Starts serving them, those that plan once `planning` has a planner, a run's once `run` has the runs and pull requests' once
/// `pulls` has what they stand on, on a port of their own, until `scope` closes.
pub async fn serve(
    queries: &Queries,
    (parts, planning, run, pulls, errands, issues, integrations): (
        &doing::Parts,
        &Planning,
        &RunTools,
        &PullRequestTools,
        &ErrandTools,
        &IssueTools,
        &IntegrationTools,
    ),
    agents: &AgentServices,
    has_app: bool,
    background: &Background,
    scope: &Scope,
) -> Result<ToolServer, NoTools> {
    let named: Arc<dyn Named> = Arc::new(Names(agents.clone()));
    let done = handlers(queries, parts.says, &named)
        .and(doing::handlers(parts, planning))
        .and(running::handlers(run))
        .and(pulling::handlers(pulls))
        .and(keeping::handlers(errands))
        .and(filing::handlers(issues))
        .and(reaching::handlers(integrations));
    let owed = registry::owed()?;
    let owed = owed.into_iter().flat_map(|area| area.tools).collect();
    let tools = Registry::new(Catalog::althar()?, done, &owed)?;
    // With no app, nothing drives this computer's apps, so no session is offered them.
    let tools = match has_app {
        true => tools,
        false => tools.without("computer"),
    };
    let host = Served {
        queries: queries.clone(),
        ledger: parts.ledger.clone(),
        errands: errands.clone(),
    };
    Ok(ToolServer::start(background, scope, tools, host).await?)
}
