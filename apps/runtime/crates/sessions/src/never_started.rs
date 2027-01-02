//! Ends a session whose start failed and couldn't write that it did, as with the disk full (packages/runtime/src/sessions/
//! neverStarted.ts): it would read as starting, and the thread as waiting on it, until Althar is opened again. Written by
//! work of its own, as there may be no room for a while, and the start's caller is told now. Nothing is left to do where the
//! start said it itself.

use std::sync::Arc;

use althar_domain::{AggregateType, ProviderSessionState};
use althar_kit::background::{Background, Scope, Work};
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_place::policy::permissions::move_session;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::reserve::{OutOfRoom, Reserve, full_words};
use althar_rt_store::{ActError, content};

use crate::sessions::keeping::process_unknown;

/// A session a start made, which hasn't taken its thread, and what it was asked to start on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unstarted {
    pub project_id: String,
    pub thread_id: String,
    pub session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// The session that has a thread now, if one does.
pub type Holds = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What says of a start that it failed.
#[derive(Clone)]
pub struct NeverStarted {
    pub background: Background,
    pub scope: Arc<Scope>,
    pub ledger: Ledger,
    pub reserve: Reserve,
    /// Who writes it: Althar itself.
    pub system_id: String,
    pub holds: Holds,
}

impl NeverStarted {
    /// Records that a start failed, as `why` says, once there is room to.
    pub fn record<E: OutOfRoom + std::fmt::Display>(
        &self,
        unstarted: Unstarted,
        why: &E,
    ) -> Work<()> {
        let (reason, full) = (why.to_string(), why.out_of_room());
        let this = self.clone();
        let unstarted = Arc::new(unstarted);
        let work = async move {
            let written = this.reserve.kept(|| {
                let (this, unstarted, reason) =
                    (this.clone(), Arc::clone(&unstarted), reason.clone());
                async move {
                    let ledger = this.ledger.clone();
                    ledger
                        .write(None, move |writing| {
                            this.end(writing, &unstarted, reason, full)
                        })
                        .await
                }
            });
            if let Err(error) = written.await {
                tracing::warn!(%error, "Could not record a start that failed");
            }
        };
        self.background
            .fork("Sessions.neverStarted", &self.scope, work)
    }

    fn end(
        &self,
        writing: &Writing<'_>,
        unstarted: &Unstarted,
        reason: String,
        full: bool,
    ) -> Result<(), ActError> {
        let session_id = &unstarted.session_id;
        let state: Option<String> = writing.read(|connection| {
            first(
                connection,
                "SELECT state FROM provider_sessions WHERE id = ?1",
                [session_id],
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        if (self.holds)(&unstarted.thread_id).as_ref() == Some(session_id) {
            return Ok(());
        }
        // Nor what it was to run as, where that never ran as far as anyone knows. One known to run stays so: its connection
        // stops it as it is let go of, and the next launch looks for it.
        let unknown: Vec<String> = writing.read(|connection| {
            let launching =
                "SELECT id FROM processes WHERE provider_session_id = ?1 AND state = 'launching'";
            Ok::<_, ActError>(rows(connection, launching, [session_id], |row| row.get(0))?)
        })?;
        for process in &unknown {
            process_unknown(writing, process)?;
        }
        let (to, kind) = match state.as_deref() {
            Some("starting") => (ProviderSessionState::Failed, "provider_session.failed"),
            Some("active") => (ProviderSessionState::Lost, "provider_session.lost"),
            _ => return Ok(()),
        };
        let ended = set!("provider_sessions"; "ended_at" => writing.timestamp()?);
        let revision = move_session(writing, session_id, to, ended, "a start that failed")?;
        writing.record(&Fact {
            project_id: Some(&unstarted.project_id),
            aggregate_type: AggregateType::ProviderSession,
            aggregate_id: session_id,
            revision,
            kind,
            payload: fields! { "reason" => reason },
            actor_id: &self.system_id,
            command_id: None,
        })?;
        let at = At {
            project_id: unstarted.project_id.clone(),
            thread_id: unstarted.thread_id.clone(),
            session_id: Some(session_id.clone()),
            delivery_id: None,
        };
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "error",
            "title" => format!("{} couldn't start.", unstarted.agent_name),
            "description" if full.then_some(full_words::START),
            "startFailed" => fields! {
                "agentId" => unstarted.agent_id.clone(),
                "model" => unstarted.model.clone(),
                "effort" => unstarted.effort.clone(),
            },
        };
        add_item(writing, &at, &content)?;
        Ok(())
    }
}
