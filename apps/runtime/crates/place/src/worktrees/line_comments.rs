//! The comments the person made on lines of a task's diff, each where its lines are now
//! (`lineCommentsOf`, packages/runtime/src/connections/codeHosts/lineComments.ts). Sent with a message, each is kept on the
//! person's message with the files of its worktree as they were then, a tree git keeps. Read back, its first line is
//! carried from that tree to the worktree as it is, so the Changes view shows it under the line it means; and once a commit
//! since changed its lines, it is addressed. What isn't committed yet doesn't address it.
//!
//! Read from the store ([`comments_rows`]) and git ([`comments_now`]) when asked for, never kept.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_git::Git;
use althar_rt_store::reads::{ReadError, rows};
use althar_wire::generated::{
    LineCommentNow, LineCommentNowAt, LineCommentSide, QuotedLine, QuotedLineKind, TaskLineComments,
};
use althar_wire::wire::Float;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::Value;

use super::hunks::{Hunk, carried_line, hunks_of};
use super::on_disk;

/// A worktree of the task's, by its slug, as the Changes view names its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentedWorktree {
    pub slug: String,
    pub path: PathBuf,
}

/// A comment as the person's message keeps it.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    path: String,
    side: LineCommentSide,
    start: i64,
    end: i64,
    /// For lines only taken out, the file's line they were under.
    under: Option<i64>,
    code: Vec<QuotedLine>,
    note: String,
    /// The tree of its worktree's files as they were, where that could be read.
    tree: Option<String>,
    /// The commit its branch was on.
    head: Option<String>,
}

/// A message of the person's that has comments.
pub struct CommentsRow {
    item_id: String,
    content: String,
    sent_at: String,
}

/// The messages a task's comments came with, oldest first. One taken back from the queue, or replaced, took its comments
/// with it.
pub fn comments_rows(
    connection: &Connection,
    task_id: &str,
) -> Result<Vec<CommentsRow>, ReadError> {
    rows(
        connection,
        "SELECT i.id, i.content, i.created_at FROM thread_items i JOIN threads t ON t.id = i.thread_id
      LEFT JOIN user_inputs u ON u.id = i.user_input_id
      WHERE t.task_id = ?1 AND i.kind = 'user_message' AND json_type(i.content, '$.comments') = 'array'
        AND (u.state IS NULL OR u.state NOT IN ('withdrawn', 'superseded'))
      ORDER BY i.sequence",
        [task_id],
        |row| {
            Ok(CommentsRow {
                item_id: row.get(0)?,
                content: row.get(1)?,
                sent_at: row.get(2)?,
            })
        },
    )
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn whole(value: &Value) -> Option<i64> {
    value.as_f64().map(|number| number as i64)
}

/// A message's comments, as its content keeps them: what can't be read is left out.
fn kept_in(comments: &Value) -> Vec<Kept> {
    let line = |line: &Value| {
        Some(QuotedLine {
            kind: match line["kind"].as_str()? {
                "context" => QuotedLineKind::Context,
                "added" => QuotedLineKind::Added,
                "removed" => QuotedLineKind::Removed,
                _ => return None,
            },
            text: text(&line["text"])?,
            extra: Default::default(),
        })
    };
    let comment = |one: &Value| {
        Some(Kept {
            path: text(&one["path"])?,
            side: LineCommentSide::deserialize(&one["side"])
                .ok()
                .filter(|side| matches!(side, LineCommentSide::New | LineCommentSide::Old))?,
            start: whole(&one["start"])?,
            end: whole(&one["end"])?,
            under: whole(&one["under"]),
            note: text(&one["note"])?,
            code: one["code"].as_array()?.iter().filter_map(line).collect(),
            tree: text(&one["tree"]),
            head: text(&one["head"]),
        })
    };
    let comments = comments.as_array().into_iter().flatten();
    comments.filter_map(comment).collect()
}

/// The worktree a path the Changes view names is in, and the path within it: under its slug, in a task of several.
fn worktree_of<'a>(
    worktrees: &'a [CommentedWorktree],
    path: &'a str,
) -> Option<(&'a CommentedWorktree, &'a str)> {
    if let [only] = worktrees {
        return Some((only, path));
    }
    let (slug, inside) = path.split_once('/')?;
    let found = worktrees.iter().find(|one| one.slug == slug)?;
    (!slug.is_empty()).then_some((found, inside))
}

/// What a worktree's files were as a comment was made on one: their tree, and the commit its branch was on, each none where it
/// couldn't be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MadeOn {
    pub tree: Option<String>,
    pub head: Option<String>,
}

/// What each of the files named was as it is now (`keepLineComments`): read once a worktree, however many are in it.
pub async fn made_on(git: &Git, worktrees: &[CommentedWorktree], paths: &[&str]) -> Vec<MadeOn> {
    let mut read: HashMap<&Path, MadeOn> = HashMap::new();
    let mut made = Vec::new();
    for path in paths {
        let Some((worktree, _)) = worktree_of(worktrees, path) else {
            made.push(MadeOn::default());
            continue;
        };
        let cwd = worktree.path.as_path();
        if !read.contains_key(cwd) {
            let tree = git.tree_of(cwd).await;
            let head = git.exactly(cwd, ["rev-parse", "--verify", "HEAD"]).await;
            let said = |text: String| text.trim().to_owned();
            let at = MadeOn {
                tree: tree.ok().map(said),
                head: head.ok().map(said),
            };
            read.insert(cwd, at);
        }
        made.push(read.get(cwd).cloned().unwrap_or_default());
    }
    made
}

/// Whether the hunks between two versions of a file change any of the old one's lines `start` to `end`: replace or take out
/// one of them, or put something in between two of them.
fn touches(hunks: &[Hunk], start: i64, end: i64) -> bool {
    hunks.iter().any(|hunk| match hunk.old_count {
        0 => hunk.old_start >= start && hunk.old_start < end,
        count => hunk.old_start <= end && hunk.old_start.saturating_add(count - 1) >= start,
    })
}

/// Whether they change the place lines were taken out at, after the file's line `under` (0 at its top): put something
/// there, or change a line beside it.
fn touches_at(hunks: &[Hunk], under: i64) -> bool {
    hunks.iter().any(|hunk| match hunk.old_count {
        0 => hunk.old_start == under,
        count => {
            hunk.old_start <= under.saturating_add(1)
                && hunk.old_start.saturating_add(count - 1) >= under
        }
    })
}

/// What changed in a file between two trees; none where git can't say.
type Changed = Option<Arc<Vec<Hunk>>>;

/// Each worktree's files as they are, what isn't committed among them, and as its branch's head has them, and what changed
/// in a file between two of its trees: each read once, however many comments are on it.
struct Now<'a> {
    git: &'a Git,
    files: HashMap<PathBuf, Option<String>>,
    heads: HashMap<PathBuf, Option<String>>,
    changes: HashMap<(PathBuf, String, String, String), Changed>,
}

impl Now<'_> {
    async fn files(&mut self, cwd: &Path) -> Option<String> {
        if let Some(read) = self.files.get(cwd) {
            return read.clone();
        }
        let tree = self.git.tree_of(cwd).await.ok();
        let tree = tree.map(|tree| tree.trim().to_owned());
        self.files.insert(cwd.to_owned(), tree.clone());
        tree
    }

    async fn head(&mut self, cwd: &Path) -> Option<String> {
        if let Some(read) = self.heads.get(cwd) {
            return read.clone();
        }
        let tree = self.git.exactly(cwd, ["rev-parse", "HEAD^{tree}"]).await;
        let tree = tree.ok().map(|tree| tree.trim().to_owned());
        self.heads.insert(cwd.to_owned(), tree.clone());
        tree
    }

    async fn between(&mut self, cwd: &Path, from: &str, to: &str, path: &str) -> Changed {
        if from == to {
            return Some(Default::default());
        }
        let key = (
            cwd.to_owned(),
            from.to_owned(),
            to.to_owned(),
            path.to_owned(),
        );
        if let Some(read) = self.changes.get(&key) {
            return read.clone();
        }
        let args = [
            "--literal-pathspecs",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-U0",
            from,
            to,
            "--",
            path,
        ];
        // A tree git has since let go of: the comment stays where it was made, not addressed.
        let said = self.git.exactly(cwd, args).await.ok();
        let hunks = said.map(|diff| Arc::new(hunks_of(&diff)));
        self.changes.insert(key, hunks.clone());
        hunks
    }

    /// Where a comment's first line is now, none where its file is gone, and whether a commit since changed its lines.
    async fn placed(
        &mut self,
        worktrees: &[CommentedWorktree],
        comment: &Kept,
    ) -> (Option<i64>, bool) {
        let found = worktree_of(worktrees, &comment.path).zip(comment.tree.as_deref());
        let Some(((worktree, inside), tree)) = found else {
            return (Some(comment.start), false);
        };
        let cwd = worktree.path.as_path();
        let (now, head) = (self.files(cwd).await, self.head(cwd).await);
        // A commit since changed its file: what isn't committed yet, the lead's or what the comment was made on, doesn't
        // count. And as committed, its lines aren't as they were when it was made.
        let mut since_committed = None;
        if let (Some(head), Some(made)) = (&head, &comment.head) {
            let committed = self.between(cwd, made, head, inside).await;
            if committed.is_some_and(|hunks| !hunks.is_empty()) {
                since_committed = self.between(cwd, tree, head, inside).await;
            }
        }
        // What changed in its file since, as it is now: committed or not.
        let since = match &now {
            Some(now) => self.between(cwd, tree, now, inside).await,
            None => None,
        };
        let touched = |hunks: &[Hunk]| match comment.side {
            LineCommentSide::New => touches(hunks, comment.start, comment.end),
            _ => touches_at(hunks, comment.under.unwrap_or((comment.start - 1).max(0))),
        };
        // Its lines changed as committed, and still as the files are: a commit of another part of the file, its lines left
        // uncommitted as they were, doesn't address it.
        let addressed = match (&since_committed, &since) {
            (Some(committed), Some(since)) => touched(committed) && touched(since),
            _ => false,
        };
        if comment.side != LineCommentSide::New {
            return (Some(comment.start), addressed);
        }
        let at = cwd.join(inside);
        if on_disk(move || at.exists()).await != Some(true) {
            // It has no line to be under.
            return (None, addressed);
        }
        let line = since.map_or(comment.start, |hunks| {
            carried_line(&hunks, comment.start).line
        });
        (Some(line), addressed)
    }
}

/// Every comment the person sent on a task's diff, oldest first, each where its lines are in the change now and whether a
/// commit since changed them.
pub async fn comments_now(
    git: &Git,
    sent: Vec<CommentsRow>,
    worktrees: &[CommentedWorktree],
) -> TaskLineComments {
    let mut now = Now {
        git,
        files: HashMap::new(),
        heads: HashMap::new(),
        changes: HashMap::new(),
    };
    let mut comments = Vec::new();
    for row in sent {
        let Ok(content) = serde_json::from_str::<Value>(&row.content) else {
            continue;
        };
        for (index, comment) in kept_in(&content["comments"]).into_iter().enumerate() {
            let (line, addressed) = now.placed(worktrees, &comment).await;
            let at = line.map(|line| LineCommentNowAt {
                path: comment.path.clone(),
                line: Float(line as f64),
                extra: Default::default(),
            });
            comments.push(LineCommentNow {
                id: format!("{}:{}", row.item_id, index + 1),
                path: comment.path,
                side: comment.side,
                start: comment.start,
                end: comment.end,
                under: comment.under,
                code: comment.code,
                note: comment.note,
                item_id: row.item_id.clone(),
                sent_at: row.sent_at.clone(),
                at,
                addressed,
                extra: Default::default(),
            });
        }
    }
    TaskLineComments {
        comments,
        extra: Default::default(),
    }
}
