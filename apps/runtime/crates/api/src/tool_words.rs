//! What is said where one of the person's servers or skills is refused (`codeWords`,
//! packages/contracts/src/versions/errorWords.ts).

use althar_kit::errors::{ErrorCode as Code, ServerRefusedWhy, SkillRefusedWhy};
use althar_words::args::Server;
use althar_words::words;

/// The words of such a code; none for any other, or one that is said otherwise.
pub fn code_words(code: &Code) -> Option<String> {
    let work = &words().errors.work;
    match code {
        Code::SkillRefused { why, source } => match why {
            SkillRefusedWhy::Off => Some(work.skill_refused.off.to_owned()),
            SkillRefusedWhy::NotGithub => {
                let source = source.as_deref().unwrap_or_default();
                Some(work.skill_refused.not_github(source))
            }
            SkillRefusedWhy::Unknown => None,
        },
        Code::ServerRefused { why, name, agents } => {
            let agents: Vec<&str> = agents.iter().flatten().map(String::as_str).collect();
            let of = &Server {
                name: name.as_deref().unwrap_or_default(),
                agents: &agents,
            };
            let table = &work.server_refused;
            Some(match why {
                ServerRefusedWhy::NotRead => table.not_read(),
                ServerRefusedWhy::NotInRepository => table.not_in_repository(of),
                ServerRefusedWhy::NotHad => table.not_had(of),
                ServerRefusedWhy::NoAgent => table.no_agent(),
                ServerRefusedWhy::BadName => table.bad_name(),
                ServerRefusedWhy::Althar => table.althar(),
                ServerRefusedWhy::Nowhere => table.nowhere(),
                ServerRefusedWhy::Both => table.both(),
                ServerRefusedWhy::Scheme => table.scheme(),
                ServerRefusedWhy::Arguments => table.arguments(),
                ServerRefusedWhy::Variables => table.variables(),
                ServerRefusedWhy::Headers => table.headers(),
                ServerRefusedWhy::BadVariable => table.bad_variable(of),
                ServerRefusedWhy::BadHeader => table.bad_header(of),
                ServerRefusedWhy::Taken => table.taken(of),
                // What wasn't changed says why in its own words.
                ServerRefusedWhy::Unchanged | ServerRefusedWhy::Unknown => return None,
            })
        }
        _ => None,
    }
}
