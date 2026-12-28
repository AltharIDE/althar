//! How Althar's git signs in to a remote it reaches by URL (packages/runtime/src/kit/git/git.ts, `signedIn` and
//! `gitSignInFor`).

use std::fmt;
use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use url::Url;

use crate::environment::Variables;
use crate::redact::redacted;
use crate::runner::{Git, Run};

/// Where git fetches from or pushes to: a URL with the header that signs Althar in, or a remote by name, with no header,
/// as the person's own git reaches it.
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    /// Its URL, or a remote's name.
    pub url: String,
    /// The header that signs Althar in, whole; the person's own sign-in is used where there is none.
    pub header: Option<String>,
}

impl Target {
    /// A remote reached as the person's own git reaches it.
    pub fn unsigned(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            header: None,
        }
    }
}

/// Never its header, nor the credentials its URL may carry.
impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Target")
            .field("url", &redacted(&self.url))
            .field("signed", &self.header.is_some())
            .finish()
    }
}

/// The environment that signs git in to a remote by URL: the header goes through it, so it is in no process's arguments.
pub fn signed_in(target: &Target) -> Variables {
    let Some(header) = &target.header else {
        return Variables::new();
    };
    [
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "http.extraHeader"),
        ("GIT_CONFIG_VALUE_0", header),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect()
}

impl Git {
    /// The sign-in this computer's own git has for an HTTPS address, as its credential helpers give it (`gh auth
    /// setup-git`'s, the keychain's, Git Credential Manager's), never asking anyone: the header git would send with it,
    /// to lend a worker's git for one command. None where it has none.
    pub async fn git_sign_in_for(&self, cwd: &Path, url: &str) -> Option<String> {
        let address = Url::parse(url).ok()?;
        let named = !address.username().is_empty()
            || address
                .password()
                .is_some_and(|password| !password.is_empty());
        if address.scheme() != "https" || named {
            return None;
        }
        let host = match address.port() {
            Some(port) => format!("{}:{port}", address.host_str()?),
            None => address.host_str()?.to_owned(),
        };
        let path = address.path();
        let path = path.strip_prefix('/').unwrap_or(path);
        let asked = format!("protocol=https\nhost={host}\npath={path}\n\n");
        let run = Run::new(["-c", "credential.interactive=false", "credential", "fill"])
            .within(Duration::from_secs(15))
            .exactly()
            .reading(asked);
        let said = self.run(cwd, run).await.ok()?;
        let field = |name: &str| {
            said.split('\n')
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
        };
        let username = field("username")?;
        let password = field("password").filter(|password| !password.is_empty())?;
        let signed = STANDARD.encode(format!("{username}:{password}"));
        Some(format!("Authorization: Basic {signed}"))
    }
}
