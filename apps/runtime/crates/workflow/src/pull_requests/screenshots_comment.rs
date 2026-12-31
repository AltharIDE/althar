//! The comment that shows a task's screenshots on its pull request (ADR-077; packages/runtime/src/workflow/pullRequests/
//! screenshotsComment.ts): one, written anew as they change, so the conversation isn't buried in pictures and the comment is
//! always the one to read. What a view looked like before stays in it, folded away. A hidden mark says which comment it is, so
//! one whose record was lost is found again rather than posted twice; and it is signed, as every reply Althar posts is.

use althar_kit::js::{patterns, slice_to, trim};
use althar_rt_place::code_hosts::said_words::signed;
use althar_rt_read::thread::screenshots::{BEFORE, view_of_key};
use serde::{Deserialize, Serialize};

/// The mark at the top of the comment, which finds it again.
pub const MARK: &str = "<!-- althar:screenshots -->";

/// How many earlier versions the comment keeps under the screenshots as they are now: the newest.
const EARLIER_KEPT: usize = 24;

/// How wide a screenshot shows where it is the table's only one, at most.
const SHOWN_WIDTH: u32 = 720;

/// How wide each of two in a row shows, so the two fit side by side.
const PAIRED_WIDTH: u32 = 356;

/// What the comment says once none of the views it showed shows the change as it is now.
const NONE_NOW: &str = "No screenshots show this change as it is now.";

patterns! {
    SPACES = new(r"\s+");
}

/// A screenshot the comment shows: its view, what it is called, its picture by digest, where the host serves it, and the
/// commit it was of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostedShot {
    pub key: String,
    pub caption: String,
    pub digest: String,
    /// Empty for one that couldn't go up.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The pull request's head when it was posted; none where it wasn't known.
    pub head: Option<String>,
}

impl PostedShot {
    fn is_before(&self) -> bool {
        self.key.ends_with(BEFORE)
    }
}

/// What the views the comment shows looked like before, newest first: a view taken again keeps its earlier pictures. A view
/// gone goes with all of them: it no longer says anything of the change (ADR-079).
pub fn earlier_after(
    shown: &[PostedShot],
    earlier: &[PostedShot],
    posted: &[PostedShot],
) -> Vec<PostedShot> {
    let now = |key: &str| posted.iter().rev().find(|shot| shot.key == key);
    let is_replaced =
        |shot: &&PostedShot| now(&shot.key).is_none_or(|now| now.digest != shot.digest);
    let all = shown.iter().filter(is_replaced).chain(earlier);
    all.filter(|shot| now(&shot.key).is_some())
        .take(EARLIER_KEPT)
        .cloned()
        .collect()
}

/// Text in the comment's table: nothing in it reads as markup, and it stays on one line.
fn text(value: &str) -> String {
    let value = value.replace('&', "&amp;").replace('<', "&lt;");
    let value = value.replace('>', "&gt;");
    trim(&SPACES.replace_all(&value, " ")).to_owned()
}

/// Text in an attribute: its quotes as entities too.
fn attribute(value: &str) -> String {
    text(value).replace('"', "&quot;")
}

/// A screenshot in the table: the picture, with what it is (a before or an after, where it is one of a pair), and what is
/// added to its caption, as where it was taken.
struct Cell<'a> {
    shot: &'a PostedShot,
    label: Option<&'static str>,
    note: String,
}

/// The screenshots in their table's order: a view with a before and a picture now goes as a pair, before then after, at the
/// place of whichever comes first; any other, on its own. A before whose view has no picture now shows alone, marked so.
fn groups_of<'a>(
    shots: impl IntoIterator<Item = &'a PostedShot>,
    note: impl Fn(&PostedShot) -> String,
) -> Vec<Vec<Cell<'a>>> {
    let mut left: Vec<&PostedShot> = shots.into_iter().collect();
    let cell = |shot: &'a PostedShot, label| Cell {
        shot,
        label,
        note: note(shot),
    };
    let mut groups = Vec::new();
    while !left.is_empty() {
        let shot = left.remove(0);
        let other = left.iter().position(|one| {
            view_of_key(&one.key) == view_of_key(&shot.key) && one.is_before() != shot.is_before()
        });
        let Some(other) = other.map(|at| left.remove(at)) else {
            groups.push(vec![cell(shot, shot.is_before().then_some("Before"))]);
            continue;
        };
        let (before, after) = match shot.is_before() {
            true => (shot, other),
            false => (other, shot),
        };
        groups.push(vec![
            cell(before, Some("Before")),
            cell(after, Some("After")),
        ]);
    }
    groups
}

impl Cell<'_> {
    /// The caption under a picture: Before or After first, unless the caption already starts with it.
    fn caption(&self) -> String {
        let caption = text(&self.shot.caption);
        let is_said = |label: &str| caption.to_lowercase().starts_with(&label.to_lowercase());
        let labelled = match self.label.filter(|label| !is_said(label)) {
            None => caption,
            Some(label) => format!("<b>{label}</b> · {caption}"),
        };
        format!("{labelled}{}", self.note)
    }

    /// Its cell: spanning its row where it has the row alone, and wide where it has the table alone.
    fn shown(&self, alone: bool, wide: bool) -> String {
        let shot = self.shot;
        let picture = if shot.url.is_empty() {
            let left_out = "Left out: this picture could not be uploaded.";
            text(shot.note.as_deref().unwrap_or(left_out))
        } else {
            let note = shot.note.as_deref().filter(|note| !note.is_empty());
            let note = note.map_or_else(String::new, |note| format!("{}<br>", text(note)));
            let width = if wide { SHOWN_WIDTH } else { PAIRED_WIDTH };
            let (url, alt) = (attribute(&shot.url), attribute(&shot.caption));
            format!("{note}<img src=\"{url}\" alt=\"{alt}\" width=\"{width}\">")
        };
        let place = match alone {
            true => " colspan=\"2\"",
            false => " width=\"50%\"",
        };
        let caption = self.caption();
        format!("<td{place} align=\"center\" valign=\"top\">{picture}<br><sub>{caption}</sub></td>")
    }
}

/// The screenshots as one table, two to a row: a pair has a row of its own; the others fill the rows in order, and one left
/// over has its row alone. An HTML table, which both hosts draw, so a caption sits with its picture; it holds no blank line,
/// or the host would end it there.
fn table_of(groups: Vec<Vec<Cell<'_>>>) -> String {
    let mut rows: Vec<Vec<Cell<'_>>> = Vec::new();
    let mut waiting: Option<Cell<'_>> = None;
    for mut group in groups {
        match (group.len(), waiting.take()) {
            (1, None) => waiting = group.pop(),
            (1, Some(first)) => {
                group.insert(0, first);
                rows.push(group);
            }
            (_, first) => {
                rows.extend(first.map(|first| vec![first]));
                rows.push(group);
            }
        }
    }
    rows.extend(waiting.map(|last| vec![last]));
    let only = rows.len() == 1;
    let lines = rows.iter().map(|row| {
        let alone = row.len() == 1;
        let cells = row.iter().map(|cell| cell.shown(alone, only && alone));
        format!("<tr>\n{}\n</tr>", cells.collect::<Vec<_>>().join("\n"))
    });
    format!(
        "<table>\n{}\n</table>",
        lines.collect::<Vec<_>>().join("\n")
    )
}

/// The comment: the commit the screenshots are of, then a table of them as they are now; then what they showed before, folded
/// away; signed.
pub fn comment_body(shown: &[PostedShot], earlier: &[PostedShot], head: Option<&str>) -> String {
    let short = |head: &str| slice_to(head, 7);
    let title = head.map_or_else(
        || "**Screenshots**".to_owned(),
        |head| format!("**Screenshots** · PR head `{}`", short(head)),
    );
    let mut parts = vec![MARK.to_owned(), title];
    // The views it showed no longer say anything of the change: it says so, rather than keep them.
    parts.push(match shown.is_empty() {
        true => NONE_NOW.to_owned(),
        false => table_of(groups_of(shown, |_| String::new())),
    });
    if !earlier.is_empty() {
        // Each earlier picture on its own, with the commit it was taken at.
        let taken = |shot: &PostedShot| {
            let at = shot.head.as_deref().map(short);
            at.map_or_else(String::new, |at| format!(", at <code>{at}</code>"))
        };
        let each = earlier.iter().flat_map(|shot| groups_of([shot], taken));
        let (count, table) = (earlier.len(), table_of(each.collect()));
        parts.push(format!(
            "<details>\n<summary>Earlier screenshots ({count})</summary>\n\n{table}\n\n</details>"
        ));
    }
    signed(&parts.join("\n\n"), None, None)
}

/// The line that tells reviewers the screenshots changed after they reviewed: how many, and where.
pub fn updated_note(changed: usize, comment_url: Option<&str>) -> String {
    let many = match changed {
        1 => "one changed".to_owned(),
        changed => format!("{changed} changed"),
    };
    let see = comment_url.map_or_else(String::new, |url| format!(" [See them]({url})."));
    signed(&format!("Screenshots updated: {many}.{see}"), None, None)
}

/// Whether a comment is the one that shows a task's screenshots, by its mark.
pub fn is_screenshots_comment(body: &str) -> bool {
    body.trim_start_matches(althar_kit::js::is_space)
        .starts_with(MARK)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn shots(given: &Value) -> Vec<PostedShot> {
        serde_json::from_value(given.clone()).unwrap()
    }

    /// As the TypeScript writes it (packages/runtime/tests/workflow/pullRequests/screenshotsVectors.test.ts).
    #[test]
    fn the_comment_is_the_typescripts() {
        let all = include_str!("../../tests/vectors/screenshots.json");
        let all: Vec<Value> = serde_json::from_str(all).unwrap();
        assert!(!all.is_empty());
        for one in &all {
            let (name, given) = (one["name"].as_str().unwrap(), &one["input"]);
            let (shown, earlier) = (&given["shown"], &given["earlier"]);
            let mine = match name.split(' ').next().unwrap() {
                "comment" | "bare" => json!(comment_body(
                    &shots(shown),
                    &shots(earlier),
                    given["head"].as_str()
                )),
                "earlier" => json!(earlier_after(
                    &shots(shown),
                    &shots(earlier),
                    &shots(&given["posted"])
                )),
                "updated" => {
                    let changed = given["changed"].as_u64().unwrap() as usize;
                    json!(updated_note(changed, given["url"].as_str()))
                }
                "marked" => json!(is_screenshots_comment(given.as_str().unwrap())),
                other => panic!("{other}"),
            };
            assert_eq!(mine, one["output"], "{name}");
        }
    }
}
