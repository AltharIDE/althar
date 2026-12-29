//! What a session's options are held at, and why its turn failed, as the record says it (packages/runtime/src/sessions/
//! state.ts).

use althar_agents::connection::ConfigOption;
use althar_agents::failures::AgentError;
use althar_agents::json::Texts;
use althar_agents::registry::{Modes, Options};

/// What a select option is set to; none where the session has no such option, or it is a switch.
pub fn option_value<'a>(options: &'a [ConfigOption], id: Option<&str>) -> Option<&'a str> {
    let option = options
        .iter()
        .find(|option| Some(option.id.as_str()) == id)?;
    option.current_value.as_text()
}

/// The options a session of an agent holds at a value for its life (the registry's `options.held`), and, for a role that
/// only reads, its mode option at the reader's mode, so an agent that moves itself out of it is put back.
pub fn held_for(modes: &Modes, options: &Options, reads: bool) -> Texts {
    let mut held = options.held.clone().unwrap_or_default();
    if let Some(reader) = modes.reader.as_ref().filter(|_| reads) {
        held.set(&options.mode, reader.clone());
    }
    held
}

/// Why a turn its agent failed ended, as a class for the record. Any other failure of one is `unknown`.
pub fn error_class_of(error: &AgentError) -> &'static str {
    match error {
        AgentError::RequestFailed(request) => request.failure.as_str(),
        AgentError::Exited(_) => "agent_exited",
        AgentError::TurnInProgress(_) => "turn_in_progress",
        AgentError::StartFailed(_) | AgentError::OptionUnavailable(_) => "unknown",
    }
}
