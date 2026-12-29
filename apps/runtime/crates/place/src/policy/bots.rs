//! The bots a project's leads may hear (packages/runtime/src/connections/codeHosts/reviewerBots.ts): the review and triage
//! agents teams put in their pipelines, which Althar recognises by their accounts. The person trusts each one alone, in the
//! project's settings; none is trusted unless they did.

use althar_kit::js::trim;

/// The review and triage agents Althar knows by their accounts, and what each is called.
const KNOWN: [(&str, &str); 17] = [
    ("coderabbitai[bot]", "CodeRabbit"),
    ("copilot-pull-request-reviewer[bot]", "Copilot"),
    ("claude[bot]", "Claude"),
    ("chatgpt-codex-connector[bot]", "Codex"),
    ("cursor[bot]", "Cursor Bugbot"),
    ("gemini-code-assist[bot]", "Gemini Code Assist"),
    ("greptile-apps[bot]", "Greptile"),
    ("sourcery-ai[bot]", "Sourcery"),
    ("qodo-merge-pro[bot]", "Qodo"),
    ("qodo-merge[bot]", "Qodo"),
    ("codiumai-pr-agent-pro[bot]", "Qodo"),
    ("ellipsis-dev[bot]", "Ellipsis"),
    ("korbit-ai[bot]", "Korbit"),
    ("graphite-app[bot]", "Graphite"),
    ("devin-ai-integration[bot]", "Devin"),
    ("bito-code-review[bot]", "Bito"),
    ("amazon-q-developer[bot]", "Amazon Q"),
];

/// A bot's account as kept: in small letters.
pub fn bot_login(login: &str) -> String {
    trim(login).to_lowercase()
}

/// What a bot is called, recognised or not: as Althar knows it, else from its account: `claude-review[bot]` reads Claude
/// review. (One named for an agent is called by its account too, so nothing here asks whether it is one.)
pub fn bot_name(login: &str) -> String {
    let login = bot_login(login);
    if let Some((_, name)) = KNOWN.iter().find(|(known, _)| *known == login) {
        return (*name).to_owned();
    }
    let bare = login.strip_suffix("[bot]").unwrap_or(&login);
    let words = bare.split(['-', '_']).filter(|word| !word.is_empty());
    let said = words.collect::<Vec<_>>().join(" ");
    let mut letters = said.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => login,
    }
}

/// The bots a project trusts, as its rules keep them: by their accounts, each once.
pub fn kept_bots(logins: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(logins.len());
    for login in logins.iter().map(|login| bot_login(login)) {
        if !login.is_empty() && !kept.contains(&login) {
            kept.push(login);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_is_called_by_what_it_is_known_as_or_its_account() {
        assert_eq!(bot_name(" CodeRabbitAI[bot] "), "CodeRabbit");
        assert_eq!(bot_name("claude-review[bot]"), "Claude review");
        assert_eq!(bot_name("-size__limit-[bot]"), "Size limit");
        assert_eq!(bot_name("[bot]"), "[bot]");
        assert_eq!(bot_name("maya"), "Maya");
    }

    #[test]
    fn a_projects_bots_are_kept_each_once() {
        let given = ["Claude[bot]", " ", "claude[bot] ", "cursor[bot]"].map(String::from);
        assert_eq!(kept_bots(&given), ["claude[bot]", "cursor[bot]"]);
    }
}
