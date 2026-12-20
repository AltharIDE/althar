//! Which mark stands for a lab or a source (`brands/resolve.ts`): pure lookups, kept apart from the components that
//! draw marks. A consumer resolves its data with these and hands components a [`Brand`].

use super::Brand;
use crate::foundations::vocabulary::{Lab, SourceKind};

/// The mark a lab's models carry: the model family's own where it has one (Claude, Gemini, Qwen), the lab's otherwise.
pub fn lab_brand(lab: Lab) -> Brand {
    match lab {
        Lab::Anthropic => Brand::Anthropic,
        Lab::OpenAI => Brand::OpenAI,
        Lab::Google => Brand::Google,
        Lab::Meta => Brand::Meta,
        Lab::Mistral => Brand::Mistral,
        Lab::DeepSeek => Brand::DeepSeek,
        Lab::XAI => Brand::XAI,
        Lab::Alibaba => Brand::Alibaba,
        Lab::Moonshot => Brand::Moonshot,
        Lab::Zai => Brand::Zai,
        Lab::MiniMax => Brand::MiniMax,
        Lab::Cohere => Brand::Cohere,
        Lab::Microsoft => Brand::Microsoft,
        Lab::Amazon => Brand::Amazon,
        Lab::Nvidia => Brand::Nvidia,
        Lab::IBM => Brand::IBM,
        Lab::Perplexity => Brand::Perplexity,
        Lab::AI21 => Brand::AI21,
        Lab::Baidu => Brand::Baidu,
        Lab::ByteDance => Brand::ByteDance,
        Lab::Tencent => Brand::Tencent,
        Lab::StepFun => Brand::StepFun,
        Lab::HuggingFace => Brand::HuggingFace,
        Lab::Ai2 => Brand::Ai2,
        Lab::Liquid => Brand::Liquid,
        Lab::Reka => Brand::Reka,
        Lab::NousResearch => Brand::NousResearch,
        Lab::Inflection => Brand::Inflection,
    }
}

/// The brand a source is drawn with, or none for one that has none.
pub fn source_brand(kind: SourceKind) -> Option<Brand> {
    match kind {
        SourceKind::GitHub => Some(Brand::GitHub),
        SourceKind::GitLab => Some(Brand::GitLab),
        SourceKind::Bitbucket => Some(Brand::Bitbucket),
        SourceKind::Linear => Some(Brand::Linear),
        SourceKind::Jira => Some(Brand::Jira),
        SourceKind::Confluence => Some(Brand::Confluence),
        SourceKind::Trello => Some(Brand::Trello),
        SourceKind::ClickUp => Some(Brand::ClickUp),
        SourceKind::Opsgenie => Some(Brand::Opsgenie),
        SourceKind::Statuspage => Some(Brand::Statuspage),
        SourceKind::Loom => Some(Brand::Loom),
        SourceKind::Ci => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{lab_brand, source_brand};
    use crate::foundations::{
        brands::Brand,
        vocabulary::{Lab, SourceKind},
    };

    /// Every lab's mark is the brand of the same name, as the web's switch maps them.
    #[test]
    fn a_lab_carries_its_own_mark() {
        for lab in Lab::ALL {
            assert_eq!(lab_brand(lab).as_str(), lab.as_str());
        }
    }

    #[test]
    fn every_source_but_ci_has_a_mark() {
        for kind in SourceKind::ALL {
            match source_brand(kind) {
                Some(brand) => assert_eq!(brand.as_str(), kind.as_str()),
                None => assert_eq!(kind, SourceKind::Ci),
            }
        }
        assert_eq!(source_brand(SourceKind::GitHub), Some(Brand::GitHub));
    }
}
