//! `foundations/codeHost.ts`: where a change's pull request lives.

use gpui_kit::SharedString;

use super::brands::Brand;

/// Where a change's pull request lives: its name, for words, and its mark when Althar has one.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeHost {
    /// GitHub, GitLab, a self-hosted Gitea.
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
}
