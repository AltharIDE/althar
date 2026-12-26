//! The kit's marks for the brands the view models name: the models can't reach the kit, so each says its own.

use althar_kit::foundations::brands::Brand;

/// An agent's or a model's maker's mark.
pub fn model_mark(brand: crate::shared::models::catalog::Brand) -> Brand {
    use crate::shared::models::catalog::Brand as From;
    match brand {
        From::Anthropic => Brand::Anthropic,
        From::OpenAI => Brand::OpenAI,
        From::Google => Brand::Google,
        From::Meta => Brand::Meta,
        From::Mistral => Brand::Mistral,
        From::DeepSeek => Brand::DeepSeek,
        From::XAI => Brand::XAI,
        From::Alibaba => Brand::Alibaba,
        From::Moonshot => Brand::Moonshot,
        From::Zai => Brand::Zai,
        From::MiniMax => Brand::MiniMax,
        From::ClaudeCode => Brand::ClaudeCode,
        From::Codex => Brand::Codex,
        From::OpenCode => Brand::OpenCode,
        From::GitHubCopilot => Brand::GitHubCopilot,
        From::Junie => Brand::Junie,
        From::Antigravity => Brand::Antigravity,
    }
}

/// A code host's or a tracker's mark.
pub fn service_mark(brand: crate::shared::words::Brand) -> Brand {
    use crate::shared::words::Brand as From;
    match brand {
        From::GitHub => Brand::GitHub,
        From::GitLab => Brand::GitLab,
        From::Bitbucket => Brand::Bitbucket,
        From::Linear => Brand::Linear,
        From::Jira => Brand::Jira,
        From::Confluence => Brand::Confluence,
        From::Atlassian => Brand::Atlassian,
        From::Trello => Brand::Trello,
        From::ClickUp => Brand::ClickUp,
    }
}
