//! What is said where an agent, one of its accounts or a connection of the person's own is refused (`codeWords`,
//! packages/contracts/src/versions/errorWords.ts).

use althar_kit::errors::{AccountRefusal, AgentConnectionRefusedWhy, ErrorCode as Code};
use althar_words::words;

/// The words of such a code; none for any other, or one that is said otherwise.
pub fn code_words(code: &Code) -> Option<String> {
    let errors = words().errors;
    let said = match code {
        Code::UnknownAgent { agent_id } => {
            return Some(errors.general.codes.unknown_agent(agent_id));
        }
        Code::AccountRefused { why } => {
            let table = &errors.host.account_refused;
            match why {
                AccountRefusal::NoRoom => table.no_room,
                AccountRefusal::NotAFolder => table.not_a_folder,
                AccountRefusal::Usual => table.usual,
                AccountRefusal::Taken => table.taken,
                AccountRefusal::NoName => table.no_name,
                AccountRefusal::One => table.one,
                AccountRefusal::NoTerminal => table.no_terminal,
                AccountRefusal::Host => table.host,
                AccountRefusal::NoSignOut => table.no_sign_out,
                AccountRefusal::Unknown => return None,
            }
        }
        // One about to be removed names the workspace's computer, where its sign-in may stay: said by what refused it.
        Code::SignOutFailed {
            line: Some(line),
            staying: true,
        } => return Some(errors.general.codes.sign_out_failed(line)),
        Code::AgentConnectionRefused { why } => {
            let table = &errors.workspace.agent_connection_refused;
            match why {
                AgentConnectionRefusedWhy::Active => table.active,
                AgentConnectionRefusedWhy::Unsaved => table.unsaved,
                AgentConnectionRefusedWhy::Unsupported => table.unsupported,
                AgentConnectionRefusedWhy::Invalid => table.invalid,
                AgentConnectionRefusedWhy::Shell => table.shell,
                AgentConnectionRefusedWhy::Modes => table.modes,
                AgentConnectionRefusedWhy::Checking => table.checking,
                AgentConnectionRefusedWhy::NotSaved => table.not_saved,
                // The catalog's own words for it.
                AgentConnectionRefusedWhy::Blocked | AgentConnectionRefusedWhy::Unknown => {
                    return None;
                }
            }
        }
        _ => return None,
    };
    Some(said.to_owned())
}
