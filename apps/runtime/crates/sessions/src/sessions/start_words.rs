//! Why an agent couldn't start, in a sentence a person reads, and whether a start that failed may pass if it is made again
//! (`agentSaid`, packages/runtime/src/store/words/words.ts; packages/runtime/src/agents/installs/startAgain.ts).

use std::time::Duration;

use althar_agents::failures::local_cause_of;
use althar_agents::failures::{AgentError, AgentRequestFailed, Failure};
use althar_agents::failures::{
    StartFailure, Told, closing_error_line, closing_failure_of, first_error_line, start_failure_of,
};
use althar_kit::errors::last_line;
use althar_kit::js::patterns;
use althar_rt_store::device::this_device;
use althar_rt_store::redact::redact;

/// An agent whose account is signed out, as a step's call says it: the call itself offers signing in again.
pub const SIGNED_OUT: &str =
    "The agent is signed out. Sign it in again in Settings, then try again.";

/// An agent whose sign-in was there and has ended: the same way on, signing in again.
pub const SIGN_IN_ENDED: &str =
    "Its sign-in has ended. Sign it in again in Settings, then try again.";

/// An agent that answered no more than JSON-RPC's "Internal error": where what it wrote is.
const NO_REASON: &str = "It gave no reason. What it wrote is in Althar’s agents log.";

const HOST_DENIED: &str = "Althar can’t reach this computer from inside its Flatpak sandbox. Give the Flatpak permission to talk to \
    org.freedesktop.Flatpak (flatpak override --user --talk-name=org.freedesktop.Flatpak dev.althar.app), then try again.";

const OLDER_OPENCODE: &str = "OpenCode’s own database was moved on by OpenCode 2, and this OpenCode is 1.x, which can’t open it. Install \
    OpenCode 2 (opencode.ai/v2/docs says how), then try again.";

/// Putting right a copy Althar brings: its install again, whichever way it was installed.
const REINSTALL: &str =
    "Reinstall Althar (in a checkout of Althar, run bun install), then try again.";

patterns! {
    FLATPAK = any_case(r"flatpak|org\.freedesktop\.Flatpak");
    FLATPAK_SPAWN = any_case(r"flatpak-spawn|org\.freedesktop\.Flatpak");
    // OpenCode 1.x on a database OpenCode 2 moved on.
    OPENCODE_MOVED = new(r"no such column: project_id");
    // JSON-RPC's own words for an error that says nothing more.
    BARE_INTERNAL = any_case(r"^\s*internal error:?\s*$");
    ENDS = new(r"[.!?…]$");
    MISSING_WORD = new(r"\bENOENT\b");
}

/// A sentence, with its full stop.
pub fn sentence(words: String) -> String {
    if ENDS.test(&words) {
        words
    } else {
        format!("{words}.")
    }
}

/// An agent that couldn't start where the folder it starts in is gone: deleted by hand, or a Local task's checkout moved.
pub fn folder_gone(path: &str) -> String {
    format!("Its folder isn't there any more: {path}.")
}

/// A start whose agent doesn't list the model it was put on just now, where it listed it lately: an agent's list can come
/// back short for a while, so it is asked again for a while before the work goes elsewhere.
pub fn model_missing(agent: &str, model: &str, within: Duration) -> String {
    let within = while_words(within);
    format!(
        "{agent} doesn't list {model} just now. Asking it again for up to {within} before the work goes to another agent."
    )
}

/// A start whose agent stopped listing its model, and still didn't list it when asked again for a while.
pub fn model_gone(model: &str, within: Duration) -> String {
    let within = while_words(within);
    format!("It stopped listing {model}, and still didn't after {within} of asking again.")
}

/// A while, as a person reads it: `6 minutes`, `90 seconds`.
pub fn while_words(span: Duration) -> String {
    let seconds = (span + Duration::from_millis(500)).as_secs().max(1);
    match seconds {
        60 => "a minute".to_owned(),
        1 => "a second".to_owned(),
        seconds if seconds >= 120 && seconds.is_multiple_of(60) => {
            format!("{} minutes", seconds / 60)
        }
        seconds => format!("{seconds} seconds"),
    }
}

/// An agent that isn't there to start, by the command Althar ran: installing it is the way on.
fn not_installed(command: &str) -> String {
    let command = if command.is_empty() {
        "The agent"
    } else {
        command
    };
    format!(
        "{command} isn't installed, or isn't on {}'s PATH.",
        this_device()
    )
}

/// Why an agent couldn't start or be reached, in one plain line, where it is a class the person can act on; `said` is the
/// agent's own first error line, which the last three classes say too. `bundled` is whether Althar brings its program: whose
/// copy to put right.
fn class_words(failure: StartFailure, command: &str, said: &str, bundled: bool) -> String {
    let said = redact(said);
    match failure {
        StartFailure::NotInstalled => not_installed(command),
        StartFailure::SignedOut => SIGNED_OUT.to_owned(),
        StartFailure::SignInEnded => SIGN_IN_ENDED.to_owned(),
        StartFailure::Unreachable => format!(
            "Its servers can't be reached. Check {}'s connection, then try again.",
            this_device()
        ),
        StartFailure::VersionMismatch => {
            let what = sentence(format!(
                "Its program and what drives it are different versions: {said}"
            ));
            let way_on = if bundled {
                REINSTALL
            } else {
                "Update it, then try again."
            };
            format!("{what} {way_on}")
        }
        StartFailure::Incomplete => {
            let what = sentence(format!("A part of it is missing: {said}"));
            format!("{what} {REINSTALL}")
        }
        StartFailure::Crashed => sentence(format!("It stopped while starting: {said}")),
    }
}

/// The class of one answer an agent gave, such as a spawn's error or a refused request, in words.
fn classed(said: &str, command: &str, auth_required: bool, bundled: bool) -> Option<String> {
    let told = Told {
        auth_required,
        started: false,
    };
    let failure = start_failure_of(said, told)?;
    Some(class_words(
        failure,
        command,
        &first_error_line(said),
        bundled,
    ))
}

/// What an agent's own error says to a person.
pub fn agent_said(error: &AgentError, bundled: bool) -> String {
    match error {
        AgentError::StartFailed(failed) => {
            let (command, reason) = (failed.command.as_str(), failed.reason.as_str());
            // The person's own command, where the sandbox cannot reach the device: what to put right, never "isn't installed".
            if command == "flatpak-spawn" || FLATPAK.test(reason) {
                return HOST_DENIED.to_owned();
            }
            if reason.contains("ENOENT") {
                return not_installed(command);
            }
            classed(reason, command, false, bundled).unwrap_or_else(|| {
                let line = redact(&first_error_line(reason));
                sentence(format!("{command} wouldn't start: {line}"))
            })
        }
        AgentError::Exited(exited) => {
            let stderr = exited.stderr.as_str();
            // A bridge that started and then could not take the command out to the device says so.
            if FLATPAK_SPAWN.test(last_line(stderr)) {
                return HOST_DENIED.to_owned();
            }
            if OPENCODE_MOVED.test(stderr) {
                return OLDER_OPENCODE.to_owned();
            }
            // Its class from its last lines alone, and the line said from them: what it wrote further up, an MCP server's 401 or
            // a hook's "command not found", is no reason it stopped.
            let closing = closing_error_line(stderr);
            if let Some(failure) = closing_failure_of(stderr) {
                return class_words(failure, "", &closing, bundled);
            }
            // A reason on this computer in the error it stopped on is kept in its own words (DEV-285).
            if let Some(local) = local_cause_of(&closing) {
                return sentence(format!("The agent stopped: {}", redact(&local.said)));
            }
            if closing.is_empty() {
                return "The agent stopped.".to_owned();
            }
            sentence(format!("The agent stopped: {}", redact(&closing)))
        }
        AgentError::RequestFailed(failed) => request_said(failed, bundled),
        AgentError::OptionUnavailable(option) => {
            format!("The agent doesn't offer {}.", option.value)
        }
        AgentError::TurnInProgress(_) => "The lead is still on its last turn.".to_owned(),
    }
}

fn request_said(failed: &AgentRequestFailed, bundled: bool) -> String {
    let message = failed.message.as_str();
    // "Internal error" alone is no reason to show, whatever its class: the log keeps the whole answer.
    let bare = BARE_INTERNAL.test(message);
    match failed.failure {
        Failure::AuthRequired => (!bare)
            .then(|| classed(message, "", true, bundled))
            .flatten()
            .unwrap_or_else(|| SIGNED_OUT.to_owned()),
        Failure::UsageLimit => match failed.resets_at.as_deref().unwrap_or_default() {
            "" => "The agent's usage limit is reached.".to_owned(),
            until => format!("The agent's usage limit is reached until {until}."),
        },
        Failure::ContextFull => "The agent's context is full.".to_owned(),
        Failure::SessionLost => "The agent had lost this conversation.".to_owned(),
        // A connection that failed is said as what to look at; a server's own trouble stays in its words.
        Failure::Transient | Failure::InvalidRequest | Failure::Unknown => {
            if bare {
                return NO_REASON.to_owned();
            }
            classed(message, "", false, bundled)
                .unwrap_or_else(|| sentence(redact(&first_error_line(message))))
        }
    }
}

/// Whether a start that failed may pass if it is made again, afresh: its adapter or its agent stopped on the way, it
/// crashed, or it failed for a reason that is no class the person can act on. Not where it is signed out, isn't installed,
/// is out of usage, or refused what it was asked, nor where the network is in the way, which a second start meets as well.
pub fn starts_again(error: &AgentError) -> bool {
    let passes =
        |failure: Option<StartFailure>| matches!(failure, None | Some(StartFailure::Crashed));
    match error {
        AgentError::Exited(exited) => passes(closing_failure_of(&exited.stderr)),
        AgentError::RequestFailed(failed) => {
            matches!(failed.failure, Failure::Unknown | Failure::Transient)
                && passes(start_failure_of(&failed.message, Told::default()))
        }
        AgentError::StartFailed(failed) => {
            passes(start_failure_of(&failed.reason, Told::default()))
                && !MISSING_WORD.test(&failed.reason)
        }
        AgentError::OptionUnavailable(_) | AgentError::TurnInProgress(_) => false,
    }
}
