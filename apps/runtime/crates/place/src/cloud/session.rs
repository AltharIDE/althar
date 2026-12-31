//! The session: signed in to by a code, renewed before it ends, and signed out of.

use std::time::Duration;

use althar_kit::clock::iso_of_millis;
use althar_kit::js::{date_parse, encode_uri_component};
use althar_wire::generated::{
    CloudSignInState, CloudSignInStateCode, CloudSignInStateDone, CloudSignInStateExpired,
    CloudSignInStateFailed, CloudSignInStateStarting, CloudSignInStateStopped,
};
use reqwest::Method;
use serde_json::json;

use super::asking::Answer;
use super::key::DeviceKey;
use super::said::{EndedWhy, Me, Session, Started, Tokens, read};
use super::{
    Call, CloudAccount, CloudRefusal, DEVICE_KEY, Done, ENDED, Flow, Held, Parts, SESSION, Why,
};
use crate::agents::accounts::signing_in::base_36;
use crate::secrets::SecretsUnavailable;

/// The grant a poll asks by, as RFC 8628 names it.
const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// How much longer a poll waits each time the cloud says it came too soon.
const SLOWER: Duration = Duration::from_secs(5);
/// An access token that ends within this, in milliseconds, is renewed before it is used.
const EARLY: i64 = 60_000;

/// Why a sign-in stopped, in a line for the window.
const UNREACHABLE: &str =
    "Althar couldn’t reach Althar Cloud. Check your connection, and try again.";
const UNKEPT: &str = "Althar couldn’t keep this sign-in securely. Try again.";
const LEFT: &str = "This sign-in was left.";
const OFF: &str = "Althar accounts aren’t available yet.";
const TAKEN: &str = "This computer was signed in to another Althar account before. Sign in again, and it signs in as new.";
const REVOKED: &str =
    "This computer was removed from your account. Sign in again, and it signs in as new.";

fn failed(message: &str) -> CloudSignInState {
    CloudSignInState::Failed(CloudSignInStateFailed {
        message: message.to_owned(),
        ..Default::default()
    })
}

fn expired() -> CloudSignInState {
    CloudSignInState::Expired(CloudSignInStateExpired::default())
}

/// Why a renewal the cloud refused ended the session: elsewhere, or ran out; none where it may yet be renewed.
fn ended_by(reason: Option<&str>) -> Option<EndedWhy> {
    match reason? {
        "session_ended" | "token_reused" | "unknown_token" => Some(EndedWhy::Elsewhere),
        "token_expired" | "bad_signature" => Some(EndedWhy::RanOut),
        _ => None,
    }
}

/// When what lasts this many seconds from `now` ends.
fn ends(now: i64, seconds: f64) -> i64 {
    now.saturating_add((seconds * 1000.0) as i64)
}

/// What came of a renewal, once what is kept was looked at again.
enum Renewed {
    Kept(Box<Session>),
    /// Another session is kept now, or none.
    Moved,
    Ended,
    Unreachable,
}

impl CloudAccount {
    /// Starts signing in, stopping one under way: its id, and how it stands.
    pub async fn start(&self) -> (String, CloudSignInState) {
        if !self.is_on() {
            let mut standing = self.standing();
            standing.made += 1;
            return (format!("cloud_off_{}", standing.made), failed(OFF));
        }
        self.stop_all().await;
        let starting = CloudSignInState::Starting(CloudSignInStateStarting::default());
        let flow_id = {
            let mut standing = self.standing();
            standing.made += 1;
            let now = u64::try_from(self.now()).unwrap_or(0);
            let flow_id = format!("cloud_{}_{}", base_36(now), standing.made);
            let flow = Flow {
                state: starting.clone(),
                work: None,
            };
            standing.flows.insert(flow_id.clone(), flow);
            flow_id
        };
        let (own, id) = (self.clone(), flow_id.clone());
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        let work = background.fork("CloudAccount.signIn", scope, async move {
            if own.sign_in(&id).await.is_err() {
                own.stand(&id, failed(UNKEPT));
            }
        });
        // Left already, it is stopped as it is let go of here.
        match self.standing().flows.get_mut(&flow_id) {
            Some(flow) => flow.work = Some(work),
            None => work.interrupt(),
        }
        (flow_id, starting)
    }

    /// How a sign-in stands.
    pub fn sign_in_stands(&self, flow_id: &str) -> CloudSignInState {
        if !self.is_on() {
            return failed(OFF);
        }
        let standing = self.standing();
        let flow = standing.flows.get(flow_id);
        flow.map_or_else(|| failed(LEFT), |flow| flow.state.clone())
    }

    /// Leaves a sign-in: over once nothing of it goes on.
    pub async fn cancel(&self, flow_id: &str) {
        let flow = self.standing().flows.remove(flow_id);
        if let Some(work) = flow.and_then(|flow| flow.work) {
            work.interrupt();
            work.join().await;
        }
    }

    pub(super) async fn stop_all(&self) {
        let under_way: Vec<String> = self.standing().flows.keys().cloned().collect();
        for flow_id in under_way {
            self.cancel(&flow_id).await;
        }
    }

    /// Moves a sign-in still under way on: nothing where it was left.
    fn stand(&self, flow_id: &str, state: CloudSignInState) {
        if let Some(flow) = self.standing().flows.get_mut(flow_id) {
            flow.state = state;
        }
    }

    /// This computer's device key: made once, its private half kept as a secret.
    async fn device_key(&self) -> Result<DeviceKey, SecretsUnavailable> {
        if let Some(key) = self.kept_key().await {
            return Ok(key);
        }
        // None yet, or one that can't be read: a new one, which the cloud meets as a new device.
        let made = DeviceKey::made().ok_or_else(|| SecretsUnavailable {
            reason: "No randomness to make a key with.".to_owned(),
            keyring: false,
            unreadable: false,
        })?;
        let secret = althar_web::Secret::new(made.1);
        self.0.parts.secrets.set(DEVICE_KEY, secret).await?;
        Ok(made.0)
    }

    /// Signs in by a code: asks for it, shows it, opens its page, then polls until the browser confirms it or it ends. It fails
    /// only where what is kept can't be.
    async fn sign_in(&self, flow_id: &str) -> Result<(), SecretsUnavailable> {
        let key = self.device_key().await?;
        let device = json!({ "publicKey": key.public(), "name": self.0.parts.device_name });
        let asked = Call::json(
            Method::POST,
            json!({ "client": "desktop", "device": device }),
        );
        let begun = self.ask("/device/code", asked, None).await;
        let Some(grant) = begun.ok().and_then(|body| read::<Started>(&body)) else {
            self.stand(flow_id, failed(UNREACHABLE));
            return Ok(());
        };
        let over = ends(self.now(), grant.expires_in);
        let code = CloudSignInStateCode {
            code: grant.user_code,
            page: grant.verification_uri,
            link: grant.verification_uri_complete.clone(),
            expires_at: iso_of_millis(over),
            ..Default::default()
        };
        self.stand(flow_id, CloudSignInState::Code(code));
        if let Some(open) = &self.0.parts.open_page {
            open(&grant.verification_uri_complete);
        }
        let mut wait =
            Duration::try_from_secs_f64(grant.interval.max(1.0)).unwrap_or(Duration::MAX);
        let tokens = loop {
            self.0.parts.background.clock().sleep(wait).await;
            if self.now() >= over {
                self.stand(flow_id, expired());
                return Ok(());
            }
            let polls = Call::json(
                Method::POST,
                json!({
                    "grantType": DEVICE_CODE_GRANT,
                    "deviceCode": grant.device_code,
                    "signature": key.polls(&grant.device_code),
                }),
            );
            let refused = match self.ask("/token", polls, None).await {
                Ok(body) => break read::<Tokens>(&body),
                Err(refused) => refused.reason,
            };
            // Unreached, or not yet: it asks again. Too soon: it waits longer. Anything else ends it.
            let state = match refused.as_deref() {
                None | Some("authorization_pending") => continue,
                Some("slow_down") => {
                    wait = wait.saturating_add(SLOWER);
                    continue;
                }
                Some("access_denied") => {
                    CloudSignInState::Stopped(CloudSignInStateStopped::default())
                }
                Some("expired_token") => expired(),
                // The key is another person's, or this computer was removed: the next sign-in makes a new one.
                Some("device_taken") => {
                    self.forget(DEVICE_KEY).await?;
                    failed(TAKEN)
                }
                Some("device_revoked") => {
                    self.forget(DEVICE_KEY).await?;
                    failed(REVOKED)
                }
                Some(_) => failed(UNREACHABLE),
            };
            self.stand(flow_id, state);
            return Ok(());
        };
        self.signed_in(flow_id, tokens).await
    }

    /// Keeps the session a code was confirmed for, and who it is.
    async fn signed_in(
        &self,
        flow_id: &str,
        tokens: Option<Tokens>,
    ) -> Result<(), SecretsUnavailable> {
        let Some(tokens) = tokens else {
            self.stand(flow_id, failed(UNREACHABLE));
            return Ok(());
        };
        let asked = self.ask("/me", Call::of(Method::GET), Some(&tokens.access_token));
        let Some(me) = asked.await.ok().and_then(|body| read::<Me>(&body)) else {
            self.stand(flow_id, failed(UNREACHABLE));
            return Ok(());
        };
        // Accounts turned off as the browser confirmed it: nothing is kept, and what was kept before stays.
        if !self.is_on() {
            self.stand(flow_id, failed(OFF));
            return Ok(());
        }
        let session = Session {
            access_token: tokens.access_token.clone(),
            refresh_token: tokens.refresh_token.clone(),
            expires_at: iso_of_millis(ends(self.now(), tokens.expires_in)),
            session_id: tokens.session,
            person: me.clone(),
        };
        // Signed in again over a session still kept (to prove it is them, say): the new one takes its place.
        let before = {
            let _one = self.0.keeping.lock().await;
            let was = self.kept().await;
            self.moved();
            self.keep(SESSION, &session).await?;
            self.forget(ENDED).await?;
            was
        };
        if let Some(before) = before.filter(|before| before.refresh_token != tokens.refresh_token) {
            // Reached or not, it is forgotten here.
            drop(match &before.session_id {
                None => {
                    let token = Some(before.access_token.as_str());
                    self.ask("/sign-out", Call::of(Method::POST), token).await
                }
                Some(id) => {
                    let path = format!("/me/sessions/{}", encode_uri_component(id));
                    let token = Some(tokens.access_token.as_str());
                    self.ask(&path, Call::of(Method::DELETE), token).await
                }
            });
        }
        self.fetch_picture(me.avatar.as_ref()).await;
        let done = CloudSignInStateDone {
            person: self.person_of(&me),
            ..Default::default()
        };
        self.stand(flow_id, CloudSignInState::Done(done));
        self.tell();
        Ok(())
    }

    /// Asks the cloud for a new pair of tokens for a session, by its refresh token signed with the device key.
    async fn renew(&self, session: &Session, key: &DeviceKey) -> Answer {
        let body = json!({
            "grantType": "refresh_token",
            "refreshToken": session.refresh_token,
            "signature": key.renews(&session.refresh_token),
        });
        self.ask("/token", Call::json(Method::POST, body), None)
            .await
    }

    /// The session kept now, for a call whose own session went while it was renewed: the same account's, or none.
    async fn kept_since(&self, was: &Session) -> Done<Held> {
        let _one = self.0.keeping.lock().await;
        let session = self.kept().await.ok_or(Why::SignedOut)?;
        if !was.person.is_same_as(&session.person) {
            return Err(Why::AnotherAccount.into());
        }
        let era = self.session();
        Ok(Held { session, era })
    }

    /// The session as kept, its access token good for a minute more: renewed where it isn't, or where the cloud turned down the
    /// token kept now (`force`). Held for a call (`on`), it is that call's session: where a sign-in has since kept another, the
    /// call goes on, on it, only for the same account, and otherwise nothing is renewed or ended on its behalf.
    ///
    /// It is work of the account's own, holding the renewal's turn until it settles: whoever asked may stop waiting, but a
    /// renewal already sent is kept, Althar quitting among it, as the cloud has taken the refresh token it used, which works only
    /// once.
    pub(super) async fn fresh(&self, force: bool, on: Option<Held>) -> Done<Held> {
        let own = self.clone();
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        let work = background.finish("CloudAccount.fresh", scope, async move {
            own.fresh_here(force, on).await
        });
        let done = work.join().await.done();
        done.unwrap_or(Err(Why::Unreachable.into()))
    }

    async fn fresh_here(&self, force: bool, on: Option<Held>) -> Done<Held> {
        let _turn = self.0.renewing.lock().await;
        let (session, current) = {
            let _one = self.0.keeping.lock().await;
            (self.kept().await, self.session())
        };
        let session = session.ok_or(Why::SignedOut)?;
        let replaced = on.as_ref().is_some_and(|on| on.era != current);
        if let Some(on) = &on
            && replaced
            && !on.session.person.is_same_as(&session.person)
        {
            return Err(Why::AnotherAccount.into());
        }
        let now = self.now();
        // Renewed where the cloud turned down the token kept now: not where another call turned down with it renewed it already,
        // or where a sign-in kept a new session since.
        let turned_down = force
            && on
                .as_ref()
                .is_none_or(|on| !replaced && on.session.access_token == session.access_token);
        let lasts = date_parse(&session.expires_at).is_some_and(|ends| ends - now > EARLY);
        if !turned_down && lasts {
            let era = current;
            return Ok(Held { session, era });
        }
        // Althar stopping before the refresh token is spent: it is left for the next launch.
        if self.0.parts.scope.is_closed() {
            return Err(Why::Unreachable.into());
        }
        let Some(key) = self.kept_key().await else {
            let _one = self.0.keeping.lock().await;
            if self.session() == current {
                self.end_here(EndedWhy::RanOut, session.person).await;
            }
            return Err(Why::SignedOut.into());
        };
        let answer = self.renew(&session, &key).await;
        let why = match &answer {
            Ok(_) => None,
            Err(refused) => ended_by(refused.reason.as_deref()),
        };
        let tokens = answer.ok().and_then(|body| read::<Tokens>(&body));
        let renewed = tokens.map(|tokens| Session {
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at: iso_of_millis(ends(now, tokens.expires_in)),
            session_id: tokens.session.or_else(|| session.session_id.clone()),
            person: session.person.clone(),
        });
        let new_token = renewed.as_ref().map(|renewed| renewed.access_token.clone());
        let outcome = {
            let _one = self.0.keeping.lock().await;
            match (why, renewed) {
                _ if self.session() != current => Renewed::Moved,
                (Some(why), _) => {
                    self.end_here(why, session.person.clone()).await;
                    Renewed::Ended
                }
                (None, None) => Renewed::Unreachable,
                // Kept even where accounts were turned off as the cloud answered: it took the old refresh token, which works once,
                // so this is the session from now on, for when they are on again.
                (None, Some(renewed)) => {
                    let kept = self.keep(SESSION, &renewed).await;
                    kept.map_err(|_| CloudRefusal::from(Why::Refused))?;
                    Renewed::Kept(Box::new(renewed))
                }
            }
        };
        match outcome {
            Renewed::Kept(session) => Ok(Held {
                session: *session,
                era: current,
            }),
            Renewed::Ended => Err(Why::SignedOut.into()),
            Renewed::Unreachable => Err(Why::Unreachable.into()),
            Renewed::Moved => {
                let kept = self.kept_since(&session).await;
                // Signed out while it was renewed: the session the cloud just renewed is ended there too, with its new token.
                if let (Err(refusal), Some(token)) = (&kept, new_token)
                    && refusal.why == Why::SignedOut
                {
                    self.behind(async move |own| {
                        drop(
                            own.ask("/sign-out", Call::of(Method::POST), Some(&token))
                                .await,
                        );
                    });
                }
                kept
            }
        }
    }

    /// Ends a session at the cloud behind what the person asked.
    fn behind<F: Future<Output = ()> + Send>(&self, work: impl FnOnce(Self) -> F + Send + 'static) {
        let own = self.clone();
        let Parts {
            background, scope, ..
        } = &self.0.parts;
        background.fork(
            "CloudAccount.signOut",
            scope,
            async move { work(own).await },
        );
    }

    /// Signs this computer out: forgotten here first, reached or not, then ended at the cloud behind it. While accounts are off
    /// it forgets nothing: the session kept from before is there when they are on again.
    pub async fn sign_out(&self) {
        if !self.is_on() {
            return;
        }
        let was = {
            let _one = self.0.keeping.lock().await;
            let session = self.kept().await;
            self.moved();
            if self.forget(SESSION).await.is_ok() {
                drop(self.forget(ENDED).await);
            }
            session
        };
        self.tell();
        if let Some(was) = was {
            self.behind(async move |own| own.end_at_cloud(was).await);
        }
    }

    /// Ends a session this computer has forgotten at the cloud, where it can be reached: renewed first where its token ended,
    /// after any renewal under way, whose refresh token would otherwise be used twice.
    async fn end_at_cloud(&self, session: Session) {
        let mut token = session.access_token.clone();
        if date_parse(&session.expires_at).is_some_and(|ends| ends - self.now() <= EARLY) {
            let Some(key) = self.kept_key().await else {
                return;
            };
            let answer = {
                let _turn = self.0.renewing.lock().await;
                self.renew(&session, &key).await
            };
            // Ended there already, by a renewal under way as it was forgotten, or unreached: forgotten here is what was asked.
            let Some(tokens) = answer.ok().and_then(|body| read::<Tokens>(&body)) else {
                return;
            };
            token = tokens.access_token;
        }
        drop(
            self.ask("/sign-out", Call::of(Method::POST), Some(&token))
                .await,
        );
    }

    /// Ends the session a call was turned down on, where it is still the one kept.
    pub(super) async fn ended_elsewhere(&self, held: &Held) {
        let _one = self.0.keeping.lock().await;
        if let Some(session) = self.kept().await
            && self.session() == held.era
        {
            self.end_here(EndedWhy::Elsewhere, session.person).await;
        }
    }
}
