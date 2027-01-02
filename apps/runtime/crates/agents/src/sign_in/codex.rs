//! Codex's app-server, JSON-RPC lines on stdio: `account/login/start` gives the page to open, or a device code, and
//! `account/login/completed` says how it ended. It opens no browser, so Althar does.

use serde_json::{Value, json};

use super::child::{Heard, Lines};
use super::flow::{Act, Login, SignInEvent, failure};
use crate::json::{parse, stringify};
use crate::registry::{Agent, SignInWay};
use crate::usage::capitalized;

/// A message, as a line.
pub(super) fn line(message: &Value) -> Act {
    Act::Write(format!("{}\n", stringify(message)))
}

/// What a JSON-RPC error says, where an answer has one.
pub(super) fn refusal(answer: &Value, otherwise: &str) -> Option<String> {
    let error = answer.get("error").filter(|error| !error.is_null())?;
    let said = error.get("message").and_then(Value::as_str);
    Some(said.unwrap_or(otherwise).to_owned())
}

/// What was asked and isn't answered yet, by the id it was asked with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Initialize = 1,
    Start = 2,
    /// Who it signed in as.
    Read = 3,
}

pub(super) struct CodexLogin {
    agent: String,
    way: SignInWay,
    lines: Lines,
    waiting: Option<Asked>,
    /// The id of what was asked last.
    last: u8,
    login_id: Option<String>,
}

impl CodexLogin {
    pub fn new(agent: &Agent, way: SignInWay) -> Self {
        Self {
            agent: agent.name.clone(),
            way,
            lines: Lines::default(),
            waiting: None,
            last: 0,
            login_id: None,
        }
    }

    fn ask(&mut self, asked: Asked, method: &str, params: Value) -> Act {
        self.waiting = Some(asked);
        self.last = asked as u8;
        line(&json!({ "jsonrpc": "2.0", "id": asked as u8, "method": method, "params": params }))
    }

    fn message(&mut self, text: &str) -> Vec<Act> {
        let Ok(message) = parse(text) else {
            return Vec::new();
        };
        let id = message.get("id").and_then(Value::as_u64);
        if let Some(asked) = self.waiting.filter(|asked| id == Some(*asked as u64)) {
            self.waiting = None;
            return self.answered(asked, &message);
        }
        if message.get("method").and_then(Value::as_str) != Some("account/login/completed") {
            return Vec::new();
        }
        let nothing = json!({});
        let params = message.get("params").unwrap_or(&nothing);
        // Only its own sign-in: another of Codex's may end meanwhile.
        let own = match params.get("loginId") {
            Some(Value::String(id)) => Some(id) == self.login_id.as_ref(),
            Some(Value::Null) => self.login_id.is_none(),
            _ => false,
        };
        if !own {
            return Vec::new();
        }
        if params.get("success") != Some(&Value::Bool(true)) {
            let why = params.get("error").and_then(Value::as_str);
            let why = why.unwrap_or("Codex didn’t finish signing in.");
            return vec![failure(&self.agent, why)];
        }
        // Signed in: the account says who as.
        vec![self.ask(Asked::Read, "account/read", json!({}))]
    }

    fn answered(&mut self, asked: Asked, answer: &Value) -> Vec<Act> {
        let refused = refusal(answer, "Codex refused.");
        let result = answer.get("result").filter(|result| !result.is_null());
        let text = |name: &str| result?.get(name)?.as_str().map(str::to_owned);
        match (asked, refused) {
            (Asked::Initialize, Some(why)) => vec![failure(&self.agent, &why)],
            (Asked::Initialize, None) => {
                let kind = match self.way {
                    SignInWay::Device => "chatgptDeviceCode",
                    SignInWay::Browser => "chatgpt",
                };
                let ready = json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} });
                let start = self.ask(Asked::Start, "account/login/start", json!({ "type": kind }));
                vec![line(&ready), start]
            }
            (Asked::Start, refused) => {
                if refused.is_some() || result.is_none() {
                    let why =
                        refused.unwrap_or_else(|| "Codex didn’t start signing in.".to_owned());
                    return vec![failure(&self.agent, &why)];
                }
                self.login_id = text("loginId");
                if let Some(link) = text("authUrl") {
                    let event = SignInEvent::Browser {
                        link: Some(link.clone()),
                        paste: false,
                    };
                    return vec![Act::Open(link), Act::Say(event)];
                }
                match (text("userCode"), text("verificationUrl")) {
                    (Some(code), Some(page)) => vec![Act::Say(SignInEvent::Device {
                        code,
                        page,
                        minutes: 15,
                    })],
                    _ => vec![failure(&self.agent, "Codex didn’t say how to sign in.")],
                }
            }
            (Asked::Read, _) => {
                let account = result.and_then(|result| result.get("account"));
                let field = |name: &str| account?.get(name)?.as_str();
                let plan = field("planType").filter(|plan| !plan.is_empty());
                vec![Act::End(SignInEvent::Done {
                    who: field("email").map(str::to_owned),
                    plan: plan.map(|plan| format!("ChatGPT {}", capitalized(plan))),
                })]
            }
        }
    }
}

impl Login for CodexLogin {
    fn begin(&mut self) -> Vec<Act> {
        let client = json!({ "name": "althar", "title": "Althar", "version": "0" });
        vec![self.ask(
            Asked::Initialize,
            "initialize",
            json!({ "clientInfo": client }),
        )]
    }

    fn heard(&mut self, heard: Heard) -> Vec<Act> {
        match heard {
            Heard::Out(text) => {
                let lines = self.lines.add(&text);
                lines.iter().flat_map(|line| self.message(line)).collect()
            }
            Heard::Gone(_) => vec![failure(&self.agent, "Codex stopped signing in.")],
            _ => Vec::new(),
        }
    }

    fn cancelled(&mut self) -> Vec<Act> {
        let Some(id) = &self.login_id else {
            return Vec::new();
        };
        let params = json!({ "loginId": id });
        vec![line(&json!({
            "jsonrpc": "2.0", "id": self.last + 1, "method": "account/login/cancel", "params": params
        }))]
    }
}
