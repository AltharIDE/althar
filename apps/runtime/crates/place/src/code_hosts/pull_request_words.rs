//! What Althar writes as a pull request's title and description (packages/runtime/src/connections/codeHosts/
//! pullRequestWords.ts): the lead's words for whoever reviews it, in the repository's template where it has one, then the
//! issues it is for, and who opened it.

use althar_kit::js::{is_space, patterns, trim};
use althar_rt_store::redact::redact_in_prose;

use super::credit::credit_line;
use super::said_words::name_in_line;
use crate::policy::conventions::{keeps_template, place_summary, untick};

patterns! {
    SPACES = new(r"\s+");
    AFTER = any_case(r"^After [#!]\d+:\s*");
}

/// An issue a pull request comes from, as its description names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub key: String,
    pub url: String,
    /// It lives on the pull request's own host, which links its key by itself.
    pub same_host: bool,
    /// The task does only part of it, said in the words trackers read as not closing it.
    pub part_of: bool,
}

/// What a next pull request says of itself where its lead wrote nothing since the last: its finding and its commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowUp {
    pub text: String,
    /// It answers a finding of the last one's review, which then comes before what the task built.
    pub answers: bool,
}

/// What a pull request's description says of the review its change had.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewShown {
    /// The seal at its head, in its corner, where its host shows one.
    pub seal: Option<String>,
    /// The review, folded.
    pub details: Option<String>,
    /// That the task went on with fixes no review read, whatever the person chose to show of the review.
    pub note: Option<String>,
}

/// What a pull request's description is made of.
#[derive(Clone, Copy, Debug, Default)]
pub struct Saying<'a> {
    /// The description the lead wrote for the pull request: in the template, where there is one.
    pub written: Option<&'a str>,
    /// What the task built, as the lead last said it: the description where the lead wrote none.
    pub built: Option<&'a str>,
    /// The lead's last step summary, where it never said what the task built.
    pub lead: Option<&'a str>,
    pub follow_up: Option<&'a FollowUp>,
    pub issues: &'a [Issue],
    /// The repository's template, if it has one.
    pub template: Option<&'a str>,
    /// Althar is co-author of what it sends, so it says it opened the pull request.
    pub credit: bool,
    /// The automation whose run opened it, which it is signed with whatever the credit: nobody watched it being made.
    pub automation: Option<&'a str>,
    pub review: Option<&'a ReviewShown>,
}

/// Something that has something to say: not blank.
fn said(text: Option<&str>) -> Option<&str> {
    text.map(trim).filter(|text| !text.is_empty())
}

/// The lines a description names its issues in: those it does all of, then those it does part of, each in a line of its own,
/// where a tracker reads its keys.
pub(super) fn issue_lines(issues: &[Issue]) -> String {
    let named = |issue: &Issue| match issue.same_host {
        true => issue.key.clone(),
        false => format!("[{}]({})", issue.key, issue.url),
    };
    let (part, whole): (Vec<_>, Vec<_>) = issues.iter().partition(|issue| issue.part_of);
    let line = |issues: &[&Issue], called: &str| {
        let keys: Vec<_> = issues.iter().map(|issue| named(issue)).collect();
        (!keys.is_empty()).then(|| format!("{called}{}", keys.join(", ")))
    };
    let called = if whole.len() == 1 {
        "Issue: "
    } else {
        "Issues: "
    };
    let lines = [line(&whole, called), line(&part, "Part of ")];
    lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
}

/// The part of the description that is the lead's: what it wrote, in the template where there is one, else what the task
/// built, in the template's place for a summary, or under a heading of its own below it. Empty where there is nothing to say.
pub fn described_of(of: &Saying<'_>) -> String {
    let written = said(of.written);
    let answers = of.follow_up.is_some_and(|its| its.answers);
    let its = said(of.follow_up.map(|its| its.text.as_str()));
    let summed = (said(of.built).or_else(|| said(of.lead))).or(its.filter(|_| !answers));
    // A finding it answers comes before what the task as a whole did, which doesn't say why this one exists.
    let ahead = its.filter(|_| answers && written.is_none());
    let plain = match (ahead, summed) {
        (Some(ahead), Some(summed)) if ahead != summed => Some(format!("{ahead}\n\n{summed}")),
        (Some(only), _) | (None, Some(only)) => Some(only.to_owned()),
        (None, None) => None,
    };
    let Some(template) = of.template else {
        return written.map(str::to_owned).or(plain).unwrap_or_default();
    };
    if let Some(written) = written.filter(|written| keeps_template(template, written)) {
        return trim(&untick(written)).to_owned();
    }
    let placed = plain.as_deref().map(|plain| place_summary(template, plain));
    match (plain, placed.flatten()) {
        (_, Some(placed)) => trim(&untick(&placed)).to_owned(),
        (Some(plain), None) => format!("{}\n\n### Summary\n\n{plain}", trim(&untick(template))),
        (None, None) => trim(&untick(template)).to_owned(),
    }
}

/// A description given in so many words, as a lead's tool sets it: in the template, every box unticked for the person; else as
/// written.
pub fn described_as(text: &str, template: Option<&str>) -> String {
    match template.filter(|template| keeps_template(template, text)) {
        Some(_) => trim(&untick(text)).to_owned(),
        None => trim(text).to_owned(),
    }
}

/// The pull request's description: the one the lead wrote for it, then the issues it is for, and who opened it, unless the
/// person turned Althar's credit off. Where the person has it on, the review its change had goes with it: the seal at its
/// head, and the review folded after what the lead said.
pub fn body_of(of: &Saying<'_>) -> String {
    let shown =
        |part: fn(&ReviewShown) -> &Option<String>| of.review.and_then(|its| part(its).clone());
    let opened = "Opened by [Althar](https://github.com/AltharIDE/althar)";
    let signed = match of.automation {
        Some(name) => Some(format!("{opened}’s {}.", name_in_line(name))),
        None => of.credit.then(|| format!("{opened}.")),
    };
    let says = |text: String| (!text.is_empty()).then_some(text);
    let parts = [
        shown(|its| &its.seal),
        shown(|its| &its.note),
        says(described_of(of)),
        shown(|its| &its.details),
        says(issue_lines(of.issues)),
        signed,
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    parts.join("\n\n")
}

/// Words without the issue's key they start with, as a title's naming puts it there: `MER-231: `, `[mer-231] `.
fn without_key<'a>(words: &'a str, key: &str) -> &'a str {
    let inside = words.strip_prefix('[').unwrap_or(words);
    let mut ends = inside
        .char_indices()
        .map(|(at, _)| at)
        .chain([inside.len()]);
    let Some(end) = ends.nth(key.chars().count()) else {
        return words;
    };
    if inside[..end].to_lowercase() != key.to_lowercase() {
        return words;
    }
    let rest = &inside[end..];
    let rest = rest.strip_prefix(']').unwrap_or(rest);
    let after = rest.trim_start_matches(is_space);
    match after.strip_prefix([':', '-', '–', '—']) {
        Some(after) => after.trim_start_matches(is_space),
        None if after.len() < rest.len() => after,
        None => words,
    }
}

/// The words given for a pull request's title, as its task's title too: on one line, without an agent's credit or what
/// looks like a credential, and without what Althar puts in front by the project's naming (the issue's key, `After #12:`), so it
/// isn't there twice. Empty where nothing is left.
pub fn title_words(text: &str, agents: &[String], key: Option<&str>) -> String {
    let lines: Vec<_> = (text.split('\n'))
        .filter(|line| !credit_line(line, agents))
        .collect();
    let mut words = redact_in_prose(trim(&SPACES.replace_all(&lines.join(" "), " ")));
    loop {
        let mut less = AFTER.without_first(&words);
        if let Some(key) = key {
            less = without_key(&less, key).to_owned();
        }
        if less == words {
            return trim(&words).to_owned();
        }
        words = less;
    }
}
