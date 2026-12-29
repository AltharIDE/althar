//! What the keychain holds for a connection, and the credential made of it: an OAuth token is sent as a bearer; a pasted one
//! as its product sends them (a bearer, a key as it is, with the account's email, or with the API key it was made for).
//!
//! An adapter asks for its credential on each call: a token about to expire is renewed first, one at a time a connection.

use std::sync::Weak;
use std::time::Duration;

use althar_connectors::credentials::sign_in::{SignIn, TokenSet};
use althar_connectors::credentials::{Credential, Credentials};
use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{Asked, Product};
use althar_connectors::products::{Browser, SentAs, product_info};
use althar_kit::js::date_parse;
use althar_record::sql;
use althar_rt_store::ActError;
use althar_web::Secret;
use serde::{Deserialize, Serialize};

use super::rows::Row;
use super::{ConnectionError, Connections, Shared};

/// A token is renewed this long before it expires.
const RENEW_BEFORE: Duration = Duration::from_secs(5 * 60);

/// What the keychain holds for a connection.
#[derive(Clone, Debug)]
pub(super) enum Kept {
    /// A browser sign-in's tokens.
    OAuth(TokenSet),
    /// A pasted token, or a copy of a tool's.
    Token {
        token: Secret,
        /// The account's email, where its product wants one.
        user: Option<String>,
        /// The API key the token was made for, where its product wants one (Trello's).
        key: Option<Secret>,
    },
}

/// It as the keychain has it.
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Written {
    #[serde(rename = "oauth")]
    OAuth {
        access_token: String,
        refresh_token: Option<String>,
        expires_at: Option<String>,
        /// The scopes the service said it gave, where it said; none in those kept before.
        #[serde(default)]
        scope: Option<String>,
    },
    Token {
        token: String,
        user: Option<String>,
        /// None in those kept before.
        #[serde(default)]
        key: Option<String>,
    },
}

fn told(secret: &Secret) -> String {
    secret.told().to_owned()
}

impl Kept {
    /// One the keychain gave back; none where it isn't one.
    fn read(secret: &Secret) -> Option<Self> {
        Some(match serde_json::from_str(secret.told()).ok()? {
            Written::OAuth {
                access_token,
                refresh_token,
                expires_at,
                scope,
            } => Self::OAuth(TokenSet {
                access_token: Secret::new(access_token),
                refresh_token: refresh_token.map(Secret::new),
                expires_at,
                scope,
            }),
            Written::Token { token, user, key } => Self::Token {
                token: Secret::new(token),
                user,
                key: key.map(Secret::new),
            },
        })
    }

    /// It for the keychain.
    fn sealed(&self) -> Secret {
        let written = match self {
            Self::OAuth(set) => Written::OAuth {
                access_token: told(&set.access_token),
                refresh_token: set.refresh_token.as_ref().map(told),
                expires_at: set.expires_at.clone(),
                scope: set.scope.clone(),
            },
            Self::Token { token, user, key } => Written::Token {
                token: told(token),
                user: user.clone(),
                key: key.as_ref().map(told),
            },
        };
        Secret::new(serde_json::to_string(&written).unwrap_or_default())
    }

    /// The credential it makes, sent as its product's are.
    pub fn credential(&self, product: Option<Product>) -> Credential {
        let kind = product.and_then(|product| product_info(product.as_str()));
        match self {
            Self::OAuth(set) => Credential::Bearer {
                token: set.access_token.clone(),
            },
            Self::Token { token, user, key } => {
                let token = token.clone();
                match kind.map_or(SentAs::Bearer, |info| info.token.kind) {
                    SentAs::Bearer => Credential::Bearer { token },
                    SentAs::Key => Credential::Key { token },
                    SentAs::Basic => Credential::Basic {
                        user: user.clone().unwrap_or_default(),
                        token,
                    },
                    SentAs::App => Credential::App {
                        key: key.clone().unwrap_or_else(|| Secret::new("")),
                        token,
                    },
                }
            }
        }
    }

    /// The scopes an OAuth token was given, as its service said them, space or comma between; none where it didn't say.
    pub fn scopes(&self) -> Option<Vec<String>> {
        let Self::OAuth(set) = self else { return None };
        let scopes = set.scope.as_deref()?;
        let between = |c: char| c == ',' || althar_kit::js::is_space(c);
        let said = scopes.split(between).filter(|scope| !scope.is_empty());
        Some(said.map(str::to_owned).collect())
    }

    /// When it runs out, where it says.
    pub fn expires_at(&self) -> Option<&str> {
        match self {
            Self::OAuth(set) => set.expires_at.as_deref(),
            Self::Token { .. } => None,
        }
    }

    /// Whether Althar renews it.
    pub fn renews(&self) -> bool {
        matches!(self, Self::OAuth(set) if set.refresh_token.is_some())
    }

    /// The pasted token, or the tool's, where it is one.
    pub fn token(&self) -> Option<&Secret> {
        match self {
            Self::Token { token, .. } => Some(token),
            Self::OAuth(_) => None,
        }
    }

    /// Whether it is about to expire, and can be renewed.
    fn runs_out(&self, now: i64) -> bool {
        let before = i64::try_from(RENEW_BEFORE.as_millis()).unwrap_or(i64::MAX);
        let soon = self
            .expires_at()
            .is_some_and(|at| date_parse(at).is_none_or(|at| at - now <= before));
        self.renews() && soon
    }
}

/// The credential to call with, and the kept token it was made from, so what is said of it (its scopes, its expiry) is the
/// same token's.
pub(super) struct Current {
    pub credential: Credential,
    pub kept: Kept,
}

/// Where a product signed in to in the browser renews its tokens.
fn token_url_of(browser: Browser, web_url: &str) -> String {
    match browser {
        Browser::Device { token_url, .. } => token_url(web_url),
        Browser::Pkce { token_url, .. } => token_url.to_owned(),
    }
}

impl Connections {
    /// The token the keychain keeps for a connection: none there, or none Althar can read, is no token. A token sealed with a
    /// key the keychain no longer holds is one of those, not the keychain being away: nothing will open it, so the sign-in is
    /// lost.
    pub(super) async fn stored(&self, row: &Row) -> Result<Kept, ConnectionError> {
        let raw = self.0.parts.secrets.get(&row.credential_ref).await;
        let raw = raw.map_err(|error| match error.unreadable {
            true => ConnectionError::NoToken("The keychain can no longer open the token"),
            false => error.into(),
        })?;
        let raw = raw.ok_or(ConnectionError::NoToken("No token in the keychain"))?;
        Kept::read(&raw).ok_or(ConnectionError::NoToken(
            "The keychain’s token is unreadable",
        ))
    }

    /// Keeps a connection's token, by the name its row says.
    pub(super) async fn keep(&self, name: &str, kept: &Kept) -> Result<(), ConnectionError> {
        Ok(self.0.parts.secrets.set(name, kept.sealed()).await?)
    }

    /// The credential to call with now, renewed first when it is about to expire.
    pub(super) async fn current(&self, connection_id: &str) -> Result<Current, ConnectionError> {
        let row = self.row(connection_id).await?;
        let kept = self.stored(&row).await?;
        if !kept.runs_out(self.now()) {
            let credential = kept.credential(row.known());
            return Ok(Current { credential, kept });
        }
        // Once asked, a refresh token may be spent (Trello's are single-use): the renewal and its keeping finish whatever
        // becomes of the call that asked, which waits for them, and the request has a time of its own.
        let this = self.clone();
        let renewing = async move {
            let renew = this.renewed(&row);
            this.0.writing.with_lock(&row.id, renew).await
        };
        self.finishing("Connections.renew", renewing).await
    }

    /// The token renewed, while nothing else writes the connection's.
    async fn renewed(&self, row: &Row) -> Result<Current, ConnectionError> {
        // Another call may have renewed it while this one waited, or its person signed it in again.
        let kept = self.stored(row).await?;
        let known = row.known();
        let made = |kept: Kept| Current {
            credential: kept.credential(known),
            kept,
        };
        let connectors = &self.0.parts.connectors;
        let product = known.ok_or_else(|| ConnectionError::NotConnected {
            product: row.product.clone(),
        })?;
        let set = match kept {
            Kept::OAuth(set) if Kept::OAuth(set.clone()).runs_out(self.now()) => set,
            kept => return Ok(made(kept)),
        };
        let browser = connectors.of(product).and_then(|one| one.info.browser);
        let client_id = connectors.client_ids.get(&product);
        let (Some(browser), Some(client_id), Some(refresh_token)) =
            (browser, client_id, &set.refresh_token)
        else {
            let words = "The token expired and can’t be renewed here";
            return Err(ConnectorFailed::new(product, Reason::Unauthorized, words).into());
        };
        let sign_in = SignIn {
            product,
            fetch: connectors.fetch.clone(),
            clock: self.clock().clone(),
            client_id: client_id.clone(),
        };
        let token_url = token_url_of(browser, &row.web_url);
        self.stands()?;
        let renewed = sign_in.refresh_token(&token_url, refresh_token).await?;
        let next = Kept::OAuth(TokenSet {
            // A renewal that doesn't say its scopes keeps those the sign-in was given.
            scope: renewed.scope.clone().or(set.scope),
            ..renewed
        });
        self.keep(&row.credential_ref, &next).await?;
        let (id, expires_at) = (row.id.clone(), next.expires_at().map(str::to_owned));
        let noted = self.0.parts.ledger.write(None, move |writing| {
            let at = writing.timestamp()?;
            let sql = sql!("UPDATE connections SET expires_at = ?1, updated_at = ?2 WHERE id = ?3");
            writing.run(sql, (expires_at, at, id))?;
            Ok::<_, ActError>(())
        });
        noted.await?;
        Ok(made(next))
    }
}

/// What a connection's adapters are signed in with: its credential as it is when each call is made.
pub(super) struct SignedInAs {
    pub connections: Weak<Shared>,
    pub connection_id: String,
    pub product: Product,
}

impl Credentials for SignedInAs {
    fn credential(&self) -> Asked<'_, Credential> {
        Box::pin(async move {
            let unreachable =
                |message: String| ConnectorFailed::new(self.product, Reason::Unreachable, message);
            let Some(shared) = self.connections.upgrade() else {
                return Err(unreachable("Althar is stopping".to_owned()));
            };
            let connections = Connections(shared);
            // A token gone from the keychain is refused, and looked at again before anyone is asked to sign in.
            let error = match connections.current(&self.connection_id).await {
                Ok(now) => return Ok(now.credential),
                Err(ConnectionError::Failed(failed)) => return Err(*failed),
                Err(ConnectionError::NoToken(message)) => {
                    let refused = Reason::Unauthorized;
                    return Err(ConnectorFailed::new(self.product, refused, message));
                }
                Err(error) => error,
            };
            // A sign-in Althar can't open here, or its own store failing it, isn't one that stopped working: the connection
            // keeps its state.
            let message = match &error {
                ConnectionError::Secrets(away) => {
                    format!("Althar couldn’t open its sign-in: {}", away.reason)
                }
                error => format!("Althar couldn’t read its sign-in: {error}"),
            };
            tracing::warn!(connection_id = self.connection_id, "{message}");
            Err(unreachable(message))
        })
    }
}
