//! Any call a screen makes on its workspace beside the store's own: a query it reads (through [`crate::Reads`]), or a
//! command it sends (through a press, [`crate::Presses`] or `Workspace::press`). As the renderer's `client`, every call in
//! the contract is a method of it: `calls.call::<calls::GetSettings>(NoPayload)`, or the generated method on the client
//! open (`client.get_settings(..)`), which this reaches.
//!
//! The real calls go through the workspace's connection open ([`Connected`]), whose client reads each answer on the
//! connection's own thread, never the window's: a call made while none is open fails as one that never left. A test's
//! answer what it was given (`testing::FakeCalls`), by each call's name, its payload and answer as JSON.

use std::rc::Rc;
use std::sync::Arc;

use althar_contract::{
    AnswerPayload, ApiError, Call, Client, ClientRole, ConnectionInfo, Lane, ThreadGoalSetBy, calls,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::Value;

use crate::connected::{Answers, Connected};
use crate::errors::Failed;

/// Where a workspace's calls go.
pub trait CallPort {
    /// The client of the connection open, where the calls go to a real workspace: a call goes through it, read as its
    /// answer's type on the connection's thread.
    fn client(&self) -> Option<Client>;
    /// A call by its name, given and answered as JSON: what a fake answers by. The real port is asked this only where
    /// no client is open, and refuses it as never sent.
    fn request(
        &self,
        tag: &'static str,
        payload: Value,
        lane: Lane,
    ) -> BoxedLocal<Result<Value, Failed>>;
    /// How a permission is answered there, where not by its call.
    fn answers(&self) -> Option<Answers> {
        None
    }
    /// A call's failure, as its client gave it.
    fn failed(&self, error: Box<ApiError>) -> Failed {
        Failed::of(error)
    }
    /// What the workspace said it has and this connection may call; none for this computer's own runtime.
    fn info(&self) -> Option<Arc<ConnectionInfo>> {
        None
    }
}

/// A workspace's calls, shared by every screen on it: cheap to clone.
#[derive(Clone)]
pub struct Calls {
    port: Rc<dyn CallPort>,
}

impl Calls {
    pub fn new(port: impl CallPort + 'static) -> Calls {
        Calls {
            port: Rc::new(port),
        }
    }

    /// The calls of a workspace's connection, whichever is open as each is made.
    pub fn connected(connected: Connected) -> Calls {
        Calls::new(ThroughConnection(connected))
    }

    /// Makes a call, in the lane a screen waits on. It goes as what this gives is first polled, never before: a press's
    /// call is made before the press, and must go only after what the press shows (`Presses`).
    pub fn call<C: Call>(&self, payload: C::Payload) -> BoxedLocal<Result<C::Success, Failed>> {
        self.call_in::<C>(payload, Lane::Immediate)
    }

    /// Makes a read nobody waits on, behind everything else the workspace has (the renderer's `client.behind`), where
    /// its rules let it go there: what the feed reads again off screen, and what a kept screen reads while hidden.
    pub fn behind<C: Call>(&self, payload: C::Payload) -> BoxedLocal<Result<C::Success, Failed>> {
        self.call_in::<C>(payload, Lane::Background)
    }

    pub fn call_in<C: Call>(
        &self,
        payload: C::Payload,
        lane: Lane,
    ) -> BoxedLocal<Result<C::Success, Failed>> {
        if C::RULES.tag == calls::Answer::RULES.tag
            && let Some(answers) = self.port.answers()
        {
            return answered::<C>(&answers, payload);
        }
        if let Some(client) = self.port.client() {
            let port = self.port.clone();
            return async move {
                let done = client.call_in::<C>(payload, lane).await;
                done.map_err(|error| port.failed(error))
            }
            .boxed_local();
        }
        let payload = match serde_json::to_value(payload) {
            Ok(payload) => payload,
            Err(error) => {
                let failed = Failed::unsent(ApiError::request_failed(error.to_string()));
                return async move { Err(failed) }.boxed_local();
            }
        };
        let lane = if C::RULES.lane == Lane::Background {
            lane
        } else {
            Lane::Immediate
        };
        let port = self.port.clone();
        async move {
            let value = port.request(C::RULES.tag, payload, lane).await?;
            serde_json::from_value::<C::Success>(value).map_err(|error| {
                Failed::of(ApiError::request_failed(format!(
                    "{}'s answer didn't read: {error}",
                    C::RULES.tag
                )))
            })
        }
        .boxed_local()
    }

    /// The client of the connection open, for what only it does (a stream).
    pub fn client(&self) -> Option<Client> {
        self.port.client()
    }

    /// Whether this window may ask the workspace `tag` ([`can_call`]). A screen leaves out what it can't do there rather
    /// than show it failing.
    pub fn can_call(&self, tag: &str) -> bool {
        can_call(self.port.info().as_deref(), tag)
    }

    /// Whether a permission can be answered from this window: by its call, or, on a workspace paired over HTTPS, once the
    /// person confirms it with their security key.
    pub fn can_answer(&self) -> bool {
        self.can_call("Answer") || self.port.answers().is_some()
    }

    /// Whether this window sets goals there ([`sets_goals`]).
    pub fn sets_goals(&self) -> bool {
        self.client().is_none_or(|client| sets_goals(client.info()))
    }

    /// Who a goal this window sets there is set by ([`goal_set_by`]).
    pub fn goal_set_by(&self) -> ThreadGoalSetBy {
        self.client()
            .map_or(ThreadGoalSetBy::Person, |client| goal_set_by(client.info()))
    }
}

/// Whether a window may make `tag` (the renderer's `canCall`): any on this computer's own runtime (`info` none); on another
/// computer's workspace, one it has and lists for this connection. One from before it listed allows none.
pub fn can_call(info: Option<&ConnectionInfo>, tag: &str) -> bool {
    info.is_none_or(|info| {
        let names = |calls: &Vec<String>| calls.iter().any(|call| call == tag);
        info.has.as_ref().is_none_or(names) && info.calls.as_ref().is_some_and(names)
    })
}

/// Whether a window sets goals, as `/goal` and the goal's controls offer to (the renderer's `setsGoals`): any, on this
/// computer's own runtime (`info` none); on another computer's workspace, only where it has the call and lists it for this
/// connection. Every release before goals came to a socket lists it for one and refuses it, and none of them says what it
/// `has`.
pub fn sets_goals(info: Option<&ConnectionInfo>) -> bool {
    info.is_none_or(|info| {
        let named = |calls: &Option<Vec<String>>| {
            (calls.as_ref()).map(|calls| calls.iter().any(|call| call == "SetThreadGoal"))
        };
        let has = named(&info.has);
        named(&info.calls) == Some(true) && has.unwrap_or(info.identity.role != ClientRole::Socket)
    })
}

/// Who a goal is set by once a window sets or changes it, as its home keeps it (the renderer's `goalsSetBy`): the person, on
/// this computer's own runtime and on a workspace that took the window as its owner; another connection, through a
/// workspace's socket.
pub fn goal_set_by(info: Option<&ConnectionInfo>) -> ThreadGoalSetBy {
    match info {
        Some(info) if info.identity.role == ClientRole::Socket => {
            ThreadGoalSetBy::AnotherConnection
        }
        _ => ThreadGoalSetBy::Person,
    }
}

/// A permission's answer, given another way than its call.
fn answered<C: Call>(
    answers: &Answers,
    payload: C::Payload,
) -> BoxedLocal<Result<C::Success, Failed>> {
    let unread =
        |error: serde_json::Error| Failed::unsent(ApiError::request_failed(error.to_string()));
    let answer = (serde_json::to_value(payload))
        .and_then(serde_json::from_value::<AnswerPayload>)
        .map_err(unread);
    let answering = answer.map(|answer| answers(&answer));
    async move {
        answering?.await?;
        serde_json::from_value(Value::Null).map_err(unread)
    }
    .boxed_local()
}

/// The calls of a workspace's connection.
struct ThroughConnection(Connected);

impl CallPort for ThroughConnection {
    fn client(&self) -> Option<Client> {
        self.0.client()
    }

    fn failed(&self, error: Box<ApiError>) -> Failed {
        self.0.failed(error)
    }
    fn answers(&self) -> Option<Answers> {
        self.0.answers()
    }

    fn info(&self) -> Option<Arc<ConnectionInfo>> {
        self.0.info()
    }

    fn request(&self, _: &'static str, _: Value, _: Lane) -> BoxedLocal<Result<Value, Failed>> {
        async { Err(Failed::not_sent()) }.boxed_local()
    }
}
