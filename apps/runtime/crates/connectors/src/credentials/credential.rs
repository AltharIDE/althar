//! What signs Althar in to a service, and what every adapter is made from.

use std::sync::Arc;

use althar_kit::clock::SharedClock;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::code_hosts::branch_copy::MergeInCopy;
use crate::http::Fetch;
use crate::model::Asked;
use crate::secret::Secret;

/// What signs Althar in to a service. Printed, its tokens say only that there are some.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Credential {
    /// An OAuth token or a pasted one.
    Bearer {
        /// The token.
        token: Secret,
    },
    /// A key sent as it is.
    Key {
        /// The key.
        token: Secret,
    },
    /// A user and token.
    Basic {
        /// The account's name there, or its email.
        user: String,
        /// The token.
        token: Secret,
    },
    /// An app's key, with a token made for it: Trello's.
    App {
        /// The app's key.
        key: Secret,
        /// The token.
        token: Secret,
    },
}

/// A name and a token, as basic sign-in's header has them.
fn basic(user: &str, token: &Secret) -> Secret {
    let both = STANDARD.encode(format!("{user}:{}", token.told()));
    Secret::new(format!("Basic {both}"))
}

impl Credential {
    /// The token itself, whatever goes with it.
    pub fn token(&self) -> &Secret {
        match self {
            Self::Bearer { token }
            | Self::Key { token }
            | Self::Basic { token, .. }
            | Self::App { token, .. } => token,
        }
    }

    /// The `Authorization` header git signs in with: the token as the password of the name the host takes one under.
    pub fn as_git_user(&self, user: &str) -> Secret {
        basic(user, self.token())
    }

    /// The `Authorization` header it makes.
    pub fn authorization(&self) -> Secret {
        match self {
            Self::Bearer { token } => Secret::new(format!("Bearer {}", token.told())),
            Self::Key { token } => token.clone(),
            Self::Basic { user, token } => basic(user, token),
            // In OAuth's header, so neither goes in a URL.
            Self::App { key, token } => Secret::new(format!(
                "OAuth oauth_consumer_key=\"{}\", oauth_token=\"{}\"",
                key.told(),
                token.told()
            )),
        }
    }
}

/// Where a connection's credential comes from: asked for on each call, so a refreshed token is used.
pub trait Credentials: Send + Sync {
    /// The credential now.
    fn credential(&self) -> Asked<'_, Credential>;
}

/// One that stays as it is, as a check of what was typed has it.
impl Credentials for Credential {
    fn credential(&self) -> Asked<'_, Credential> {
        Box::pin(std::future::ready(Ok(self.clone())))
    }
}

/// What every adapter is made from: where the service is, how to reach it, and the credential.
#[derive(Clone)]
pub struct AdapterOptions {
    /// The way to the network.
    pub fetch: Arc<dyn Fetch>,
    /// The API's root: `https://api.github.com`, or an instance's.
    pub api_url: String,
    /// The service's own pages: `https://github.com`, or an instance's.
    pub web_url: String,
    /// What signs it in.
    pub credentials: Arc<dyn Credentials>,
    /// The time.
    pub clock: SharedClock,
    /// How a branch is brought up to date in a copy, where the host has no call for it.
    pub merge: Arc<dyn MergeInCopy>,
}
