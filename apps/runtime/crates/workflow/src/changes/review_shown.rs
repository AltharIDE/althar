//! What a pull request Althar opens says of the review its change had before it opened (packages/runtime/src/workflow/
//! changes/pullRequestReview.ts): a seal in its corner, naming the model that reviewed it, in how many passes, at which
//! commit, and the day; and at its end, folded, what changed after review, each with its commits, and what the reviewer
//! raised that the lead kept, each with why. Never how many findings there were.
//!
//! The seal is an image the site draws from its address. Only GitHub shows it: the `<picture>` that picks its ink for a
//! light or a dark page is GitHub's. The section is plain Markdown and HTML that GitHub and GitLab both fold.

use althar_kit::js::{length, patterns, slice_to, trim};
use althar_rt_place::code_hosts::pull_request_words::ReviewShown;
use althar_wire::SealStyle;
use serde::Deserialize;

/// Where the site draws seals.
const SEAL_ORIGIN: &str = "https://althar.ai";
/// How wide a seal shows in a description, in px.
const SEAL_WIDTH: usize = 150;
/// The longest reviewer's name a seal sets; a longer one goes without a seal.
const MODEL_MAX: usize = 32;
/// How much of someone's words a line of the description takes.
const LINE: usize = 240;

patterns! {
    SPACES = new(r"\s+");
    PRINTED = new(r"^[\x20-\x7e]+$");
    COMMIT = new(r"^[0-9a-f]{7,}$");
}

/// Something that changed after review, in the lead's words, with the commits the lead said made it, as they were sent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Changed {
    pub what: String,
    pub commits: Vec<String>,
}

/// What the reviewer raised that the lead kept as it was, and why.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct KeptAsIs {
    pub point: String,
    pub why: Option<String>,
}

/// Fixes after the last pass so small no check read them: the files, and how many lines.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Tiny {
    pub files: Vec<String>,
    pub lines: i64,
}

/// What the review of a pull request's change was, as its description tells it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReviewRecord {
    /// The model that reviewed it, as people know it: GPT-6.1 Sol.
    pub reviewer: String,
    /// The model that led the work: Claude Opus 5.5.
    pub lead: String,
    /// How many times the reviewer read the change.
    pub passes: usize,
    /// The commit the last pass read, as it was sent; none where no commit holds exactly what it read.
    pub sha: Option<String>,
    /// The day the last pass ended, as YYYY-MM-DD.
    pub date: String,
    pub changed: Vec<Changed>,
    pub kept: Vec<KeptAsIs>,
    /// The task went on after its rounds of review ran out: the lead's last fixes were never read by a reviewer.
    #[serde(default)]
    pub unreviewed: bool,
    /// The seal stands for these; the folded review names them.
    #[serde(default)]
    pub tiny: Option<Tiny>,
}

/// What the task and its pull request say when it went on with fixes no review read, in one line.
pub fn unreviewed_line(passes: Option<usize>) -> String {
    let times = match passes {
        None => None,
        Some(0 | 1) => Some("once".to_owned()),
        Some(2) => Some("twice".to_owned()),
        Some(many) => Some(format!("{many} times")),
    };
    times.map_or_else(
        || "The last fixes weren’t reviewed.".to_owned(),
        |times| format!("Reviewed {times}; the last fixes weren’t reviewed."),
    )
}

/// What the head of the description says when the task went on with fixes no review read: plain, outside the fold, whatever
/// the person chose to show of the review.
pub fn unreviewed_note(passes: Option<usize>) -> String {
    let line = unreviewed_line(passes);
    format!("> **{line}** The code changed after the last review pass, and no later pass read it.")
}

fn short(sha: &str) -> String {
    slice_to(sha, 7)
}

/// Words someone wrote, as a line of the description: on one line, no markup of their own, and not too long to read at a
/// glance.
fn line_of(text: &str) -> String {
    let flat = SPACES.replace_all(text, " ");
    let flat = trim(&flat);
    let line = if length(flat) <= LINE {
        flat.to_owned()
    } else {
        // A space right where it is cut ends a word too.
        let within = slice_to(flat, LINE);
        let whole = within.rfind(' ').map(|at| &within[..at]);
        let whole = whole.filter(|whole| length(whole) * 2 > LINE);
        let cut = whole.map_or_else(|| slice_to(flat, LINE - 1), str::to_owned);
        format!("{cut}…")
    };
    line.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl ReviewRecord {
    /// The commit a seal names, where one can be set: without a commit that holds what the last pass read, or with a
    /// reviewer's name it can't print, there is none.
    fn sealed(&self) -> Option<&str> {
        let sha = self.sha.as_deref()?;
        let named = length(&self.reviewer) <= MODEL_MAX && PRINTED.test(&self.reviewer);
        (named && COMMIT.test(sha) && !self.unreviewed && (1..=99).contains(&self.passes))
            .then_some(sha)
    }

    /// The address the site draws a seal at (packages/ui's `sealUrl` writes the same).
    fn seal_url(&self, style: SealStyle, sha: &str, dark: bool) -> String {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query
            .append_pair("model", &self.reviewer)
            .append_pair("sha", &short(sha))
            .append_pair("passes", &self.passes.to_string())
            .append_pair("date", &self.date);
        if dark {
            query.append_pair("ink", "dark");
        }
        format!(
            "{SEAL_ORIGIN}/seal/{}.svg?{}",
            style.as_str(),
            query.finish()
        )
    }

    /// What the seal says, for whoever can't see it, and the section's folded line.
    fn line(&self) -> String {
        let passes = match self.passes {
            1 => "1 pass".to_owned(),
            many => format!("{many} passes"),
        };
        format!("Reviewed by {} in {passes}", self.reviewer)
    }

    /// The seal, at the head of the description, in its corner: its ink for a light page, and for a dark one, as GitHub picks
    /// by the reader's theme. None where it can't be set.
    pub fn seal(&self, style: SealStyle) -> Option<String> {
        let sha = self.sealed()?;
        let alt = line_of(&format!("{}, at {}", self.line(), short(sha))).replace('"', "&quot;");
        let [light, dark] = [false, true].map(|dark| self.seal_url(style, sha, dark));
        Some(format!(
            "<picture>\n  <source media=\"(prefers-color-scheme: dark)\" srcset=\"{dark}\">\n  \
             <img align=\"right\" width=\"{SEAL_WIDTH}\" alt=\"{alt}\" src=\"{light}\">\n</picture>"
        ))
    }

    /// The review, folded at the description's end: what changed after it, what was kept, and who built and reviewed the
    /// change.
    pub fn details(&self) -> String {
        let at = (self.sha.as_deref()).filter(|_| !self.unreviewed);
        let at = at.map_or_else(String::new, |sha| {
            format!(", at <code>{}</code>", short(sha))
        });
        let mut summary = self.line();
        if self.unreviewed {
            summary.push_str("; the last fixes weren’t reviewed");
        }
        let mut parts = vec![format!(
            "<details>\n<summary>{}{at}</summary>",
            line_of(&summary)
        )];
        if let Some(tiny) = &self.tiny {
            let files = tiny
                .files
                .iter()
                .map(|file| format!("- <code>{}</code>", line_of(file)));
            let files: Vec<_> = files.collect();
            let lines = match tiny.lines {
                1 => "1 line".to_owned(),
                many => format!("{many} lines"),
            };
            parts.push(format!(
                "**Fixed after it, too small to read again**\n\n{}\n\n{lines} in all.",
                files.join("\n")
            ));
        }
        if !self.changed.is_empty() {
            let changed = self.changed.iter().map(|one| {
                let commits: Vec<_> = one.commits.iter().map(|commit| short(commit)).collect();
                match commits.is_empty() {
                    true => format!("- {}", line_of(&one.what)),
                    false => format!("- {} {}", line_of(&one.what), commits.join(", ")),
                }
            });
            let changed: Vec<_> = changed.collect();
            parts.push(format!(
                "**What changed after review**\n\n{}",
                changed.join("\n")
            ));
        }
        if !self.kept.is_empty() {
            let kept = self.kept.iter().map(|one| match &one.why {
                None => format!("- {}", line_of(&one.point)),
                Some(why) => format!("- {} — {}", line_of(&one.point), line_of(why)),
            });
            let kept: Vec<_> = kept.collect();
            parts.push(format!("**Looked at and kept**\n\n{}", kept.join("\n")));
        }
        parts.push(format!(
            "<sub>Built by {} · Reviewed by {}</sub>\n</details>",
            line_of(&self.lead),
            line_of(&self.reviewer)
        ));
        parts.join("\n\n")
    }
}

/// What a description shows of a review: its seal in `style`, where its host shows one, its fold, and, where the task went on
/// with fixes no review read, a note saying so, which stays whatever the person chose to show of the review.
pub fn shown_of(
    record: Option<&ReviewRecord>,
    unreviewed: bool,
    style: Option<SealStyle>,
) -> Option<ReviewShown> {
    let note = unreviewed.then(|| unreviewed_note(record.map(|record| record.passes)));
    if record.is_none() && note.is_none() {
        return None;
    }
    Some(ReviewShown {
        seal: record.and_then(|record| record.seal(style?)),
        details: record.map(ReviewRecord::details),
        note,
    })
}
