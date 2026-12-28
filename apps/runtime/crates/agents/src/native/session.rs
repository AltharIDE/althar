//! One session of Althar's own agent: its conversation, its tools and how it is set.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio_util::sync::CancellationToken;

use super::tools::{Bench, Servers, Tool};
use super::{NativeMessage, NativeModel};

/// What a session is set to.
#[derive(Clone)]
pub(super) struct Settings {
    pub mode: String,
    pub model: String,
    /// The effort asked for: the model's own where it is empty.
    pub effort: String,
}

/// What changes in a session.
struct State {
    settings: Settings,
    /// The turn that runs, by what stops it.
    turn: Option<CancellationToken>,
    messages: Vec<Arc<NativeMessage>>,
}

pub(super) struct Session {
    pub id: String,
    pub models: Vec<NativeModel>,
    pub tools: Vec<Tool>,
    pub servers: Servers,
    pub bench: Bench,
    /// Over once the session is.
    pub over: CancellationToken,
    state: Mutex<State>,
}

impl Session {
    pub fn new(
        id: String,
        (models, tools, servers): (Vec<NativeModel>, Vec<Tool>, Servers),
        bench: Bench,
        over: CancellationToken,
        told: NativeMessage,
    ) -> Self {
        let model = models.first().map(|model| model.id.clone());
        let settings = Settings {
            mode: "ask".to_owned(),
            model: model.unwrap_or_default(),
            effort: String::new(),
        };
        Self {
            id,
            models,
            tools,
            servers,
            bench,
            over,
            state: Mutex::new(State {
                settings,
                turn: None,
                messages: vec![Arc::new(told)],
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn settings(&self) -> Settings {
        self.state().settings.clone()
    }

    pub fn set(&self, settings: Settings) {
        self.state().settings = settings;
    }

    pub fn is_working(&self) -> bool {
        self.state().turn.is_some()
    }

    /// Begins a turn, giving what stops it; none where one runs already.
    pub fn begin(&self) -> Option<CancellationToken> {
        let mut state = self.state();
        if state.turn.is_some() {
            return None;
        }
        let turn = self.over.child_token();
        state.turn = Some(turn.clone());
        Some(turn)
    }

    /// The turn is over.
    pub fn end(&self) {
        self.state().turn = None;
    }

    /// Stops the turn that runs.
    pub fn cancel(&self) {
        if let Some(turn) = &self.state().turn {
            turn.cancel();
        }
    }

    pub fn messages(&self) -> Vec<Arc<NativeMessage>> {
        self.state().messages.clone()
    }

    pub fn say(&self, message: NativeMessage) {
        self.state().messages.push(Arc::new(message));
    }

    /// Puts one message where those from one place to another were.
    pub fn replace(&self, from: usize, to: usize, message: NativeMessage) {
        self.state().messages.splice(from..to, [Arc::new(message)]);
    }

    /// Ends the session: its turn is stopped, and its servers are closed.
    pub async fn close(&self) {
        self.over.cancel();
        self.servers.close().await;
    }
}
