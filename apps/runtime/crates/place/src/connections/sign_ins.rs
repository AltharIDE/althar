//! Signing in on a service's own page: a code the person types there, or a page they approve. Each is followed in the
//! background to its end, by an id its window asks after; one that ended is kept a while for that window to read, then let
//! go. A window closed meanwhile never cancels it.

use std::time::Duration;

use althar_connectors::checks::access::SignedInBy;
use althar_connectors::credentials::sign_in::{Pkce, SignIn, TokenSet, authorize_url};
use althar_connectors::errors::{Ended, SignInEnded};
use althar_connectors::model::Product;
use althar_connectors::products::{Browser, address_of};
use althar_domain::kinds;
use althar_kit::background::{Loop, Work};
use althar_rt_store::ReadError;

use super::kept::Kept;
use super::loopback::Listening;
use super::rows::Row;
use super::saving::New;
use super::{By, ConnectionError, Connections, WouldLoseReach, held};

/// A browser sign-in waits this long for the person.
const BROWSER_WAIT: Duration = Duration::from_secs(10 * 60);

/// How long a sign-in that ended is kept for its window to read.
const FLOW_KEPT: Duration = Duration::from_secs(10 * 60);

/// Where to sign in; with a connection, to sign it in again.
#[derive(Clone, Debug)]
pub struct SignInAt {
    /// The product.
    pub product: Product,
    /// The instance's address; none for the hosted service.
    pub web_url: Option<String>,
    /// The connection to sign in again.
    pub connection_id: Option<String>,
}

/// A sign-in begun, by the id it is asked after with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    /// Its id.
    pub flow_id: String,
    /// What the person does next.
    pub start: SignInStart,
}

/// What the person does next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInStart {
    /// Types a code on the service's page.
    Device {
        /// The code.
        user_code: String,
        /// The page.
        verification_uri: String,
        /// When the code runs out.
        expires_at: String,
    },
    /// Approves on the service's page.
    Browser {
        /// The page.
        url: String,
    },
}

/// Why a sign-in ended without a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyEnded {
    /// The person declined.
    Denied,
    /// The code ran out.
    Expired,
    /// Anything else.
    Failed,
}

/// How a sign-in goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInState {
    /// It waits for the person.
    Waiting,
    /// It made, or renewed, a connection.
    Done {
        /// The connection.
        connection_id: String,
    },
    /// It ended without one.
    Ended {
        /// Why.
        reason: WhyEnded,
        /// It in words.
        message: String,
        /// Where Althar's app is installed, where that is what the sign-in lacked.
        install: Option<String>,
    },
}

/// A sign-in followed.
pub(super) struct Flow {
    state: SignInState,
    work: Option<Work<()>>,
    ended_at: Option<i64>,
}

/// How a sign-in that failed ended.
fn ended(error: &ConnectionError) -> SignInState {
    let (reason, message, install) = match error {
        ConnectionError::WouldLoseReach(WouldLoseReach { message, install }) => {
            (WhyEnded::Failed, message.clone(), install.clone())
        }
        ConnectionError::Ended(SignInEnded { reason, .. }) => match reason {
            Ended::Denied => (WhyEnded::Denied, "Sign-in was declined.".to_owned(), None),
            Ended::Expired => (WhyEnded::Expired, "The code expired.".to_owned(), None),
        },
        ConnectionError::Failed(failed) => (WhyEnded::Failed, failed.message.clone(), None),
        ConnectionError::OtherAccount(other) => {
            let said = format!("That signed in as {}, not {}.", other.login, other.expected);
            (WhyEnded::Failed, said, None)
        }
        _ => (WhyEnded::Failed, "Sign-in didn’t finish.".to_owned(), None),
    };
    SignInState::Ended {
        reason,
        message,
        install,
    }
}

/// What a sign-in, once the person has done their part, is kept as.
struct Signing {
    sign_in: SignIn,
    web_url: String,
    again: Option<Row>,
    actor_id: String,
}

impl Signing {
    async fn kept(
        self,
        connections: &Connections,
        auth: SignedInBy,
        token: TokenSet,
    ) -> Result<String, ConnectionError> {
        let new = New {
            product: self.sign_in.product,
            web_url: self.web_url,
            auth,
            cli: None,
            secret: Kept::OAuth(token),
            same_as: self.again.as_ref().map(Row::same_as),
            still: None,
        };
        let by = By {
            actor_id: self.actor_id,
            cause: None,
        };
        Ok(connections.save(new, by).await?.id)
    }
}

impl Connections {
    /// Follows a sign-in to its end in the background, recording how it went.
    fn follow(
        &self,
        flow_id: &str,
        signing: impl Future<Output = Result<String, ConnectionError>> + Send + 'static,
    ) {
        self.sweep_flows();
        let flow = Flow {
            state: SignInState::Waiting,
            work: None,
            ended_at: None,
        };
        held(&self.0.flows).insert(flow_id.to_owned(), flow);
        let (this, id) = (self.clone(), flow_id.to_owned());
        // It waits for the person rather than working, so nothing that waits for the runtime to settle waits for it.
        let following = move |_: Loop| async move {
            let state = match signing.await {
                Ok(connection_id) => SignInState::Done { connection_id },
                Err(ConnectionError::Stopping) => return,
                Err(error) => ended(&error),
            };
            let now = this.now();
            if let Some(flow) = held(&this.0.flows).get_mut(&id) {
                flow.state = state;
                flow.ended_at = Some(now);
            }
        };
        let parts = &self.0.parts;
        let work = (parts.background).run("Connections.signIn", &parts.scope, following);
        if let Some(flow) = held(&self.0.flows).get_mut(flow_id) {
            flow.work = Some(work);
        }
    }

    fn sweep_flows(&self) {
        let (now, kept) = (self.now(), FLOW_KEPT.as_millis());
        let over = |at: i64| u128::try_from(now - at).is_ok_and(|since| since > kept);
        held(&self.0.flows).retain(|_, flow| !flow.ended_at.is_some_and(over));
    }

    /// Begins the service's own sign-in, and follows it in the background; with a connection, to sign it in again.
    pub async fn start_sign_in(
        &self,
        at: SignInAt,
        actor_id: String,
    ) -> Result<Started, ConnectionError> {
        // Signing a connection in again: at its own instance, whatever address came with it.
        let again = self.again_of(at.connection_id.as_deref()).await?;
        let unavailable = || ConnectionError::SignInUnavailable {
            product: (again.as_ref())
                .map_or_else(|| at.product.as_str().to_owned(), |row| row.product.clone()),
        };
        let product = match &again {
            Some(row) => row.known().ok_or_else(unavailable)?,
            None => at.product,
        };
        let connectors = self.connectors().clone();
        let info = connectors.of(product).map(|one| one.info);
        let typed = again.as_ref().map(|row| row.web_url.clone());
        let typed = typed.or(at.web_url.clone());
        let web_url = info.map(|info| {
            let hosted = info.hosted.map(|hosted| hosted.web_url.to_owned());
            address_of(&info, &typed.or(hosted).unwrap_or_default())
        });
        let web_url = web_url.filter(|web_url| !web_url.is_empty());
        let client_id = connectors.client_ids.get(&product);
        let browser = info.and_then(|info| info.browser);
        let (Some(info), Some(web_url), Some(browser), Some(client_id)) =
            (info, web_url, browser, client_id)
        else {
            return Err(unavailable());
        };
        let making = self.0.parts.ledger.making();
        let flow_id = making.id::<kinds::Command>()?;
        let signing = Signing {
            sign_in: SignIn {
                product,
                fetch: connectors.fetch.clone(),
                clock: self.clock().clone(),
                client_id: client_id.clone(),
            },
            web_url,
            again,
            actor_id,
        };
        let this = self.clone();
        let start = match browser {
            Browser::Device {
                code_url,
                token_url,
                scope,
            } => {
                let code_url = code_url(&signing.web_url);
                let authorization = signing.sign_in.start_device_flow(&code_url, scope).await?;
                let start = SignInStart::Device {
                    user_code: authorization.user_code.clone(),
                    verification_uri: (authorization.verification_uri_complete.clone())
                        .unwrap_or_else(|| authorization.verification_uri.clone()),
                    expires_at: authorization.expires_at.clone(),
                };
                self.follow(&flow_id, async move {
                    let token_url = token_url(&signing.web_url);
                    let token = signing
                        .sign_in
                        .await_device_flow(&token_url, &authorization);
                    let token = token.await?;
                    signing.kept(&this, SignedInBy::DeviceFlow, token).await
                });
                start
            }
            Browser::Pkce {
                authorize_url: page,
                token_url,
                scope,
            } => {
                let pkce = Pkce::new().map_err(|_| ConnectionError::NoRandom)?;
                let port = connectors.callback_port;
                let clock = self.clock().clone();
                let listening = Listening::on(port, &pkce.state, &info, clock).await?;
                let redirect_uri = listening.redirect_uri();
                let extra = [("prompt", "consent")];
                let url = authorize_url(page, client_id, &redirect_uri, scope, &pkce, &extra);
                let url = url.unwrap_or_default();
                self.follow(&flow_id, async move {
                    let code = tokio::select! {
                        biased;
                        code = listening.code() => code,
                        () = this.clock().sleep(BROWSER_WAIT) => {
                            let reason = Ended::Expired;
                            return Err(SignInEnded { product, reason }.into());
                        }
                    };
                    let sign_in = &signing.sign_in;
                    let token = sign_in.exchange_code(token_url, &redirect_uri, &code, &pkce);
                    let token = token.await?;
                    signing.kept(&this, SignedInBy::Pkce, token).await
                });
                SignInStart::Browser { url }
            }
        };
        Ok(Started { flow_id, start })
    }

    /// How a sign-in goes.
    pub fn sign_in(&self, flow_id: &str) -> Result<SignInState, ReadError> {
        let flows = held(&self.0.flows);
        let flow = flows.get(flow_id).map(|flow| flow.state.clone());
        flow.ok_or_else(|| ReadError::not_found("sign-in", flow_id))
    }

    /// Lets go of a sign-in under way.
    pub async fn cancel_sign_in(&self, flow_id: &str) {
        let work = held(&self.0.flows)
            .get_mut(flow_id)
            .and_then(|flow| flow.work.take());
        if let Some(work) = work {
            work.interrupt();
            work.join().await;
        }
        held(&self.0.flows).remove(flow_id);
    }
}
