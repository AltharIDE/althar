//! Who makes a model, and which model it is, whichever agent offers it (packages/runtime/src/agents/models/modelMaker.ts).

use althar_agents::registry::Agent;
use althar_kit::js::{is_space, pattern::patterns};

use super::facts::ModelFact;
use super::names::{Named, known_model_name, tail_of};

/// Which model it is, whichever agent offers it: Codex's `gpt-6.2-sol` and OpenCode Go's are one. The list's id where it
/// knows the model, else its name as people know it, without what sets the same name apart in spelling ("GPT-6.2-Sol").
pub fn model_key(fact: Option<&ModelFact>, agent: Named<'_>, model: Named<'_>) -> String {
    if let Some(fact) = fact {
        return fact.slug.clone();
    }
    let mut name = known_model_name(agent, model).to_lowercase();
    name.retain(|character| !is_space(character) && character != '_' && character != '-');
    name
}

/// Makers by the first part of the list's ids.
const MAKERS: [(&str, &str); 11] = [
    ("anthropic", "Anthropic"),
    ("openai", "OpenAI"),
    ("google", "Google"),
    ("z-ai", "Z.ai"),
    ("deepseek", "DeepSeek"),
    ("x-ai", "xAI"),
    ("moonshotai", "Moonshot"),
    ("qwen", "Alibaba"),
    ("mistralai", "Mistral"),
    ("minimax", "MiniMax"),
    ("meta-llama", "Meta"),
];

patterns! {
    CLAUDE = new(r"\bclaude[- ]");
    OPENAI = new(r"\b(gpt[- ]|codex\b|o[1-9]\b)");
    GEMINI = new(r"\bgemini[- ]");
    DEEPSEEK = new(r"\bdeepseek[- ]");
    GLM = new(r"\bglm[- ]");
    KIMI = new(r"\bkimi[- ]");
}

/// Who makes a model: the maker the list's id names, else, for a model the list doesn't know, its agent's own (where the
/// agent runs one maker's models alone) or what its name says.
pub fn maker_of(
    fact: Option<&ModelFact>,
    agent: Option<&Agent>,
    model: Option<Named<'_>>,
) -> Option<String> {
    if let Some(fact) = fact {
        // One with no maker before its name is read as the TypeScript does: by all but its last letter.
        let prefix = match fact.slug.split_once('/') {
            Some((prefix, _)) => prefix,
            None => fact
                .slug
                .char_indices()
                .next_back()
                .map_or("", |(at, _)| &fact.slug[..at]),
        };
        let known = MAKERS.iter().find(|(id, _)| *id == prefix);
        return match known {
            Some((_, name)) => Some((*name).to_owned()),
            None if prefix.is_empty() => None,
            None => Some(crate::agents::accounts::limits::words::capitalized(prefix)),
        };
    }
    if let Some(own) = agent.and_then(|agent| agent.strategy.maker.clone()) {
        return Some(own);
    }
    // Who makes it still matters when the list has no entry for a newly offered model. Provider prefixes (opencode-go)
    // aren't makers.
    let (tail, name) = model.map_or(("", ""), |model| (tail_of(model.id), model.name));
    let name = format!("{tail} {name}").to_lowercase();
    let says = [
        (&CLAUDE, "Anthropic"),
        (&OPENAI, "OpenAI"),
        (&GEMINI, "Google"),
        (&DEEPSEEK, "DeepSeek"),
        (&GLM, "Z.ai"),
        (&KIMI, "Moonshot"),
    ];
    let said = says.into_iter().find(|(pattern, _)| pattern.test(&name));
    said.map(|(_, maker)| maker.to_owned())
}
