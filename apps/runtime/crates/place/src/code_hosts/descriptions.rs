//! A pull request's description as its parts (`framedOf`, `withDescribed`, packages/runtime/src/connections/codeHosts/
//! pullRequestWords.ts): the lead's, which it may give anew, and what Althar put around it, which stays. And what a lead that
//! finishes without one is asked.

use althar_kit::js::{is_space, patterns, slice_to, trim, trim_end};

use super::pull_request_words::{Issue, issue_lines};
use crate::policy::conventions::Doc;

/// How the lead writes the pull request's description: for whoever reviews it on the code host, who hasn't seen the task in
/// Althar. The step's summary and what the task built are the person's, in Althar; this is the reviewer's.
pub const DESCRIPTION_SHAPE: &str = "\
    Write it as a thoughtful teammate would for a colleague reviewing the pull request, who hasn't seen your work: \
    short, plain prose, in roughly this shape. Why: the problem or request behind it, and the issue it's for, if \
    any. What changed: the change as a reader should understand it, its behaviour and design, not a list of files. \
    How you approached it: the decisions and trade-offs worth knowing, alternatives you turned down, anything \
    surprising. How it was checked: a sentence or a few bullets on what you tried by hand or saw working, and \
    anything you couldn't check that a reviewer should look at; not the tests you wrote, which are in the diff. \
    Leave out a part with nothing to say, and don't pad: headings only where they help a longer one. Never put in it \
    the review, its rounds or findings, a list of evidence, commands with their exit codes and output, the names of \
    agents or models, or Althar's words for its work (step, round, settle, lead, evidence). Leave screenshots out: \
    they can't go up with the pull request. Althar adds the issue's link, what the review changed and kept, and a \
    line saying it opened the pull request, so leave those out too.";

/// How much of a template the lead is shown.
const SHOWN: usize = 6000;

const PARAGRAPH: &str = "\n\n";
const SEAL: &str = "<picture>\n";
const SEAL_END: &str = "\n</picture>";
const FOLD: &str = "<details>\n<summary>Reviewed by ";
const FOLD_END: &str = "\n</details>";
const CREDIT: &str = "Opened by [Althar](https://github.com/AltharIDE/althar)";

patterns! {
    NOTE = new(r"^> \*\*(?:Reviewed (?:once|twice|\d+ times); the last fixes weren’t reviewed\.|The last fixes weren’t reviewed\.)\*\* The code changed after the last review pass, and no later pass read it\.(?:\n\n|$)");
    // The issues' lines: `Issue: ` or `Issues: ` and their keys, then `Part of ` and theirs, each key linked or bare. Held to a
    // paragraph whole, which the TypeScript looks ahead for.
    ISSUES = new(r"^(?:Issues?: |Part of )(?:\[[^\]\n]+\]\([^)\s]+\)|[^\s,]+)(?:, (?:\[[^\]\n]+\]\([^)\s]+\)|[^\s,]+))*(?:\n(?:Issues?: |Part of )(?:\[[^\]\n]+\]\([^)\s]+\)|[^\s,]+)(?:, (?:\[[^\]\n]+\]\([^)\s]+\)|[^\s,]+))*)?$");
}

/// Whether two descriptions say the same, as hosts may give back line ends of their own.
pub fn same_description(a: &str, b: &str) -> bool {
    trim(&a.replace("\r\n", "\n")) == trim(&b.replace("\r\n", "\n"))
}

/// Where Althar's credit last starts in `text`.
fn credit_in(text: &str) -> Option<usize> {
    paragraphs(text).rfind(|at| text[*at..].starts_with(CREDIT))
}

/// Where the last of `text`'s paragraphs that names issues starts and ends.
fn issues_in(text: &str) -> Option<(usize, usize)> {
    paragraphs(text).rev().find_map(|at| {
        let lines = text[at..].split(PARAGRAPH).next()?;
        ISSUES.test(lines).then_some((at, at + lines.len()))
    })
}

/// A description in its parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Framed {
    /// What Althar put before the lead's part: the review's seal, and its note.
    pub head: Vec<String>,
    /// The lead's part, or whoever's wrote it.
    pub described: String,
    /// What Althar put after it: the review's fold, the issues' lines and its credit, and what someone added after those.
    pub tail: Option<String>,
}

/// The seal `text` starts with, whole, with what parts it from what follows.
fn seal_of(text: &str) -> Option<&str> {
    let inside = text.strip_prefix(SEAL)?;
    let mut ends = inside.match_indices(SEAL_END);
    ends.find_map(|(at, end)| {
        let end = SEAL.len() + at + end.len();
        match &text[end..] {
            "" => Some(text),
            after => after
                .starts_with(PARAGRAPH)
                .then(|| &text[..end + PARAGRAPH.len()]),
        }
    })
}

fn note_of(text: &str) -> Option<&str> {
    NOTE.find(text).map(|(_, end)| &text[..end])
}

/// Where each paragraph of `text` starts: after every two line ends, however many follow one another.
fn paragraphs(text: &str) -> impl DoubleEndedIterator<Item = usize> {
    let ends = text.as_bytes().windows(PARAGRAPH.len()).enumerate();
    let after: Vec<usize> = ends
        .filter(|(_, two)| *two == PARAGRAPH.as_bytes())
        .map(|(at, _)| at + PARAGRAPH.len())
        .collect();
    std::iter::once(0).chain(after)
}

/// A description as its parts. One Althar didn't write is all the lead's; what someone added on the host after Althar's end
/// stays with that.
pub fn framed_of(body: &str) -> Framed {
    let body = body.replace("\r\n", "\n");
    let mut rest = trim(&body);
    let mut head = Vec::new();
    for start in [seal_of, note_of] {
        if let Some(found) = start(rest) {
            head.push(trim(found).to_owned());
            rest = rest[found.len()..].trim_start_matches(is_space);
        }
    }
    // Althar's end starts at the first of its parts: the fold, wherever it closes; the issues' lines, where the credit or the
    // end follows them at once; the credit.
    let credit = credit_in(rest);
    let issues = issues_in(rest).filter(|(_, end)| {
        *end == rest.len() || credit.is_some_and(|credit| credit == end + PARAGRAPH.len())
    });
    let fold = rest.rfind(FOLD).filter(|at| {
        (*at == 0 || rest[..*at].ends_with(PARAGRAPH)) && rest[*at..].contains(FOLD_END)
    });
    let starts = [credit, issues.map(|(start, _)| start), fold];
    let cut = starts.into_iter().flatten().min();
    let tail = cut.map(|cut| trim(&rest[cut..]).to_owned());
    if let Some(cut) = cut {
        rest = trim_end(&rest[..cut]);
    }
    Framed {
        head,
        described: rest.to_owned(),
        tail,
    }
}

/// A description with its lead's part given anew, and what Althar put around it as it was.
pub fn with_described(body: &str, described: &str) -> String {
    let Framed { head, tail, .. } = framed_of(body);
    let parts = head
        .into_iter()
        .chain([trim(described).to_owned()])
        .chain(tail);
    let parts: Vec<String> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(PARAGRAPH)
}

/// A description naming the issues given, as they are now: its issues' lines given anew where Althar put them, else put before
/// Althar's credit, or at its end. Whatever else it says, the lead's part and someone's on the host, stays as it was. With no
/// issues, their lines go.
pub fn with_issues(body: &str, issues: &[Issue]) -> String {
    let Framed {
        head,
        described,
        tail,
    } = framed_of(body);
    let end = tail.unwrap_or_default();
    let before = || credit_in(&end).unwrap_or(end.len());
    let (from, to) = issues_in(&end).unwrap_or_else(|| (before(), before()));
    let lines = issue_lines(issues);
    let parts = [
        described.as_str(),
        trim(&end[..from]),
        &lines,
        trim(&end[to..]),
    ];
    let parts = head.iter().map(String::as_str).chain(parts);
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(PARAGRAPH)
}

/// A repository whose pull request the lead hasn't described yet, with its template if it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undescribed {
    pub name: String,
    pub template: Option<Doc>,
}

/// What the lead is told when it finishes without a description for the task's pull request: in the repository's template where
/// it has one, as a teammate fills it, else in the shape a reader wants.
pub fn description_ask(undescribed: &[Undescribed], several: bool) -> String {
    let one_each = if several {
        let names: Vec<&str> = undescribed.iter().map(|one| one.name.as_str()).collect();
        format!(", one for each of {}", names.join(", "))
    } else {
        String::new()
    };
    let mut asked = vec![format!(
        "Write the description of the task's pull request before you finish{one_each}. It is for whoever reviews it on the code host, not for the person in Althar, who has your summary. {DESCRIPTION_SHAPE}"
    )];
    let templates = undescribed.iter().filter_map(|one| {
        let template = one.template.as_ref()?;
        let named = match several {
            true => format!("{}'s template", one.name),
            false => "The template".to_owned(),
        };
        let shown = slice_to(&template.text, SHOWN);
        Some(format!(
            "{named}, {}:\n~~~~~markdown\n{shown}\n~~~~~",
            template.path
        ))
    });
    let templates: Vec<String> = templates.collect();
    if !templates.is_empty() {
        let where_it_goes = if several {
            "Where a repository has a pull request template, write it in that"
        } else {
            "The repository has a pull request template, so write it in that"
        };
        asked.push(format!(
            "{where_it_goes}, as a teammate would: keep every heading and checklist, fill each section in that spirit, and leave every box unticked for the person."
        ));
    }
    let each = if several {
        ", each with its repository"
    } else {
        ""
    };
    asked.push(format!(
        "Then call finish_step again with your summary and the description in `descriptions`{each}."
    ));
    asked.extend(templates);
    asked.join(PARAGRAPH)
}
