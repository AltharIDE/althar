//! What a pull request that follows another says of itself (packages/runtime/src/workflow/changes/followUpWords.ts). A next
//! pull request, after the last merged or closed (ADR-034), is named by the one it follows, `After #763:`, and then says what
//! it does: the lead's own words with its fix, else its fix's commit, else the finding it answers. Its description is the
//! lead's where it wrote one; where it wrote none, the finding and the commits, so it never opens with nothing.

use althar_connectors::json::Num;
use althar_kit::js::{length, patterns, slice_to, trim, trim_end};
use althar_rt_place::code_hosts::pull_request_words::title_words;
use serde::Deserialize;

patterns! {
    SPACES = new(r"\s+");
    /// Where a sentence ends.
    ENDS = new(r"[.!?](?:\s|$)");
}

/// A finding of a review after a merge, as its reviewer reported it and the follow-up answers it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Answered {
    pub severity: String,
    pub file: Option<String>,
    pub line: Option<Num>,
    pub claim: String,
    #[serde(default)]
    pub title: Option<String>,
}

/// The findings a review after a merge kept, as JSON: none where it kept none, or nothing readable.
pub fn answers_of(json: Option<&str>) -> Vec<Answered> {
    json.and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default()
}

/// A commit of the follow-up: its subject, and what its message says below it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FixCommit {
    pub subject: String,
    pub body: String,
}

/// Words on one line.
fn flat(text: &str) -> String {
    trim(&SPACES.replace_all(text, " ")).to_owned()
}

impl Answered {
    fn named(&self) -> Option<String> {
        let title = self.title.as_deref().map(flat);
        title.filter(|title| !title.is_empty())
    }

    /// Its title, else the first sentence of its claim, where its reviewer gave none.
    fn title(&self) -> String {
        if let Some(title) = self.title.as_ref().filter(|title| !trim(title).is_empty()) {
            return title.clone();
        }
        let claim = flat(&self.claim);
        match ENDS.find(&claim) {
            Some((end, _)) => claim[..end].to_owned(),
            None => claim,
        }
    }

    fn at(&self) -> String {
        match (&self.file, self.line) {
            (None, _) => String::new(),
            (Some(file), None) => format!(" (`{file}`)"),
            (Some(file), Some(line)) => format!(" (`{file}:{line}`)"),
        }
    }
}

/// Words cut at a word, where they are longer than `limit`.
fn cut(words: &str, limit: usize) -> String {
    if length(words) <= limit {
        return words.to_owned();
    }
    let cut = slice_to(words, limit.saturating_sub(1));
    let whole = cut
        .rfind(' ')
        .map(|at| &cut[..at])
        .filter(|whole| length(whole) * 2 > limit);
    format!("{}…", trim_end(whole.unwrap_or(&cut)))
}

/// The words for a follow-up's title, before `After #763:`: the lead's (`written`), else its first commit's subject, else the
/// first finding's title or the start of what it claims. None where none says anything.
pub fn follow_up_words(
    written: Option<&str>,
    (commits, findings): (&[FixCommit], &[Answered]),
    (agents, key): (&[String], Option<&str>),
    limit: usize,
) -> Option<String> {
    let candidates = [
        written.map(str::to_owned),
        commits.first().map(|commit| commit.subject.clone()),
        findings.first().map(Answered::title),
    ];
    let words = |candidate: String| title_words(&candidate, agents, key);
    let mut said = candidates.into_iter().flatten().map(words);
    let words = said.find(|words| !words.is_empty())?;
    Some(cut(&words, limit))
}

/// A follow-up's description where its lead wrote none: why (the finding it answers, naming the pull request it follows),
/// and what changed (its commits), in plain prose. The pull request it follows, `follows`, is named as its host does
/// (`#763`), which the host links.
pub fn follow_up_body(
    (follows, closed): (&str, bool),
    findings: &[Answered],
    commits: &[FixCommit],
) -> String {
    let mut parts = Vec::new();
    if findings.is_empty() {
        let ended = if closed {
            "was closed without merging"
        } else {
            "merged"
        };
        parts.push(format!(
            "Follows {follows}, which {ended}, with more work on the same task."
        ));
    } else {
        let lines = findings.iter().map(|finding| {
            let title = finding.named().map(|title| format!("{title}: "));
            let title = title.unwrap_or_default();
            format!("- {title}{}{}", flat(&finding.claim), finding.at())
        });
        let lines: Vec<_> = lines.collect();
        let ended = if closed { "closed" } else { "merged" };
        let (found, them) = match findings.len() {
            1 => ("a problem".to_owned(), "it"),
            many => (format!("{many} problems"), "them"),
        };
        parts.push(format!(
            "The review after {follows} {ended} found {found} in it. This answers {them}:\n\n{}",
            lines.join("\n")
        ));
    }
    if !commits.is_empty() {
        let lines = commits.iter().map(|commit| {
            let (subject, body) = (flat(&commit.subject), flat(&commit.body));
            match body.is_empty() {
                true => format!("- {subject}"),
                false => format!("- {subject}: {body}"),
            }
        });
        let lines: Vec<_> = lines.collect();
        let changed = match commits.len() {
            1 => "What changed:",
            _ => "What changed, commit by commit:",
        };
        parts.push(format!("{changed}\n\n{}", lines.join("\n")));
    }
    parts.join("\n\n")
}
