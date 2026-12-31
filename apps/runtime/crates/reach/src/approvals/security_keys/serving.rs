//! What the listener answers of them (`listenNetworkApi`'s approvals and `networkPermissionApprovals`): a paired device asks
//! for a decision to be confirmed or a key to be registered, and hears how a decision came out; the page, and the page alone,
//! is shown what it is and gives the proof.

use std::sync::Arc;

use althar_kit::clock::SharedClock;
use althar_wire::generated::ClientIdentity;
use hyper::header::ORIGIN;
use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use super::{Action, Answers, Credential, Outcome, SecurityKeys, State, code_of, page};
use crate::door::{Answer, Asked, Turned, authenticate, reply};
use crate::identities::ClientIdentities;

/// What a listener confirms decisions with: the keys installed for its workspace's devices, and where the decisions go.
#[derive(Clone)]
pub struct ConfirmedBy {
    pub credentials: Vec<Credential>,
    pub answers: Arc<dyn Answers>,
}

/// The decisions confirmed at one listener.
pub(crate) struct Confirming {
    pub keys: SecurityKeys,
    pub answers: Arc<dyn Answers>,
    pub identities: ClientIdentities,
    pub clock: SharedClock,
    /// The listener's own address, whole.
    pub origin: String,
}

/// A request that may be for them.
pub(crate) enum Served {
    Answered(Result<Answer, Turned>),
    /// Another part of the listener's.
    Not(Asked),
}

impl Confirming {
    /// Answers a request that asks for a page of theirs.
    pub fn page(&self, asked: &Asked) -> Option<Result<Answer, Turned>> {
        let enrolling = if asked.is(&Method::GET, "/approve-permission") {
            false
        } else if asked.is(&Method::GET, "/enroll-approval-key") {
            true
        } else {
            return None;
        };
        Some(page::served(enrolling).ok_or(Turned::Away))
    }

    /// Answers a request of theirs that sends JSON.
    pub async fn answer(&self, asked: Asked) -> Served {
        let posts = |path: &str| asked.is(&Method::POST, path);
        if posts("/v1/permission-approvals") {
            return Served::Answered(self.begin(asked).await);
        }
        if posts("/v1/approval-keys") {
            return Served::Answered(self.enroll(&asked).await);
        }
        if posts("/v1/permission-approvals/result") {
            return Served::Answered(self.given(asked, Asks::Result).await);
        }
        let own = asked.head.headers.get(ORIGIN);
        if own.is_none_or(|origin| origin.as_bytes() != self.origin.as_bytes()) {
            return Served::Not(asked);
        }
        let asks = if posts("/v1/approval-keys/view") {
            Asks::Offer
        } else if posts("/v1/approval-keys/export") {
            Asks::Export
        } else if posts("/v1/permission-approvals/view") {
            Asks::View
        } else if posts("/v1/permission-approvals/answer") {
            Asks::Answer
        } else {
            return Served::Not(asked);
        };
        Served::Answered(self.given(asked, asks).await)
    }

    /// Holds a decision a device asks to have confirmed: where its page is.
    async fn begin(&self, asked: Asked) -> Result<Answer, Turned> {
        let identity = authenticate(&self.identities, &asked.head.headers).await?;
        let given = asked.body().await?;
        let path = async {
            self.elsewhere(&identity).await?;
            let action = Action::read(&given)?;
            let shown = self.answers.shown(&identity, &action).await?;
            let now = self.clock.now_millis();
            let code = self.keys.asks(&identity, action, shown, now)?;
            Some(format!("/approve-permission#{code}"))
        };
        said(path.await.map(|path| json!({ "path": path })))
    }

    /// Offers to register a key for a device: where its page is.
    async fn enroll(&self, asked: &Asked) -> Result<Answer, Turned> {
        let identity = authenticate(&self.identities, &asked.head.headers).await?;
        let path = async {
            self.elsewhere(&identity).await?;
            let device = self.identities.lookup(&identity.device_id).await.ok()??;
            let now = self.clock.now_millis();
            let code = self.keys.registers(&identity, &device.name, now)?;
            Some(format!("/enroll-approval-key#{code}"))
        };
        said(path.await.map(|path| json!({ "path": path })))
    }

    /// Answers what is asked by a code.
    async fn given(&self, asked: Asked, asks: Asks) -> Result<Answer, Turned> {
        let given = asked.body().await?;
        let now = self.clock.now_millis();
        said(self.by_code(&given, asks, now).await)
    }

    async fn by_code(&self, given: &Value, asks: Asks, now: i64) -> Option<Value> {
        let code = code_of(given)?;
        match asks {
            Asks::Offer => {
                let (identity, options) = self.keys.offered(code, now)?;
                self.still(&identity).await?;
                Some(json!({ "publicKey": options }))
            }
            Asks::Export => {
                let (identity, manifest) = self.keys.finished(code, given.get("proof")?, now)?;
                self.still(&identity).await?;
                Some(manifest)
            }
            Asks::View => {
                let (identity, view) = self.keys.viewed(code, now)?;
                self.still(&identity).await?;
                Some(view)
            }
            Asks::Answer => {
                let (identity, action, expires_at) =
                    self.keys.proved(code, given.get("proof")?, now)?;
                let answered = self.answers.answer(identity, action, expires_at).await;
                answered.then(|| json!({ "accepted": true }))
            }
            Asks::Result => {
                let one = self.keys.waiting(code, now)?;
                self.still(&one.identity).await?;
                let outcome = match one.state {
                    State::Open => Outcome::Pending,
                    State::Refused => Outcome::Refused,
                    State::Confirmed => self.answers.outcome(&one.identity, &one.action).await?,
                };
                Some(json!({ "state": outcome.as_str() }))
            }
        }
    }

    /// Whether a device is still let in.
    async fn still(&self, identity: &ClientIdentity) -> Option<()> {
        self.identities.check(identity).await.ok()
    }

    /// Whether a device is let in, and another than the one this runs on.
    async fn elsewhere(&self, identity: &ClientIdentity) -> Option<()> {
        if identity.device_id == self.identities.instance().device_id {
            return None;
        }
        self.still(identity).await
    }
}

/// What a code is sent for.
#[derive(Clone, Copy)]
enum Asks {
    Offer,
    Export,
    View,
    Answer,
    Result,
}

fn said(answer: Option<Value>) -> Result<Answer, Turned> {
    let answer = answer.ok_or(Turned::Away)?;
    Ok(reply(StatusCode::OK, &answer))
}
