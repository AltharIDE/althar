//! The sessions, as what watches for stalls has them ([`crate::stalls`]): told something of Althar's own, stopped, and
//! started afresh in their own place.

use althar_record::json::sha256_hex;
use althar_record::{Envelope, fields};
use althar_rt_store::live::TurnStopper;
use futures_util::future::BoxFuture;

use super::Sessions;
use super::sending::Message;
use super::starting::Asked;
use super::switching::{HandedOn, Switch};
use crate::lead_choice::LeadChoice;
use crate::stalls::StalledSessions;

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl StalledSessions for Sessions {
    fn pid(&self, thread_id: &str) -> Option<u32> {
        let running = self.0.on(thread_id)?;
        running.process.as_ref().map(|process| process.pid)
    }

    fn name_of(&self, agent_id: &str) -> String {
        let agent = self.0.agents.agent(agent_id);
        agent.map_or_else(|_| agent_id.to_owned(), |agent| agent.name.clone())
    }

    fn tell<'a>(&'a self, thread_id: &'a str, words: String) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let instance = &self.0.instance;
            // Once for the turn it is about.
            let about = self.0.on(thread_id).map(|running| {
                let now = running.now();
                let turn = now.turn.as_ref().map(|turn| turn.id.clone());
                turn.unwrap_or_else(|| running.session_id.clone())
            });
            let once = format!("stalled\0{}\0{words}", about.unwrap_or_default());
            let envelope = Envelope {
                command_id: format!("cmd_{}", &sha256_hex(&once)[..32]),
                command_type: "thread.send",
                actor_id: instance.system_id.clone(),
                on_behalf_of: None,
                device_id: instance.device_id.clone(),
                aggregate_id: None,
                payload: fields! { "threadId" => thread_id, "stalled" => true },
            };
            let message = Message {
                quiet: true,
                ..Message::of(envelope, thread_id, &words)
            };
            self.send(message).await.map(drop).map_err(said)
        })
    }

    fn interrupt<'a>(
        &'a self,
        thread_id: &'a str,
        by: TurnStopper,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            // A turn over by itself meanwhile leaves none to stop, and the next is no stall.
            let running = self.0.on(thread_id);
            if running.is_some_and(|running| running.now().turn.is_none()) {
                return Ok(());
            }
            (self.0.interrupt(thread_id, Some(by), false).await).map_err(said)
        })
    }

    fn stop<'a>(
        &'a self,
        thread_id: &'a str,
        by: TurnStopper,
    ) -> BoxFuture<'a, Result<(), String>> {
        let stopping = Sessions::stop_agent(self, thread_id, Some(by));
        Box::pin(async move { stopping.await.map_err(said) })
    }

    fn start_afresh<'a>(
        &'a self,
        thread_id: &'a str,
        lead: LeadChoice,
        words: String,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            // Stopped, or handed on, as it was found quiet: there is nothing of it to start afresh.
            let Some(running) = self.0.on(thread_id) else {
                return Ok(());
            };
            let started = self.switch_agent(Switch {
                asked: Asked {
                    thread_id: thread_id.to_owned(),
                    agent_id: lead.agent_id,
                    model: lead.model,
                    effort: lead.effort,
                    account_id: None,
                },
                only_from: Some(running.session_id.clone()),
                said: Some(words),
                about: Some(HandedOn::Stall { attempt_id: None }),
                ..Switch::default()
            });
            match started.await {
                Ok(_) => Ok(()),
                Err(error) if error.is_stopped() => Ok(()),
                Err(error) => Err(said(error)),
            }
        })
    }
}
