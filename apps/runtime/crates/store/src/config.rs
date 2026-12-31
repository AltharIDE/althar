//! What the host started the runtime with (`RuntimeConfig`, packages/runtime/src/store/instance/config.ts), as far as
//! what is served needs it.

use althar_kit::files::TaskRoot;
use althar_kit::machine::size::Size;

use crate::artifacts::Artifacts;

/// The runtime's options, as its host gave them.
#[derive(Clone, Debug)]
pub struct Config {
    /// Where tasks' worktrees go, each project's in a folder by its slug.
    pub worktree_root: TaskRoot,
    /// Where pictures, commands' outputs and canvases' files are kept.
    pub artifacts: Artifacts,
    /// The Althar this is, as the app says it.
    pub app_version: String,
    /// The computer how many agents work at once is worked out from.
    pub machine: Size,
}
