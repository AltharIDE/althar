//! The terminal: what a typed line asks for (apps/cli/src/terminal/input.ts), and what goes out, a write at a time.

use althar_kit::js;
use tokio::io::AsyncWriteExt as _;
use tokio::sync::Mutex;

use crate::failure::Failure;

/// What may be typed to the command line's own task.
pub const HELP: &str = "Type to talk to the agent; it reads your message when its turn ends.
  /interrupt <text>        stop the turn, and say this first
  /model <id>              change the model from the next turn; the session carries on
  /agent <id> [model]      hand the task to another agent: claude-code, codex, opencode
  /allow [reason]          answer the permission waiting for you
  /reject [reason]
  /stop                    stop the session
  /quit                    stop everything and leave";

/// What a line typed at the prompt asks for. Plain text goes to the agent, after the turn running; a line starting with
/// `/` is a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Say(String),
    Interrupt(String),
    Model(String),
    Agent {
        agent: String,
        model: Option<String>,
    },
    Answer {
        allow: bool,
        reason: Option<String>,
    },
    Stop,
    Quit,
    Help,
    Nothing,
    Unknown(String),
}

/// What a line asks for.
pub fn parse_line(line: &str) -> Action {
    let text = js::trim(line);
    if text.is_empty() {
        return Action::Nothing;
    }
    let Some(command) = text.strip_prefix('/') else {
        return Action::Say(text.to_owned());
    };
    let mut words = words_of(command);
    let command = words.remove(0);
    let unknown = |said: &str| Action::Unknown(said.to_owned());
    match (command, words.as_slice()) {
        ("interrupt" | "i", []) => unknown("Say what to do instead: /interrupt <text>"),
        ("interrupt" | "i", words) => Action::Interrupt(words.join(" ")),
        ("model", [model]) => Action::Model((*model).to_owned()),
        ("model", _) => unknown("Name one model: /model <id>"),
        ("agent", [agent, more @ ..]) if more.len() < 2 => Action::Agent {
            agent: (*agent).to_owned(),
            model: more.first().map(|model| (*model).to_owned()),
        },
        ("agent", _) => unknown("Name the agent: /agent <id> [model]"),
        ("allow" | "reject", reason) => Action::Answer {
            allow: command == "allow",
            reason: (!reason.is_empty()).then(|| reason.join(" ")),
        },
        ("stop", _) => Action::Stop,
        ("quit" | "exit", _) => Action::Quit,
        ("help" | "?", _) => Action::Help,
        _ => Action::Unknown(format!(
            "There is no /{command}. Type /help for the commands."
        )),
    }
}

/// `text.split(/\s+/)` of a text that ends in no space: its first word is empty where it starts with one.
fn words_of(text: &str) -> Vec<&str> {
    let mut words: Vec<&str> = text.split(js::is_space).collect();
    let first = words.remove(0);
    words.retain(|word| !word.is_empty());
    words.insert(0, first);
    words
}

/// A host's and an agent's text is no terminal's: no cursor moves, no clipboard is written, none of C1's controls.
pub fn terminal_text(text: &str) -> String {
    let is_control =
        |one: &char| matches!(one, '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}');
    text.chars().filter(|one| !is_control(one)).collect()
}

/// What is written out, each piece once the last has gone: a slow reader slows what is read for it, rather than having
/// it pile up here.
#[derive(Default)]
pub struct Output(Mutex<()>);

impl Output {
    pub async fn write(&self, text: &str) -> Result<(), Failure> {
        let _turn = self.0.lock().await;
        let mut out = tokio::io::stdout();
        let closed = |_| Failure::said("Terminal output closed.");
        out.write_all(text.as_bytes()).await.map_err(closed)?;
        out.flush().await.map_err(closed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_said_to_the_agent_or_asks_for_something() {
        let said = |line: &str| parse_line(line);
        assert_eq!(said("  "), Action::Nothing);
        assert_eq!(said(" Go on. \r"), Action::Say("Go on.".into()));
        assert_eq!(
            said("/i  stop  that\tnow"),
            Action::Interrupt("stop that now".into())
        );
        assert_eq!(said("/model  o5 "), Action::Model("o5".into()));
        let agent = |agent: &str, model: Option<&str>| Action::Agent {
            agent: agent.into(),
            model: model.map(str::to_owned),
        };
        assert_eq!(said("/agent codex"), agent("codex", None));
        assert_eq!(said("/agent codex o5"), agent("codex", Some("o5")));
        for (line, words) in [
            ("/interrupt", "Say what to do instead: /interrupt <text>"),
            ("/model", "Name one model: /model <id>"),
            ("/model a b", "Name one model: /model <id>"),
            ("/agent", "Name the agent: /agent <id> [model]"),
            ("/agent a b c", "Name the agent: /agent <id> [model]"),
            ("/", "There is no /. Type /help for the commands."),
            ("/ stop", "There is no /. Type /help for the commands."),
            ("/so", "There is no /so. Type /help for the commands."),
        ] {
            assert_eq!(said(line), Action::Unknown(words.into()), "{line}");
        }
        let answer = |allow, reason: Option<&str>| Action::Answer {
            allow,
            reason: reason.map(str::to_owned),
        };
        assert_eq!(said("/reject not  that"), answer(false, Some("not that")));
        assert_eq!(said("/allow"), answer(true, None));
        assert_eq!(
            (said("/stop"), said("/exit"), said("/?")),
            (Action::Stop, Action::Quit, Action::Help)
        );
    }

    #[test]
    fn no_text_moves_the_terminal() {
        let text = "a\u{1b}]52;c;aGk=\u{7}\tb\nc\r\u{9b}2Jd\u{7f} é";
        assert_eq!(terminal_text(text), "a]52;c;aGk=\tb\nc2Jd é");
    }
}
