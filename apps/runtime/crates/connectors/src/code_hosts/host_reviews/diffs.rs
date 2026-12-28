//! Where a review's comment goes on a change: its line, found in the change's own diff as each host gives it, or refused
//! before any of the review is posted.

use serde_json::{Value, json};

use super::{Planned, Review, Snapshot, review_commit_matches};
use crate::errors::ConnectorFailed;
use crate::http::{Page, paged};
use crate::json::{Num, fields, number_in};
use crate::model::{LineComment, NewReview};
use crate::products::escapes::branch_path;
use crate::shape::shape;

shape! {
    struct FileDiff { old_path: String, new_path: String, diff: String }

    struct Line { destination?: Num }
    struct Segment { kind("type"): String, lines: Vec<Line> }
    struct Hunk { segments: Vec<Segment> }
    struct SourcePath { path("toString"): String }
    struct SegmentedFile { source?: SourcePath, hunks: Vec<Hunk> }
    struct SegmentedDiff {
        from("fromHash")?: String,
        to("toHash")?: String,
        diffs: Vec<SegmentedFile>,
    }
}

althar_kit::js::patterns! {
    /// Where a hunk starts, on each side.
    HUNK = new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@");
}

/// A line of a change's new side, found in a diff: the old side's line too, which GitLab needs of one left unchanged.
struct Found {
    old: Option<Num>,
}

fn right_line(diff: &str, wanted: Num) -> Option<Found> {
    let start = |said: Option<&str>| said.and_then(number_in).unwrap_or_default();
    let (mut old, mut new) = (0.0, 0.0);
    let mut inside = false;
    for line in diff.split('\n') {
        if let Some([_, before, after]) = HUNK.exec::<3>(line) {
            (old, new) = (start(before), start(after));
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        let added = line.starts_with('+');
        let kept = line.starts_with(' ');
        if (added || kept) && Num(new) == wanted {
            return Some(Found {
                old: kept.then_some(Num(old)),
            });
        }
        if line.starts_with('-') || kept {
            old += 1.0;
        }
        if added || kept {
            new += 1.0;
        }
    }
    None
}

impl Segment {
    fn has(&self, line: Num) -> bool {
        self.lines.iter().any(|one| one.destination == Some(line))
    }
}

impl SegmentedFile {
    fn segments(&self) -> impl Iterator<Item = &Segment> {
        self.hunks.iter().flat_map(|hunk| &hunk.segments)
    }
}

impl Review<'_> {
    fn outside(&self, comment: &LineComment) -> ConnectorFailed {
        self.rejected(format!(
            "The review line is outside the current diff: {}:{}.",
            comment.path, comment.line
        ))
    }

    /// GitLab's: every file's diff read once, and each comment's line found in it on both sides.
    pub(super) async fn on_merge_request(
        &self,
        review: &NewReview,
        now: &Snapshot,
    ) -> Result<Vec<Planned>, ConnectorFailed> {
        if review.comments.is_empty() {
            return Ok(Vec::new());
        }
        if now.diff_head.as_ref() != Some(&now.head) {
            let why = "GitLab is still preparing the diff for the current head. Try again shortly.";
            return Err(self.rejected(why));
        }
        let files: Vec<FileDiff> = paged(1, |page: u32| async move {
            let at = format!("{}/diffs?per_page=100&page={page}", self.at);
            let items: Vec<FileDiff> = self.http.get(&at).await?;
            let next = (items.len() == 100).then_some(page + 1);
            Ok(Page { items, next })
        })
        .await?;
        let mut planned = Vec::new();
        for comment in &review.comments {
            let file = files.iter().find(|one| one.new_path == comment.path);
            let found =
                file.and_then(|file| Some((file, right_line(&file.diff, comment.line.into())?)));
            let (file, line) = found.ok_or_else(|| self.outside(comment))?;
            let position = fields([
                ("position_type", Some(json!("text"))),
                ("base_sha", Some(json!(now.base))),
                ("start_sha", Some(json!(now.start))),
                ("head_sha", Some(json!(now.head))),
                ("old_path", Some(json!(file.old_path))),
                ("new_path", Some(json!(file.new_path))),
                ("new_line", Some(json!(comment.line))),
                ("old_line", line.old.map(|old| json!(old))),
            ]);
            let body = json!({ "note": comment.body, "position": position });
            planned.push(Planned { body });
        }
        Ok(planned)
    }

    /// Data Center's: each comment's file read in its segments, which say what the line is there, as its anchor must.
    pub(super) async fn on_segments(
        &self,
        review: &NewReview,
        now: &Snapshot,
    ) -> Result<Vec<Planned>, ConnectorFailed> {
        let mut planned = Vec::new();
        for comment in &review.comments {
            let path = branch_path(&comment.path);
            let at = format!("{}/diff/{path}?withComments=false", self.at);
            let diff: SegmentedDiff = self.http.get(&at).await?;
            let holds =
                |file: &&SegmentedFile| file.segments().any(|one| one.has(comment.line.into()));
            let file = diff.diffs.iter().find(holds);
            let segment = file.and_then(|file| {
                let mut segments = file.segments();
                segments.find(|one| one.kind != "REMOVED" && one.has(comment.line.into()))
            });
            let segment = segment.filter(|one| matches!(one.kind.as_str(), "ADDED" | "CONTEXT"));
            let segment = segment.ok_or_else(|| self.outside(comment))?;
            let to = diff.to.as_ref();
            if to.is_some_and(|to| !review_commit_matches(&now.head, Some(to))) {
                let why = "The diff head moved while preparing inline comments.";
                return Err(self.rejected(why));
            }
            let source = file.and_then(|file| file.source.as_ref());
            let anchor = json!({
                "diffType": "EFFECTIVE",
                "fileType": "TO",
                "lineType": segment.kind,
                "fromHash": diff.from.as_ref().unwrap_or(&now.base),
                "toHash": to.unwrap_or(&now.head),
                "path": comment.path,
                "srcPath": source.map_or(&comment.path, |source| &source.path),
                "line": comment.line,
            });
            let body: Value = json!({ "text": comment.body, "anchor": anchor });
            planned.push(Planned { body });
        }
        Ok(planned)
    }
}
