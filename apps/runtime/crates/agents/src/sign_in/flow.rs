//! An agent's own sign-in, run by Althar rather than in a terminal. The agent's login runs as a child in the account's
//! home and says where it stands: the page to approve in the browser, a one-time code to type on another, a code pasted
//! back, done and who as, or why it stopped.
//!
//! Three kinds, as the agents offer them, each a `Login` that hears its program and says what to do: `claude`, `codex`
//! and `acp`. Native Copilot's device flow runs in the runtime, without a child. Althar listens for no browser itself:
//! each agent's own listener is on this computer only, and is its own.
//!
//! A sign-in stopped, or let go of, leaves nothing: its program and all it started, its temporary folder and its way
//! out go with it.

use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::Scope;
use althar_kit::machine::spawner::Spawner;
use serde::Serialize;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::acp::AcpAuthenticate;
use super::child::{Child, Heard, Told};
use super::claude::{ClaudeLogin, claude_who};
use super::codex::CodexLogin;
use super::proxy::SignInProxy;
use super::{ran, said};
use crate::processes::{Owned, Processes, SpawnOptions};
use crate::registry::{Agent, InAppKind, LaunchSpec, NoLaunch, SignInWay};
use crate::system::Variables;

/// What a sign-in under way says.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SignInEvent {
    /// Waiting on the browser.
    Browser {
        /// Opens it elsewhere.
        link: Option<String>,
        /// Whether a code the page shows can be pasted back.
        paste: bool,
    },
    /// A one-time code to type on a page.
    Device {
        /// The code.
        code: String,
        /// The page.
        page: String,
        /// How long it is good for.
        minutes: u32,
    },
    /// A pasted code the agent turned down.
    Refused {
        /// Why, in its words.
        message: String,
    },
    /// Signed in.
    Done {
        /// Who as, where the agent says.
        who: Option<String>,
        /// On what plan, where it says.
        plan: Option<String>,
    },
    /// Why it stopped.
    Failed {
        /// In one short line (`said`).
        message: String,
        /// In the agent's own words, for the log only.
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

/// Printed, one says what it is and never what it holds: a link and a code let whoever has them finish the sign-in.
impl std::fmt::Debug for SignInEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Browser { .. } => "Browser",
            Self::Device { .. } => "Device",
            Self::Refused { .. } => "Refused",
            Self::Done { .. } => "Done",
            Self::Failed { message, .. } => return write!(f, "Failed: {message}"),
        })
    }
}

/// Opens a page in the person's browser, for an agent that doesn't itself.
pub type OpenPage = Arc<dyn Fn(&str) + Send + Sync>;

/// How a sign-in is run.
#[derive(Clone)]
pub struct SignInOptions {
    /// Where the person finishes it.
    pub way: SignInWay,
    /// The account's home, as the agent's environment points at it; none for its usual folder.
    pub home: Variables,
    /// Opens a page in the person's browser.
    pub open: Option<OpenPage>,
    /// How long it waits before it gives up.
    pub within: Duration,
}

impl SignInOptions {
    /// This way, in the agent's usual folder, for a quarter of an hour.
    pub fn new(way: SignInWay) -> Self {
        Self {
            way,
            home: Variables::none(),
            open: None,
            within: Duration::from_secs(15 * 60),
        }
    }
}

/// How long a sign-in told to stop has to read that, before it is stopped.
const CANCEL_GRACE: Duration = Duration::from_secs(2);

/// How long a login's program has to go, once it is over.
const GRACE: Duration = Duration::from_secs(2);

/// What a login does about what it heard.
pub(super) enum Act {
    /// Sends its program a text.
    Write(String),
    /// Opens a page.
    Open(String),
    /// Says where it stands.
    Say(SignInEvent),
    /// Is over.
    End(SignInEvent),
    /// Is signed in: the agent's status says who as.
    AskWho,
}

/// How one kind of login is spoken to.
pub(super) trait Login: Send {
    /// What it does first.
    fn begin(&mut self) -> Vec<Act>;
    /// What it does about what its program said, or that it has gone.
    fn heard(&mut self, heard: Heard) -> Vec<Act>;
    /// What it does with a code the person pasted.
    fn pasted(&mut self, _code: &str) -> Vec<Act> {
        Vec::new()
    }
    /// What it tells its program where the person stops it.
    fn cancelled(&mut self) -> Vec<Act> {
        Vec::new()
    }
}

/// A failure in the agent's own words: the short line, and its words for the log.
pub(super) fn failure(agent: &str, raw: &str) -> Act {
    Act::End(SignInEvent::Failed {
        message: said::sign_in_failure_of(agent, raw),
        detail: Some(raw.to_owned()),
    })
}

/// A sign-in under way. Let go of, it is stopped.
pub struct SignInFlow {
    tell: UnboundedSender<Told>,
}

impl SignInFlow {
    /// Gives the agent a code the browser's page showed.
    pub fn paste(&self, code: &str) {
        let _ = self.tell.send(Told::Paste(code.to_owned()));
    }

    /// Stops it; nothing more is said.
    pub fn cancel(&self) {
        let _ = self.tell.send(Told::Cancel);
    }
}

/// What a sign-in says, until it is over.
pub type SignInEvents = UnboundedReceiver<SignInEvent>;

/// Where the runtime's sign-ins run, until it stops.
pub struct SignIns {
    processes: Processes,
    spawner: Arc<dyn Spawner>,
    work: Scope,
}

impl SignIns {
    /// Sign-ins whose programs start here.
    pub fn new(processes: &Processes, spawner: Arc<dyn Spawner>) -> Self {
        Self {
            processes: processes.clone(),
            spawner,
            work: Scope::new(),
        }
    }

    /// Starts an agent's sign-in, by a way out of its own where it has one (`open_sign_in_proxy`), which closes once it
    /// has stopped. None where the agent has no such sign-in, or not this way.
    pub fn start(
        &self,
        agent: &Agent,
        options: SignInOptions,
        proxy: Option<SignInProxy>,
    ) -> Result<Option<(SignInFlow, SignInEvents)>, NoLaunch> {
        let in_app = agent.sign_in.in_app.as_ref();
        let Some(in_app) = in_app.filter(|in_app| in_app.ways.contains(&options.way)) else {
            return Ok(None);
        };
        let login: Box<dyn Login> = match in_app.kind {
            InAppKind::CopilotDevice => return Ok(None),
            InAppKind::ClaudeLogin => Box::new(ClaudeLogin::new(agent)),
            InAppKind::CodexAppServer => Box::new(CodexLogin::new(agent, options.way)),
            InAppKind::AcpAuthenticate => Box::new(AcpAuthenticate::new(agent, in_app)),
        };
        let Some(spec) = agent.sign_in_in_app()? else {
            return Ok(None);
        };
        let (tell, told) = unbounded_channel();
        let (say, events) = unbounded_channel();
        let running = Running {
            agent: agent.clone(),
            // The home over all else, but for the way out.
            over: match &proxy {
                Some(proxy) => options.home.clone().with(proxy.env()),
                None => options.home.clone(),
            },
            options,
            spawner: Arc::clone(&self.spawner),
            say,
        };
        let processes = self.processes.clone();
        let work = async move {
            running.run(login, &spec, &processes, told).await;
            // Its way out closes once nothing goes by it.
            drop(proxy);
        };
        let background = self.processes.background();
        background.fork("an agent's sign-in", &self.work, work);
        Ok(Some((SignInFlow { tell }, events)))
    }

    /// Stops every sign-in under way, and waits until each has gone.
    pub async fn close(&self) {
        self.work.close().await;
    }
}

/// How a sign-in went.
enum Over {
    Said(SignInEvent),
    Cancelled,
}

struct Running {
    agent: Agent,
    over: Variables,
    options: SignInOptions,
    spawner: Arc<dyn Spawner>,
    say: UnboundedSender<SignInEvent>,
}

impl Running {
    async fn run(
        self,
        mut login: Box<dyn Login>,
        spec: &LaunchSpec,
        processes: &Processes,
        told: UnboundedReceiver<Told>,
    ) {
        let name = &self.agent.name;
        let first = login.begin();
        let (hear, stderr) = unbounded_channel();
        let options = SpawnOptions {
            stderr: Some(Arc::new(move |text: &str, _, over| {
                let _ = hear.send((!over).then(|| text.to_owned()));
            })),
            in_full: Some(self.over.clone()),
            ..SpawnOptions::default()
        };
        let cwd = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
        let mut owned: Owned = match processes.spawn(spec, &cwd, options).await {
            Ok(owned) => owned,
            Err(why) => {
                for act in first {
                    if let Act::Say(event) = act {
                        self.says(event);
                    }
                }
                return self.says(SignInEvent::Failed {
                    message: said::not_started(name),
                    detail: Some(why.reason),
                });
            }
        };
        let Some(stdio) = owned.take_stdio() else {
            return;
        };
        let mut child = Child::new(stdio, stderr, told, owned.exited());
        let driven = self.driven(&mut *login, first, &mut child);
        let over = match tokio::time::timeout(self.options.within, driven).await {
            Ok(over) => over,
            Err(_) => Over::Said(SignInEvent::Failed {
                message: said::TIMED_OUT.to_owned(),
                detail: Some("The sign-in wasn’t finished in time.".to_owned()),
            }),
        };
        match over {
            Over::Said(event) => self.says(event),
            Over::Cancelled => {
                // Told to stop, with its input closed after, it has a moment to read that before it is stopped.
                child.stdin = None;
                let _ = tokio::time::timeout(CANCEL_GRACE, child.exited()).await;
            }
        }
        drop(child);
        owned.stop(GRACE).await;
    }

    fn says(&self, event: SignInEvent) {
        // Whoever heard it may have gone.
        let _ = self.say.send(event);
    }

    /// Speaks to its program until it is over.
    async fn driven(&self, login: &mut dyn Login, first: Vec<Act>, child: &mut Child) -> Over {
        if let Some(over) = self.does(first, child).await {
            return over;
        }
        loop {
            let acts = match child.next().await {
                Heard::Cancel => {
                    self.does(login.cancelled(), child).await;
                    return Over::Cancelled;
                }
                Heard::Deaf => {
                    return Over::Said(SignInEvent::Failed {
                        message: said::stopped(&self.agent.name),
                        detail: Some("It stopped listening while signing in.".to_owned()),
                    });
                }
                Heard::Paste(code) => login.pasted(&code),
                heard => login.heard(heard),
            };
            if let Some(over) = self.does(acts, child).await {
                return over;
            }
        }
    }

    async fn does(&self, acts: Vec<Act>, child: &mut Child) -> Option<Over> {
        for act in acts {
            match act {
                Act::Write(text) => child.write(&text).await,
                Act::Open(page) => {
                    if let Some(open) = &self.options.open {
                        open(&page);
                    }
                }
                Act::Say(event) => self.says(event),
                Act::End(event) => return Some(Over::Said(event)),
                Act::AskWho => {
                    return Some(tokio::select! {
                        biased;
                        () = child.cancelled() => Over::Cancelled,
                        event = self.who() => Over::Said(event),
                    });
                }
            }
        }
        None
    }

    /// Signed in, as the agent's status says.
    async fn who(&self) -> SignInEvent {
        let (who, plan) = match self.agent.sign_in_status() {
            Ok(Some(status)) => {
                let spawner = &*self.spawner;
                let ran = ran(&self.agent, &status, &self.over, spawner, |_| false).await;
                claude_who(&ran.stdout)
            }
            _ => (None, None),
        };
        SignInEvent::Done { who, plan }
    }
}
