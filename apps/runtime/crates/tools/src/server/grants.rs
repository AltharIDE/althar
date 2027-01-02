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

struct Kept<T> {
    token: String,
    opens: Arc<T>,
}

/// What the tokens given now open.
pub(super) struct Grants<T>(Mutex<Vec<Kept<T>>>);

impl<T> Default for Grants<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

/// Lets a token open nothing more.
trait Forgets: Send + Sync {
    fn forget(&self, token: &str);
}

impl<T: Send + Sync> Forgets for Grants<T> {
    fn forget(&self, token: &str) {
        self.lock().retain(|kept| kept.token != token);
    }
}

/// A session's way in, for as long as it is held: dropped, its token opens nothing more. A call under way goes on.
pub struct Granted {
    url: String,
    token: String,
    grants: Arc<dyn Forgets>,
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
        self.grants.forget(&self.token);
    }
}

impl<T> Grants<T> {
    fn lock(&self) -> MutexGuard<'_, Vec<Kept<T>>> {
        (self.0.lock()).unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn add(
        grants: &Arc<Self>,
        url: String,
        opens: T,
    ) -> Result<Granted, getrandom::Error>
    where
        T: Send + Sync + 'static,
    {
        let mut bytes = [0; TOKEN_BYTES];
        getrandom::fill(&mut bytes)?;
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        grants.lock().push(Kept {
            token: token.clone(),
            opens: Arc::new(opens),
        });
        Ok(Granted {
            url,
            token,
            grants: grants.clone(),
        })
    }

    /// What a token opens. Each is compared whole, whatever the ones before it said, so how long it takes says nothing of
    /// how much of a guess was right.
    pub(super) fn whose(&self, token: &str) -> Option<Arc<T>> {
        let mut whose = None;
        for kept in self.lock().iter() {
            if bool::from(kept.token.as_bytes().ct_eq(token.as_bytes())) {
                whose = Some(kept.opens.clone());
            }
        }
        whose
    }
}
