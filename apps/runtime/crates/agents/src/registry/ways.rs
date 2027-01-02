//! The ways of working something out that an entry may name, each in the module of what it works out: an agent's own, by
//! the name the TypeScript's function has, so an entry written there with one the Rust hasn't fails to be read.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One answer whatever is asked, or a way of working it out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Said<Way> {
    Always { always: Value },
    Way(Way),
}

macro_rules! ways {
    ($($(#[$about:meta])* $visible:vis enum $name:ident { $($way:ident),+ $(,)? })*) => {
        $(
            $(#[$about])*
            #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
            #[serde(rename_all = "camelCase")]
            #[allow(missing_docs, reason = "each is the TypeScript's function of that name")]
            $visible enum $name { $($way),+ }
        )*
    };
}

ways! {
    /// Whether a failed command says the agent's own server didn't start in time.
    pub(super) enum NotStarted { Opencode }
    /// `_meta` on `session/new`.
    pub(super) enum SessionMeta { ClaudeCode }
    /// Whether a contained reader stays in its sandbox.
    pub(super) enum Contains { ClaudeSandboxStarts }
    /// What holds a session's shell commands.
    pub(super) enum Holds { ClaudeHolds }
    /// What a session waits for.
    pub(super) enum Ready { ClaudeCode }
    /// Why the program Althar brings can't run.
    pub(super) enum Program { ClaudeCode, Codex }
    /// Where a session's shell is.
    pub(super) enum ShellFolder { ClaudeShellFolder }
    /// What keeps the person's own MCP servers out.
    pub(super) enum WithoutOwnTools { CodexWithoutOwnTools, Opencode }
    /// Where skills are found.
    pub(super) enum SkillFolders { Opencode }
    /// Where the person keeps skills.
    pub(super) enum SkillsKeptIn { ClaudeCode, Codex }
    /// A session's own environment.
    pub(super) enum SessionEnv { Codex, Opencode }
    /// Whether a status command was refused by an older version.
    pub(super) enum StatusRejected { Opencode }
    /// Whether it is signed in.
    pub(super) enum ReadSignIn { LoggedInField, Codex, Opencode, Grok, Kimi }
    /// How a sign-in is paid for.
    pub(super) enum PaidByOf { ClaudePaidBy, Codex, Grok }
    /// When a sign-in ends.
    pub(super) enum EndsAt { ClaudeEndsAt }
    /// The providers signed in to.
    pub(super) enum ReadProviders { OpenCodeProviders }
    /// The provider a model goes through.
    pub(super) enum ProviderOf { Opencode }
    /// A provider's name.
    pub(super) enum ProviderName { OpenCodeProviderName }
    /// What an environment adds so a session finds the skills chosen for it.
    pub enum SkillsEnv { CopilotDirect, Opencode }
    /// What an environment adds for the lead of a review.
    pub(super) enum ReviewingEnv { CodexReviewing, OpenCodeReviewing }
    /// The copy that ships with Althar.
    pub(super) enum Bundled { ClaudeCode, Codex }
    /// Whether a copy of the person's own can be driven.
    pub(super) enum Fits { ClaudeFits, CodexFits }
    /// An agent's own log of a session.
    pub(super) enum SessionLog { Codex }
}
