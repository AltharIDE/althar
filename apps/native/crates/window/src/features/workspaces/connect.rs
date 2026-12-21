//! Connect a workspace (the renderer's `features/workspaces/ConnectWorkspace.tsx` and `useFlow.tsx`), its form: a server
//! over SSH, checked first (its `althar-host status`, the identity it gives shown to compare) and then saved and opened
//! under the name the person gives it; or a workspace paired by the code its host printed. What's under way says so on
//! the dialog's button, and a refusal is said under the field it's about.
//!
//! The model is GPUI-free: it reaches the app's workspaces through a [`ConnectHost`], which a test fakes.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::elsewhere::model::CheckedWorkspace;
use althar_words::words;
use futures_lite::future::BoxedLocal;
use serde_json::{Value, json};

/// What Connect a workspace reaches of the app's workspaces.
pub trait ConnectHost {
    /// Checks a host over SSH: what it says it is.
    fn inspect(&self, target: Value) -> BoxedLocal<Result<CheckedWorkspace, String>>;
    /// Saves the workspace checked, under a name, and opens it in this window's place.
    fn connect(&self, check_id: &str, name: &str) -> Result<(), String>;
    /// Pairs a workspace by its code, under a name, and opens it in this window's place.
    fn pair(&self, code: &str, name: &str) -> BoxedLocal<Result<(), String>>;
}

/// How the workspace is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Ssh,
    Pair,
}

/// Where the form is.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Idle,
    Checking,
    /// Checked: what the host said, to compare and connect.
    Found(CheckedWorkspace),
    Connecting,
    Connected,
}

#[derive(Clone, Debug)]
struct State {
    method: Method,
    target: String,
    code: String,
    name: String,
    stage: Stage,
    problem: Option<String>,
}

/// A name to start from: the host, without its user or domain (`nameFrom`).
pub fn name_from(target: &str) -> String {
    let host = target.trim().rsplit('@').next().unwrap_or_default();
    host.split('.').next().unwrap_or_default().to_owned()
}

/// Connect a workspace's form.
pub struct Connect {
    host: Rc<dyn ConnectHost>,
    state: RefCell<State>,
}

impl Connect {
    /// A form on SSH, or on a pairing code where the app can pair.
    pub fn new(host: Rc<dyn ConnectHost>, method: Method) -> Rc<Connect> {
        Rc::new(Connect {
            host,
            state: RefCell::new(State {
                method,
                target: String::new(),
                code: String::new(),
                name: String::new(),
                stage: Stage::Idle,
                problem: None,
            }),
        })
    }

    pub fn method(&self) -> Method {
        self.state.borrow().method
    }

    pub fn stage(&self) -> Stage {
        self.state.borrow().stage.clone()
    }

    pub fn problem(&self) -> Option<String> {
        self.state.borrow().problem.clone()
    }

    pub fn name(&self) -> String {
        self.state.borrow().name.clone()
    }

    /// Whether something is under way: nothing else may change meanwhile.
    pub fn busy(&self) -> bool {
        matches!(
            self.state.borrow().stage,
            Stage::Checking | Stage::Connecting
        )
    }

    /// Changes how it's reached: what was checked goes.
    pub fn set_method(&self, method: Method) {
        if self.busy() {
            return;
        }
        let mut state = self.state.borrow_mut();
        state.method = method;
        state.stage = Stage::Idle;
        state.problem = None;
    }

    /// The host as typed: a check of another goes.
    pub fn set_target(&self, target: &str) {
        let mut state = self.state.borrow_mut();
        if state.target == target {
            return;
        }
        state.target = target.to_owned();
        if matches!(state.stage, Stage::Found(_)) {
            state.stage = Stage::Idle;
        }
        state.problem = None;
    }

    pub fn set_code(&self, code: &str) {
        let mut state = self.state.borrow_mut();
        state.code = code.to_owned();
        state.problem = None;
    }

    pub fn set_name(&self, name: &str) {
        self.state.borrow_mut().name = name.to_owned();
    }

    /// What the dialog's button says: what it does next, or what's under way.
    pub fn action(&self) -> &'static str {
        let text = words().app.connections.flow;
        let state = self.state.borrow();
        match (state.method, &state.stage) {
            (Method::Pair, Stage::Connecting) => text.pairing,
            (Method::Pair, _) => text.pair,
            (Method::Ssh, Stage::Connecting) => text.connecting,
            (Method::Ssh, Stage::Checking) => text.checking,
            (Method::Ssh, Stage::Found(_)) => text.connect,
            (Method::Ssh, _) => text.check,
        }
    }

    /// Whether the button does anything now.
    pub fn can_act(&self) -> bool {
        let state = self.state.borrow();
        !matches!(
            state.stage,
            Stage::Checking | Stage::Connecting | Stage::Connected
        ) && match state.method {
            Method::Ssh => !state.target.trim().is_empty(),
            Method::Pair => !state.code.trim().is_empty(),
        }
    }

    /// The button pressed: checks the host, connects to what was checked, or pairs by the code.
    pub fn act(self: &Rc<Self>) -> BoxedLocal<()> {
        if !self.can_act() {
            return Box::pin(async {});
        }
        let (method, stage) = {
            let state = self.state.borrow();
            (state.method, state.stage.clone())
        };
        match (method, stage) {
            (Method::Ssh, Stage::Found(checked)) => {
                let name = self.name();
                self.state.borrow_mut().stage = Stage::Connecting;
                let connected = self.host.connect(&checked.check_id, &name);
                let mut state = self.state.borrow_mut();
                match connected {
                    Ok(()) => state.stage = Stage::Connected,
                    Err(why) => {
                        state.stage = Stage::Found(checked);
                        state.problem = Some(why);
                    }
                }
                Box::pin(async {})
            }
            (Method::Ssh, _) => {
                let target = self.state.borrow().target.trim().to_owned();
                {
                    let mut state = self.state.borrow_mut();
                    state.stage = Stage::Checking;
                    state.problem = None;
                }
                let checking = self.host.inspect(json!({ "target": target }));
                let this = self.clone();
                Box::pin(async move {
                    let checked = checking.await;
                    let mut state = this.state.borrow_mut();
                    match checked {
                        Ok(checked) => {
                            if state.name.trim().is_empty() {
                                state.name = name_from(&target);
                            }
                            state.stage = Stage::Found(checked);
                        }
                        Err(why) => {
                            state.stage = Stage::Idle;
                            state.problem = Some(why);
                        }
                    }
                })
            }
            (Method::Pair, _) => {
                let (code, name) = {
                    let mut state = self.state.borrow_mut();
                    state.stage = Stage::Connecting;
                    state.problem = None;
                    let name = if state.name.trim().is_empty() {
                        words().app.connections.drawing.new_workspace.to_owned()
                    } else {
                        state.name.clone()
                    };
                    (state.code.trim().to_owned(), name)
                };
                let pairing = self.host.pair(&code, &name);
                let this = self.clone();
                Box::pin(async move {
                    let paired = pairing.await;
                    let mut state = this.state.borrow_mut();
                    match paired {
                        Ok(()) => state.stage = Stage::Connected,
                        Err(why) => {
                            state.stage = Stage::Idle;
                            state.problem = Some(why);
                        }
                    }
                })
            }
        }
    }
}
