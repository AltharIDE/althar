//! Comments the person makes on lines of a task's diff, as they are sent with a message (packages/runtime/src/connections/
//! codeHosts/lineComments.ts): the agent reads each after the person's words, with its file, its lines and the code quoted,
//! so it never has to guess which line is meant.

use std::sync::LazyLock;

use althar_kit::js::{Pattern, trim};
use althar_record::fields;
use althar_record::json::Json;
use althar_wire::generated::{LineComment, LineCommentSide, QuotedLineKind};

/// A comment as the person's message keeps it: what was sent, the tree of its worktree's files as they were then, and the
/// commit its branch was on, each none where it couldn't be read.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptLineComment {
    pub comment: LineComment,
    pub tree: Option<String>,
    pub head: Option<String>,
}

impl KeptLineComment {
    /// As the message's item keeps it.
    pub fn json(&self) -> Json {
        let comment = serde_json::to_string(&self.comment).unwrap_or_default();
        let said = Json::parse(&comment).unwrap_or(Json::Null);
        let of = |name: &str| said.get(name).cloned();
        fields! {
            "path" => self.comment.path.clone(),
            "side" if of("side"),
            "start" => self.comment.start,
            "end" => self.comment.end,
            "under" if self.comment.under,
            "code" if of("code"),
            "note" => self.comment.note.clone(),
            "tree" => self.tree.clone(),
            "head" => self.head.clone(),
        }
    }
}

fn lines_word(comment: &LineComment) -> String {
    if comment.start == comment.end {
        format!("line {}", comment.start)
    } else {
        format!("lines {}–{}", comment.start, comment.end)
    }
}

static EXTENSION: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"^[a-z0-9+#-]{1,12}$"));

/// The language a fence is marked with, from the file's extension: plain where it has none a fence takes.
fn language_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or_default();
    let extension = match name.rfind('.') {
        None | Some(0) => String::new(),
        Some(dot) => name[dot + 1..].to_lowercase(),
    };
    if EXTENSION.test(&extension) {
        extension
    } else {
        String::new()
    }
}

/// A fence longer than any run of backticks in what it holds, so the code can't close it.
fn fence_for(lines: &[String]) -> String {
    let runs = |line: &String| {
        let runs = line.split(|character| character != '`').map(str::len);
        runs.max().unwrap_or_default()
    };
    let longest = lines.iter().map(runs).max().unwrap_or_default();
    "`".repeat((longest + 1).max(3))
}

/// The code a comment is on, fenced: as the file has it, in its language, where every line is one the file has now; as a
/// diff, each line signed, where any was taken out.
fn quoted(comment: &LineComment) -> String {
    let as_diff = (comment.code.iter()).any(|line| line.kind == QuotedLineKind::Removed);
    let said = comment.code.iter().map(|line| {
        let sign = match line.kind {
            QuotedLineKind::Added => '+',
            QuotedLineKind::Removed => '-',
            _ => ' ',
        };
        match as_diff {
            true => format!("{sign} {}", line.text),
            false => line.text.clone(),
        }
    });
    let lines: Vec<String> = said.collect();
    let fence = fence_for(&lines);
    let language = match as_diff {
        true => "diff".to_owned(),
        false => language_of(&comment.path),
    };
    let mut whole = vec![format!("{fence}{language}")];
    whole.extend(lines);
    whole.push(fence);
    whole.join("\n")
}

/// Where a comment is, as the lead reads it: its file, its lines, and for lines only taken out, that they were.
fn place_said(comment: &LineComment) -> String {
    let at = format!("`{}`, {}", comment.path, lines_word(comment));
    if comment.side == LineCommentSide::Old {
        format!("{at} as the file was before the change (taken out by it)")
    } else {
        at
    }
}

/// The person's words, then their comments: what the agent reads of a message that has any.
pub fn with_line_comments(body: &str, comments: &[KeptLineComment]) -> String {
    if comments.is_empty() {
        return body.to_owned();
    }
    let mut said = Vec::new();
    if !trim(body).is_empty() {
        said.push(trim(body).to_owned());
    }
    said.push(match comments.len() {
        1 => "A comment on the diff:".to_owned(),
        n => format!("{n} comments on the diff:"),
    });
    for (n, KeptLineComment { comment, .. }) in comments.iter().enumerate() {
        said.push(format!("Comment {}, on {}:", n + 1, place_said(comment)));
        said.push(quoted(comment));
        if !trim(&comment.note).is_empty() {
            said.push(trim(&comment.note).to_owned());
        }
    }
    said.join("\n\n")
}
