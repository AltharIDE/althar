//! Claude Code's `claude auth login`: it opens the browser itself and comes back to its own callback. It also prints a
//! page that ends in a code, which it reads from its input, for a browser that can't reach back.

use althar_kit::js::{patterns, trim};

use super::child::Heard;
use super::flow::{Act, Login, SignInEvent, failure};
use crate::json::parse;
use crate::registry::Agent;
use crate::usage::capitalized;

patterns! {
    VISIT = new(r"visit:\s*(https:\/\/\S+)");
    INVALID_CODE = any_case(r"invalid code");
}

pub(super) struct ClaudeLogin {
    agent: String,
    out: String,
    err: String,
    link: Option<String>,
}

/// The last line of what an agent printed that says something.
fn last_line(text: &str) -> Option<&str> {
    text.split('\n').map(trim).rfind(|line| !line.is_empty())
}

/// Who Claude Code is signed in as, and on what plan, from its JSON status.
pub fn claude_who(output: &str) -> (Option<String>, Option<String>) {
    let status = parse(output).ok();
    let field = |name: &str| {
        let said = status.as_ref()?.get(name)?.as_str()?;
        Some(said.to_owned()).filter(|said| !said.is_empty())
    };
    let plan = field("subscriptionType").map(|plan| format!("Claude {}", capitalized(&plan)));
    (field("email"), plan)
}

impl ClaudeLogin {
    pub fn new(agent: &Agent) -> Self {
        Self {
            agent: agent.name.clone(),
            out: String::new(),
            err: String::new(),
            link: None,
        }
    }
}

impl Login for ClaudeLogin {
    fn begin(&mut self) -> Vec<Act> {
        vec![Act::Say(SignInEvent::Browser {
            link: None,
            paste: false,
        })]
    }

    fn heard(&mut self, heard: Heard) -> Vec<Act> {
        match heard {
            Heard::Out(text) => {
                self.out.push_str(&text);
                let [_, link] = VISIT.exec::<2>(&self.out).unwrap_or_default();
                let link = link.map(str::to_owned);
                if link.is_none() || link == self.link {
                    return Vec::new();
                }
                self.link.clone_from(&link);
                vec![Act::Say(SignInEvent::Browser { link, paste: true })]
            }
            Heard::Err(text) => {
                self.err.push_str(&text);
                if !INVALID_CODE.test(&text) {
                    return Vec::new();
                }
                let message = last_line(&text).unwrap_or_default().to_owned();
                vec![Act::Say(SignInEvent::Refused { message })]
            }
            Heard::Gone(exit) if exit.code == Some(0) => vec![Act::AskWho],
            Heard::Gone(_) => {
                let words = last_line(&self.err).or_else(|| last_line(&self.out));
                let words = words.unwrap_or("Claude Code stopped signing in.");
                vec![failure(&self.agent, words)]
            }
            _ => Vec::new(),
        }
    }

    fn pasted(&mut self, code: &str) -> Vec<Act> {
        vec![Act::Write(format!("{}\n", trim(code)))]
    }
}
