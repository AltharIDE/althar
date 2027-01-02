//! A command as its handler has it: what it takes, who asks and by which id, and the one transaction most of them are.

use std::sync::Arc;

use althar_protocol::Caller;
use althar_record::json::Json;
use althar_record::{Cause, Envelope, Writing};
use althar_rt_sessions::sessions::sending::Sender;
use althar_rt_store::decided_from::Sender as DecisionSender;
use althar_rt_store::{ActError, Instance};
use althar_wire::server::{Answered, Failure};

use crate::Services;
use crate::commands::cause;
use crate::errors::act_failed;
use crate::{sending, sessions};

/// A command admitted, for its handler.
pub struct Commanded<P> {
    pub services: Arc<Services>,
    pub caller: Arc<Caller>,
    /// Its id, the client's own.
    pub command_id: String,
    pub payload: P,
}

impl<P> Commanded<P> {
    /// Which workspace it is made in.
    pub fn instance(&self) -> &Instance {
        &self.services.queries.reading.instance
    }

    /// What its own writes are caused by, where its handler is more than the one write [`act`] makes.
    pub fn cause(&self) -> Cause {
        cause(&self.caller.identity, &self.command_id)
    }

    /// Whose words it is, as a message keeps it: its connection's, or, for a call a phone approved, that phone's, with its
    /// approver and its challenge (ADR-119).
    pub fn sender(&self) -> Sender {
        let caller = &self.caller;
        match caller.approval.get() {
            Some(approval) => Sender::PairedDevice {
                device_id: caller.identity.device_id.clone(),
                approver_id: Some(approval.approver_id.clone()),
                challenge_id: Some(approval.challenge_id.clone()),
            },
            None => sending::sender(&caller.identity),
        }
    }

    /// Where its answer comes from, as a decision keeps it: its connection, or the phone that approved it.
    pub fn answers_from(&self) -> DecisionSender {
        match self.caller.approval.get() {
            Some(_) => DecisionSender::PairedDevice,
            None if self.caller.command_line => DecisionSender::CommandLine,
            None => sessions::sender(&self.caller.identity.role),
        }
    }

    /// How it says it wasn't done.
    pub fn failed(&self) -> impl Fn(ActError) -> Failure + use<P> {
        act_failed(self.caller.rules.tag)
    }

    /// The person's command it is in the record, by the window's own id, so a retry gets the first one's receipt
    /// (`envelope`, packages/runtime/src/store/records/envelope.ts).
    pub fn envelope(&self, command_type: &'static str, payload: Json) -> Envelope {
        Envelope {
            command_id: self.command_id.clone(),
            command_type,
            actor_id: self.caller.identity.actor_id.clone(),
            on_behalf_of: None,
            device_id: self.caller.identity.device_id.clone(),
            aggregate_id: None,
            payload,
        }
    }
}

/// Does a command that is one write: what it changes names who asked and the command, and nothing of it stays where it is
/// refused.
pub async fn act<P: Send + 'static, T: Send + 'static>(
    asked: Commanded<P>,
    write: impl FnOnce(&Writing<'_>, &Commanded<P>) -> Result<T, ActError> + Send + 'static,
) -> Answered<T> {
    let ledger = asked.services.ledger.clone();
    let (cause, failed) = (asked.cause(), asked.failed());
    ledger
        .write(Some(cause), move |writing| write(writing, &asked))
        .await
        .map_err(failed)
}
