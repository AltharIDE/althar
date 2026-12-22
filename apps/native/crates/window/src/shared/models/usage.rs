//! What a task, or the coordinator's day, used of each account its agents ran on (ADR-084; the renderer's
//! `shared/models/usage.ts`), as the kit's lines: an account named as the plan gauge's peek names it, with its plan, and
//! its own name where the agent has several. An agent that reaches several providers (OpenCode) has a line for each its
//! turns ran on, named as the agent names the provider: OpenCode Zen.
//!
//! Whether Outputs' Usage is open is the person's, kept by this window across launches for every task alike, as the
//! board keeps its folded lanes: closed until they open it, then open on every task until they close it (`althar.usage`).

use althar_contract::{AccountStatusProviderPays, AccountUse};

use super::agents::brand_of;
use super::catalog::Brand;
use super::model_names::ModelNames;
use crate::state::Saved;

fn plan_word(plan: &str) -> String {
    let mut chars = plan.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// An account as its line names it: Claude Code Max, or Codex · Work where the agent has several.
pub fn account_words(use_: &AccountUse) -> String {
    let agent = match &use_.plan {
        None => use_.agent_name.clone(),
        Some(plan) => format!("{} {}", use_.agent_name, plan_word(plan)),
    };
    if use_.several {
        format!("{agent} · {}", use_.account_name)
    } else {
        agent
    }
}

/// Providers as they are named, where none of the agent's models listed says: a model dropped from its list still reads
/// as a name.
fn provider_named(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "opencode" => "OpenCode Zen",
        "opencode-go" => "OpenCode Go",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "google" => "Google",
        "github-copilot" => "GitHub Copilot",
        "openrouter" => "OpenRouter",
        "xai" => "xAI",
        "deepseek" => "DeepSeek",
        "moonshotai" => "Moonshot AI",
        "mistral" => "Mistral",
        "zai" => "Z.ai",
        _ => return None,
    })
}

/// A provider's line as it is named: OpenCode Zen, a provider of the agent's own; OpenCode · OpenAI, another's; with the
/// account's own name where the agent has several.
pub fn provider_words(use_: &AccountUse, provider: &str, names: Option<&ModelNames>) -> String {
    let named = names.map(|names| {
        names.provider(
            Some(&use_.agent_id),
            use_.models.first().map(String::as_str),
            provider,
        )
    });
    let name = match named {
        Some(named) if named != provider => named,
        _ => provider_named(provider).map_or_else(|| provider.to_owned(), str::to_owned),
    };
    let line = if name
        .to_lowercase()
        .starts_with(&use_.agent_name.to_lowercase())
    {
        name
    } else {
        format!("{} · {name}", use_.agent_name)
    };
    if use_.several {
        format!("{line} · {}", use_.account_name)
    } else {
        line
    }
}

/// One account's line, as the kit's Usage draws it.
// kit: outputs/UsageLine once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageLine {
    pub id: String,
    pub name: String,
    pub mark: Option<Brand>,
    /// It is on a plan, rather than paid per use.
    pub by_plan: bool,
    /// What a plan's account took, as a share of its week.
    pub took: Option<f64>,
    /// What a key's account spent, in dollars.
    pub spent: Option<f64>,
    pub estimated: bool,
    pub models: Vec<String>,
    pub tokens: f64,
    /// Several models on one account, its helpers' among them: each one's tokens.
    pub by_model: Option<Vec<(String, f64)>>,
    pub why: Option<String>,
}

/// The kit's lines, from what a snapshot says each account was used, and each provider of an agent that reaches several.
pub fn usage_lines(usage: Option<&[AccountUse]>, names: &ModelNames) -> Vec<UsageLine> {
    usage
        .unwrap_or_default()
        .iter()
        .map(|use_| {
            let paid_by_plan = use_.paid_by == AccountStatusProviderPays::Plan;
            UsageLine {
                id: match &use_.provider {
                    None => use_.account_id.clone(),
                    Some(provider) => format!("{}:{provider}", use_.account_id),
                },
                name: match &use_.provider {
                    None => account_words(use_),
                    Some(provider) => provider_words(use_, provider, Some(names)),
                },
                mark: brand_of(&use_.agent_id),
                by_plan: paid_by_plan,
                took: paid_by_plan
                    .then(|| use_.took.map(|took| took.get()))
                    .flatten(),
                spent: (!paid_by_plan)
                    .then(|| use_.spent.map(|spent| spent.get()))
                    .flatten(),
                estimated: use_.estimated,
                models: use_
                    .models
                    .iter()
                    .map(|model| names.model(Some(&use_.agent_id), Some(model), None).name)
                    .collect(),
                tokens: use_.tokens.get(),
                by_model: use_.by_model.as_ref().map(|by_model| {
                    by_model
                        .iter()
                        .map(|one| {
                            (
                                names
                                    .model(Some(&use_.agent_id), Some(&one.model), None)
                                    .name,
                                one.tokens.get(),
                            )
                        })
                        .collect()
                }),
                why: use_.why.clone(),
            }
        })
        .collect()
}

const STORED: &str = "althar.usage";

/// Whether Outputs' Usage is open: what storage holds.
pub fn usage_open(saved: &Saved) -> bool {
    saved.get(STORED).as_deref() == Some("open")
}

/// Keeps what the person chooses next: open, or closed (nothing kept).
pub fn set_usage_open(saved: &Saved, open: bool) {
    if open {
        saved.set(STORED, "open");
    } else {
        saved.remove(STORED);
    }
}
