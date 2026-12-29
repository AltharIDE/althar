//! The processes Althar's own agent starts, each recorded as it is about to, so a crash in between leaves a trace to
//! reconcile (`nativeProcesses`, packages/runtime/src/sessions/sessionConnections.ts).

use althar_agents::native::{Failed, NativeProcess, NativeProcesses};
use althar_kit::machine::groups::{StopReport, StopSignal};
use althar_record::{Ledger, WriteError, set};
use futures_util::future::BoxFuture;

use super::Core;
use super::keeping::{Keeper, Launching};

/// Records them for one session.
pub(super) struct Natives {
    ledger: Ledger,
    keeper: Keeper,
    project_id: String,
    session_id: String,
}

impl Natives {
    pub fn new(core: &Core, project_id: &str, session_id: &str) -> Self {
        Self {
            ledger: core.ledger.clone(),
            keeper: core.keeper.clone(),
            project_id: project_id.to_owned(),
            session_id: session_id.to_owned(),
        }
    }
}

fn unkept(error: WriteError) -> Failed {
    Failed::new(error.to_string())
}

impl NativeProcesses for Natives {
    fn starting(&self, command: &str) -> BoxFuture<'static, Result<String, Failed>> {
        let launching = Launching {
            purpose: "other",
            command: command.to_owned(),
            args: Vec::new(),
        };
        let (keeper, ledger) = (self.keeper.clone(), self.ledger.clone());
        let (project, session) = (self.project_id.clone(), self.session_id.clone());
        Box::pin(async move {
            let kept = ledger.write(None, move |writing| {
                keeper.launching(writing, &project, &session, launching)
            });
            kept.await.map_err(unkept)
        })
    }

    fn started(&self, id: &str, process: NativeProcess) -> BoxFuture<'static, Result<(), Failed>> {
        let (ledger, id) = (self.ledger.clone(), id.to_owned());
        Box::pin(async move {
            let kept = ledger.write(None, move |writing| {
                writing.change(
                    &id,
                    &set!("processes";
                        "pid" => i64::from(process.pid),
                        "process_group_id" => i64::from(process.pid),
                        "os_started_at" => process.os_started_at,
                        "environment_digest" => process.environment_digest,
                        "state" => "running".to_owned(),
                    ),
                )?;
                Ok::<_, WriteError>(())
            });
            kept.await.map_err(unkept)
        })
    }

    fn stopped(
        &self,
        id: &str,
        report: Option<StopReport>,
    ) -> BoxFuture<'static, Result<(), Failed>> {
        let (ledger, id) = (self.ledger.clone(), id.to_owned());
        Box::pin(async move {
            let state = match report {
                None => "unknown",
                Some(report) if report.survivors => "running",
                Some(report) if report.signal == StopSignal::None => "exited",
                Some(_) => "killed",
            };
            let survives = report.is_some_and(|report| report.survivors);
            let kept = ledger.write(None, move |writing| {
                let at = writing.timestamp()?;
                writing.change(
                    &id,
                    &set!("processes";
                        "state" => state.to_owned(),
                        "ended_at" => (!survives).then_some(at),
                        "signal" => report.map(|report| report.signal.as_str().to_owned()),
                    ),
                )?;
                Ok::<_, WriteError>(())
            });
            kept.await.map_err(unkept)
        })
    }
}
