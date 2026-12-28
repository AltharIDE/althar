//! An agent that signs in only through ACP's own `authenticate` (Antigravity's server): started as for a session and
//! initialized as a client would, it prints the page to open, on either stream, and answers once the browser has come
//! back to its own listener on this computer. Its own way to a browser is turned off, so Althar opens the page.

use althar_kit::js::Pattern;
use serde_json::{Value, json};

use super::child::{Heard, Lines};
use super::codex::{line, refusal};
use super::flow::{Act, Login, SignInEvent, failure};
use crate::json::parse;
use crate::registry::{Agent, InApp};

pub(super) struct AcpAuthenticate {
    agent: String,
    method: Option<String>,
    /// What finds the page in what it prints: its first group.
    link: Option<Pattern>,
    out: Lines,
    err: Lines,
    /// Whether the page has been said: once is enough.
    shown: bool,
    /// The id of what is asked and not answered yet: the start, then the sign-in.
    waiting: u64,
}

impl AcpAuthenticate {
    pub fn new(agent: &Agent, in_app: &InApp) -> Self {
        Self {
            agent: agent.name.clone(),
            method: in_app.method.clone(),
            link: in_app.link.as_ref().map(|link| match link.flags.as_str() {
                "i" => Pattern::any_case(&link.source),
                _ => Pattern::new(&link.source),
            }),
            out: Lines::default(),
            err: Lines::default(),
            shown: false,
            waiting: 0,
        }
    }

    fn ask(&mut self, method: &str, params: &Value) -> Act {
        self.waiting += 1;
        line(&json!({ "jsonrpc": "2.0", "id": self.waiting, "method": method, "params": params }))
    }

    /// The page, once: only an https address, as the agent printed it.
    fn look(&mut self, text: &str) -> Vec<Act> {
        let found = self.link.as_ref().and_then(|link| link.exec::<2>(text));
        let page = found.and_then(|[_, page]| page);
        let Some(page) = page.filter(|page| !self.shown && page.starts_with("https://")) else {
            return Vec::new();
        };
        let page = page.to_owned();
        self.shown = true;
        let event = SignInEvent::Browser {
            link: Some(page.clone()),
            paste: false,
        };
        vec![Act::Open(page), Act::Say(event)]
    }

    fn message(&mut self, text: &str) -> Vec<Act> {
        let Ok(message) = parse(text) else {
            return self.look(text);
        };
        if message.get("id").and_then(Value::as_u64) != Some(self.waiting) {
            return Vec::new();
        }
        let refused = refusal(&message, "It refused.");
        vec![match (refused, self.waiting) {
            (Some(why), _) => {
                self.waiting = 0;
                failure(&self.agent, &why)
            }
            (None, 1) => {
                let method = self.method.clone();
                self.ask("authenticate", &json!({ "methodId": method }))
            }
            (None, _) => Act::End(SignInEvent::Done {
                who: None,
                plan: None,
            }),
        }]
    }
}

impl Login for AcpAuthenticate {
    fn begin(&mut self) -> Vec<Act> {
        let client = json!({ "name": "althar", "version": "0" });
        let params = json!({
            "protocolVersion": 1, "clientCapabilities": {}, "clientInfo": client
        });
        vec![self.ask("initialize", &params)]
    }

    fn heard(&mut self, heard: Heard) -> Vec<Act> {
        // Each stream a whole line at a time: the page is never read from half its line. A last line left unended counts
        // once the stream is over.
        let (lines, out) = match heard {
            Heard::Out(text) => (self.out.add(&text), true),
            Heard::Err(text) => (self.err.add(&text), false),
            Heard::OutOver => (self.out.rest().into_iter().collect(), true),
            Heard::ErrOver => (self.err.rest().into_iter().collect(), false),
            Heard::Gone(_) => {
                let words = format!("{} stopped signing in.", self.agent);
                return vec![failure(&self.agent, &words)];
            }
            _ => return Vec::new(),
        };
        let mut acts = Vec::new();
        for line in &lines {
            acts.extend(if out {
                self.message(line)
            } else {
                self.look(line)
            });
        }
        acts
    }
}
