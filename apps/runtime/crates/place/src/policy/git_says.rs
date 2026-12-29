//! What git says to the push guard's questions (packages/runtime/src/policy/rules/pushGuard.ts), from a thread that may
//! wait: which repository a worktree is of, and where its remotes push.

use std::path::Path;
use std::time::Duration;

use althar_git::Git;
use althar_rules::push_guard;
use tokio::runtime::Handle;

/// How long it has to say it.
const WITHIN: Duration = Duration::from_secs(5);

/// Git, asked from a thread that may wait on `handle`'s runtime: never one that answers the person.
pub struct GitSays {
    pub git: Git,
    pub handle: Handle,
}

impl push_guard::Git for GitSays {
    fn says(&self, repository: &str, args: &[&str]) -> Option<String> {
        let said = self.git.git_within(WITHIN, Path::new(repository), args);
        self.handle.block_on(said).ok()
    }
}
