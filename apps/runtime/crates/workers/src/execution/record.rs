//! What the workspace keeps of a task's folder open on a worker, to take it up again after a restart (`FolderRecord`,
//! packages/runtime/src/api/workerWorkspace/execution.ts), as text in its ledger. Every release reads it by the same keys: its
//! folder's id under `workspaceId`, and the workspace's own tree under `home`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::folder::GitState;
use crate::folder::canvases::Digests;
use crate::runs::checkout::is_object_id;

/// Where a repository's folder stood as the workspace last took of it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Base {
    head: String,
    tree: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    home: Option<String>,
}

/// What a sync was taking in as the workspace went, kept as it started writing.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Pending {
    pub head: String,
    pub tree: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredEntry {
    worktree: String,
    directory: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace_id: Option<String>,
    base: Base,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<Pending>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settled: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    project_id: String,
    workspace_id: String,
    entries: Vec<StoredEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    canvases: Option<Digests>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    let_go: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pushed: Option<bool>,
}

/// A repository of a task's folder kept on a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its worktree here.
    pub worktree: String,
    /// Its folder there, beneath the task's.
    pub directory: String,
    /// Its id there, in a set of several.
    pub folder_id: Option<String>,
    pub base: GitState,
    pub pending: Option<Pending>,
    /// Its last changes were kept beside its checkout as its worker came back without the folder: none to ask for.
    pub settled: bool,
}

/// A task's folder kept on a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderRecord {
    pub project_id: String,
    pub folder_id: String,
    pub entries: Vec<Entry>,
    /// The canvases above a repository set's repositories as the workspace and its worker last agreed on them, each by its digest.
    pub canvases: Option<Digests>,
    /// Let go while its worker was away: its run owes a stop. As the worker comes back it is stopped there, not taken up.
    pub let_go: bool,
    /// All of its work was pushed, as the workspace last knew it.
    pub pushed: bool,
}

impl FolderRecord {
    /// As the ledger keeps it.
    pub fn stored(&self) -> String {
        let entries = self.entries.iter().map(|entry| StoredEntry {
            worktree: entry.worktree.clone(),
            directory: entry.directory.clone(),
            workspace_id: entry.folder_id.clone(),
            base: Base {
                head: entry.base.head.clone(),
                tree: entry.base.tree.clone(),
                home: entry.base.workspace.clone(),
            },
            pending: entry.pending.clone(),
            settled: entry.settled.then_some(true),
        });
        let stored = Stored {
            project_id: self.project_id.clone(),
            workspace_id: self.folder_id.clone(),
            entries: entries.collect(),
            canvases: self.canvases.clone(),
            let_go: self.let_go.then_some(true),
            pushed: self.pushed.then_some(true),
        };
        // Texts and flags alone, which JSON always has a way to write.
        serde_json::to_string(&stored).unwrap_or_default()
    }

    /// Read back: none where it isn't one.
    pub fn read(text: &str) -> Option<Self> {
        let stored: Stored = serde_json::from_str(text).ok()?;
        let is_one = |entry: &StoredEntry| {
            let pending = entry.pending.iter();
            let mut pending = pending.flat_map(|one| [&one.head, &one.tree]);
            Path::new(&entry.worktree).is_absolute()
                && is_object_id(&entry.base.head)
                && is_object_id(&entry.base.tree)
                && entry.base.home.as_deref().is_none_or(is_object_id)
                && pending.all(|id| is_object_id(id))
        };
        if stored.entries.is_empty() || !stored.entries.iter().all(is_one) {
            return None;
        }
        let entries = stored.entries.into_iter().map(|entry| Entry {
            worktree: entry.worktree,
            directory: entry.directory,
            folder_id: entry.workspace_id,
            base: GitState {
                head: entry.base.head,
                tree: entry.base.tree,
                workspace: entry.base.home,
            },
            pending: entry.pending,
            settled: entry.settled == Some(true),
        });
        Some(Self {
            project_id: stored.project_id,
            folder_id: stored.workspace_id,
            entries: entries.collect(),
            canvases: stored.canvases,
            let_go: stored.let_go == Some(true),
            pushed: stored.pushed == Some(true),
        })
    }

    /// Whether a worktree is one of its repositories'.
    pub fn has(&self, worktree: &str) -> bool {
        self.entries.iter().any(|entry| entry.worktree == worktree)
    }

    /// Whether all of its worktrees are here.
    pub fn is_here(&self) -> bool {
        let mut entries = self.entries.iter();
        entries.all(|entry| Path::new(&entry.worktree).exists())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// As the TypeScript writes one.
    const KEPT: &str = r#"{"projectId":"proj_1","entries":[{"worktree":"/w/api","directory":"api","workspaceId":"ws_1","base":{"head":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","tree":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","home":"cccccccccccccccccccccccccccccccccccccccc"}}],"canvases":{"a.html":"d1"},"letGo":true,"workspaceId":"ws_1"}"#;

    #[test]
    fn it_is_kept_as_every_release_reads_it() {
        let read = FolderRecord::read(KEPT).unwrap();
        assert_eq!(read.folder_id, "ws_1");
        assert_eq!(
            read.entries[0].base.workspace.as_deref(),
            Some(&*"c".repeat(40))
        );
        assert!(read.let_go && !read.pushed);
        let written: serde_json::Value = serde_json::from_str(&read.stored()).unwrap();
        assert_eq!(
            written,
            serde_json::from_str::<serde_json::Value>(KEPT).unwrap()
        );
    }

    #[test]
    fn what_isnt_one_is_none() {
        let not = [
            ("\"/w/api\"", "\"w/api\""),
            ("aaaaaaaa", "zzzzzzzz"),
            ("cccccccc\"", "\""),
            ("\"projectId\":\"proj_1\",", ""),
        ];
        for (was, is) in not {
            assert_eq!(FolderRecord::read(&KEPT.replacen(was, is, 1)), None, "{is}");
        }
        assert_eq!(FolderRecord::read(""), None);
        assert_eq!(
            FolderRecord::read(r#"{"projectId":"p","workspaceId":"w","entries":[]}"#),
            None
        );
    }
}
