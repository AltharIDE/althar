//! How the window waits for its connection to its workspace (the renderer's `data/workspaceConnection.ts`): the state
//! the shell says the workspace is in, the port its runtime opens, and the moment each is waited for. A workspace the
//! person connected to elsewhere says why it can't be served, and one that never answers is given up on, each in words.
//!
//! The wait is a value moved by what is heard (`state_read`, `state_changed`, `port_arrived`, `workspace_read`) and by
//! the clock (`tick`), never a thing that sleeps: the window's executor says when each happens. What the renderer's
//! version did to its `Host` (`hostForWorkspace`, `foldersOnWorkspace`) is the shell's own in the native app, which has
//! the folders and the files of the computer it runs on.

use althar_words::words;

/// How long a local runtime may take to start, in milliseconds.
pub const LOCAL_WITHIN: u64 = 15_000;
/// How long a workspace elsewhere may take to connect, in milliseconds.
pub const REMOTE_WITHIN: u64 = 60_000;

/// How the connection to a workspace stands, as the shell says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Local,
    Connecting,
    Connected,
    Disconnected,
}

/// A workspace as the shell says it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceState {
    /// Whether it is another computer's, not this one's.
    pub remote: bool,
    pub connection: Connection,
    /// Whether its identity was verified.
    pub identified: bool,
    /// Why it disconnected, where it said.
    pub problem: Option<String>,
}

impl WorkspaceState {
    /// This computer's.
    pub fn local() -> WorkspaceState {
        WorkspaceState {
            remote: false,
            connection: Connection::Local,
            identified: false,
            problem: None,
        }
    }

    fn lost(&self) -> bool {
        self.remote && self.connection == Connection::Disconnected
    }

    fn lost_words(&self) -> String {
        self.problem.clone().unwrap_or_else(|| {
            words()
                .app
                .shared
                .workspace_connection
                .disconnected
                .to_owned()
        })
    }
}

/// How the wait ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome<P> {
    /// It opened: the port, and the workspace as it stands.
    Opened { port: P, workspace: WorkspaceState },
    /// It didn't, and why in words; the port that arrived, where one did, is given back to be closed.
    Failed { why: String, port: Option<P> },
}

/// The wait for a workspace's connection.
pub struct Receiving<P> {
    state: WorkspaceState,
    port: Option<P>,
    deadline: u64,
    outcome: Option<Outcome<P>>,
}

impl<P> Receiving<P> {
    /// Waiting from `now`: a local runtime has [`LOCAL_WITHIN`] to start.
    pub fn new(now: u64) -> Receiving<P> {
        Receiving {
            state: WorkspaceState::local(),
            port: None,
            deadline: now + LOCAL_WITHIN,
            outcome: None,
        }
    }

    /// When it gives up, on the clock it was started on.
    pub fn deadline(&self) -> u64 {
        self.deadline
    }

    /// How it ended, once it has.
    pub fn outcome(&mut self) -> Option<Outcome<P>> {
        self.outcome.take()
    }

    pub fn done(&self) -> bool {
        self.outcome.is_some()
    }

    fn fail(&mut self, why: String) {
        if self.outcome.is_none() {
            self.outcome = Some(Outcome::Failed {
                why,
                port: self.port.take(),
            });
        }
    }

    /// The shell said how the workspace stands; none from an older shell, which has only this computer's.
    pub fn state_read(&mut self, state: Option<WorkspaceState>, now: u64) {
        if self.done() {
            return;
        }
        if let Some(state) = state {
            self.state = state;
        }
        if self.state.lost() {
            let why = self.state.lost_words();
            return self.fail(why);
        }
        if self.state.remote {
            self.deadline = now + REMOTE_WITHIN;
        }
    }

    /// The shell said it changed, while waiting: a workspace elsewhere that disconnected ends the wait.
    pub fn state_changed(&mut self, state: &WorkspaceState) {
        if state.lost() && !self.done() {
            self.fail(state.lost_words());
        }
    }

    /// The runtime's port arrived.
    pub fn port_arrived(&mut self, port: P) {
        if !self.done() {
            self.port = Some(port);
        }
    }

    /// The shell said how the workspace stands once the port is here: a workspace elsewhere must be connected, and
    /// verified, to be opened.
    pub fn workspace_read(&mut self, state: Option<WorkspaceState>) {
        if self.done() {
            return;
        }
        let workspace = state.unwrap_or_else(|| self.state.clone());
        if workspace.remote
            && (workspace.connection != Connection::Connected || !workspace.identified)
        {
            self.fail(
                words()
                    .app
                    .shared
                    .workspace_connection
                    .unverified
                    .to_owned(),
            );
            return;
        }
        if let Some(port) = self.port.take() {
            self.outcome = Some(Outcome::Opened { port, workspace });
        }
    }

    /// The clock moved on: the wait is given up when its time is out.
    pub fn tick(&mut self, now: u64) {
        if self.done() || now < self.deadline {
            return;
        }
        let said = &words().app.shared.workspace_connection;
        let why = if self.state.remote {
            said.did_not_connect
        } else {
            said.runtime_did_not_start
        };
        self.fail(why.to_owned());
    }
}
