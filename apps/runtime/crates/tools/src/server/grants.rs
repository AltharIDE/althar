//! Who is let in: each session by a token of its own, from when it starts until it ends.

use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::future::BoxFuture;
use subtle::ConstantTimeEq;

use crate::access::Access;
use crate::failure::Failure;

const TOKEN_BYTES: usize = 24;

/// What a session waits for before each of its calls, as a worker's folder to be brought back; its failure is the call's.
pub type Prepare = Arc<dyn Fn() -> BoxFuture<'static, Result<(), Failure>> + Send + Sync>;

/// Whose a token is.
pub(super) struct Grant {
    pub access: Access,
    pub prepare: Option<Prepare>,
}

struct Kept {
    token: String,
    grant: Arc<Grant>,
}

/// The sessions let in now.
#[derive(Default)]
pub(super) struct Grants(Mutex<Vec<Kept>>);

/// A session's way in, for as long as it is held: dropped, its token opens nothing more. A call under way goes on.
pub struct Granted {
    url: String,
    token: String,
    grants: Arc<Grants>,
}

impl Granted {
    /// The server's address.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The `Authorization` header its agent sends: a secret, to be handed to the agent alone.
    pub fn authorization(&self) -> String {
        format!("Bearer {}", self.token)
    }
}

/// Never its token.
impl std::fmt::Debug for Granted {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        to.debug_struct("Granted")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl Drop for Granted {
    fn drop(&mut self) {
        self.grants.lock().retain(|kept| kept.token != self.token);
    }
}

impl Grants {
    fn lock(&self) -> MutexGuard<'_, Vec<Kept>> {
        (self.0.lock()).unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn add(
        grants: &Arc<Self>,
        url: String,
        access: Access,
        prepare: Option<Prepare>,
    ) -> Result<Granted, getrandom::Error> {
        let mut bytes = [0; TOKEN_BYTES];
        getrandom::fill(&mut bytes)?;
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        grants.lock().push(Kept {
            token: token.clone(),
            grant: Arc::new(Grant { access, prepare }),
        });
        Ok(Granted {
            url,
            token,
            grants: grants.clone(),
        })
    }

    /// Whose token it is. Each is compared whole, whatever the ones before it said, so how long it takes says nothing of
    /// how much of a guess was right.
    pub(super) fn whose(&self, token: &str) -> Option<Arc<Grant>> {
        let mut whose = None;
        for kept in self.lock().iter() {
            if bool::from(kept.token.as_bytes().ct_eq(token.as_bytes())) {
                whose = Some(kept.grant.clone());
            }
        }
        whose
    }
}
