//! What an agent hears when one of its tools fails: the runtime's own words for it, never only the kind of error, so it
//! can act on the reason or tell the person (packages/runtime/src/store/tools/toolRefusal.ts, and `defineTool`'s own part
//! of it). Whatever the words, what looks like a credential is out of them before they leave here.

use althar_rt_store::ActError;
use althar_rt_store::redact::{redact, redact_credentials};

use crate::catalog::{Failed, Tool};

const COULD_NOT: &str = "Althar could not do that";
/// What the runtime's words say of an error they have none for.
const NO_WORDS: &str = "Althar's runtime couldn't do that";

/// Why a tool's call didn't do what it was asked.
#[derive(Clone, Debug)]
pub enum Failure {
    /// The tool refused, in words of its own.
    Refused(String),
    /// Something it called on failed.
    Failed(Fault),
    /// Something broke that nothing expected to: said to the log alone.
    Died(String),
}

/// What failed under a tool's call, as far as its words go.
#[derive(Clone, Debug, Default)]
pub struct Fault {
    /// What kind of error it is, for the log.
    pub kind: String,
    /// The runtime's words for it, where it has any (`words`, packages/runtime/src/store/words/words.ts).
    pub words: Option<String>,
    /// The error's own message, where it carries one.
    pub message: Option<String>,
    /// It is a service's answer to what the agent asked, a refusal in all but name.
    pub answered: bool,
}

impl Fault {
    /// An error with no words but its own message.
    pub fn of(kind: &str, message: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            message: Some(message.to_owned()),
            ..Self::default()
        }
    }

    /// It as a refusal, where what `did` it says itself what didn't happen, whichever tool called on it.
    pub fn refusal(&self, did: &str) -> Failure {
        Failure::Refused(redact_credentials(&worded(self, did)))
    }
}

/// How what failed under a tool is worded: the runtime's words for its errors, which the layer above every tool has.
#[derive(Clone, Copy)]
pub struct Says(pub fn(ActError) -> Fault);

impl Says {
    /// A call that failed so.
    pub fn failed(self, error: impl Into<ActError>) -> Failure {
        Failure::Failed((self.0)(error.into()))
    }
}

/// A sentence, with its full stop.
pub fn sentence(words: &str) -> String {
    if words.ends_with(['.', '!', '?', '…']) {
        words.to_owned()
    } else {
        format!("{words}.")
    }
}

/// Why it failed, in a sentence for the agent: the runtime's words, else the error's own, else that the log has it.
fn worded(fault: &Fault, did: &str) -> String {
    if let Some(words) = (fault.words.as_ref()).filter(|words| !words.starts_with(NO_WORDS)) {
        return words.clone();
    }
    let own = fault.message.as_deref().map(althar_kit::js::trim);
    match own.filter(|own| !own.is_empty()) {
        Some(own) => {
            let own = sentence(&redact(own));
            format!("{did}: {own} Try again, or tell the person.")
        }
        None => format!("{did}, and what it did is in its log. Try again, or tell the person."),
    }
}

/// The same, as the tool says it where it has a way of its own.
fn worded_by(fault: &Fault, failed: Option<&Failed>) -> String {
    let words = |did| redact_credentials(&worded(fault, did));
    let Some(failed) = failed else {
        return words(COULD_NOT);
    };
    if let Some(always) = &failed.always {
        let own = (fault.message.clone())
            .filter(|said| failed.own && !althar_kit::js::trim(said).is_empty());
        return own.unwrap_or_else(|| always.clone());
    }
    let said = words(failed.did.as_deref().unwrap_or(COULD_NOT));
    match &failed.after {
        Some(after) if !said.starts_with(COULD_NOT) => format!("{after}{said}"),
        _ => said,
    }
}

impl Failure {
    /// What the agent is told of it, of a call to `tool`; what isn't a refusal is in the log too, in those words, never the
    /// error itself, which can carry a service's body or a header.
    pub fn told(&self, tool: &Tool) -> String {
        match self {
            Self::Refused(words) => redact_credentials(words),
            Self::Failed(fault) => {
                let said = redact_credentials(&worded_by(fault, tool.failed.as_ref()));
                logged(tool, &fault.kind, &said, fault.answered);
                said
            }
            Self::Died(message) => {
                let said = if message.is_empty() {
                    worded(&Fault::default(), COULD_NOT)
                } else {
                    message.clone()
                };
                logged(tool, "Error", &said, false);
                worded(&Fault::default(), COULD_NOT)
            }
        }
    }

    /// What an agent is told of it where no tool of its own failed: what is read before any of them runs.
    pub(crate) fn told_before(&self) -> String {
        match self {
            Self::Refused(words) => redact_credentials(words),
            Self::Failed(fault) => redact_credentials(&worded(fault, COULD_NOT)),
            Self::Died(_) => worded(&Fault::default(), COULD_NOT),
        }
    }

    /// The error's own words, where the protocol answers with them rather than a tool.
    pub(crate) fn message(&self) -> String {
        let message = match self {
            Self::Refused(words) | Self::Died(words) => words.as_str(),
            Self::Failed(fault) => fault.message.as_deref().unwrap_or("Internal error"),
        };
        redact(message)
    }
}

/// A tool's failure in the log. A service's answer goes at info, so an agent's probing doesn't fill a report's last
/// errors; anything else at warning.
fn logged(tool: &Tool, kind: &str, said: &str, answered: bool) {
    let (name, said) = (tool.name.as_str(), redact(said));
    if answered {
        tracing::info!(
            tool = name,
            error = kind,
            "Althar's tool {name} did not succeed: {said}"
        );
    } else {
        tracing::warn!(
            tool = name,
            error = kind,
            "Althar's tool {name} did not succeed: {said}"
        );
    }
}
