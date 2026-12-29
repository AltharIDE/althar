//! What a task's card says of its open errands, in one plain line at most (packages/runtime/src/connections/errands/
//! errandWords.ts): built from what Althar knows of each, its tool, its waits and the pull request it acts on.

use althar_kit::js::{length, patterns, slice_to, trim};
use althar_rt_place::errands::step_words::{
    SaidStep, Wait, known_wait, plain_reason, step_words, waits_words,
};
use serde_json::Value;

use crate::json::{text, text_or_none};
use crate::merge_needs::{Change, goes_by_itself};

patterns! {
    SPACES = new(r"\s+");
    CUT = new(r"[\s,;:.–—-]+$");
    MERGE_REQUEST = new(r"\/-\/merge_requests\/(\d+)");
    NUMBERED = new(r"\/(?:pull|pulls|pull-requests|issues|-\/issues)\/(\d+)");
    URL = new(r"\bhttps?:\/\/[^\s)>\]]+");
    URL_STOP = new(r"[.,;:]+$");
    OWNER_AND_NAME = new(r"^[\w-]+(?:\.[\w-]+)*\/([\w-]+(?:\.[\w-]+)*)$");
    FILE = any_case(r"\.[a-z]{1,5}$");
    SHA = new(r"\b(?:at\s+)?([0-9a-f]{7,40})\b");
    DIGIT = new(r"\d");
    A_TOOL = new(r"\b([a-z]+)_([a-z_]+)\b");
    EMPTY = new(r"\(\s*\)");
    BEFORE_A_STOP = new(r"\s+([,.;:])");
    TWICE = new(r"([,;:])(?:\s*[,;:])+");
    FIRST = new(r"^[\s,;:.–—-]+");
    LAST = new(r"[\s,;:–—-]+$");
    ONLY_STOPS = new(r"^[.…]+$");
    WITH_A_TOOL = new(r"\s+with\s+[a-z]+(?:_[a-z]+)+");
    THE_PERSONS = new(r"\bthe person[’']s\b");
    THE_PERSON = new(r"\bthe person\b");
    REASON = new(r":\s");
    SLASHES = new(r"\/+$");
}

/// The longest an errand's line runs, so it stays on one line of a card.
const LINE_MOST: usize = 48;
const MERGE: &str = "merge_pull_request";

/// One open or paused errand's waiting step, as its records keep it (`KeptMerge`).
#[derive(Clone, Debug, Default)]
pub struct Errand {
    pub id: String,
    pub tool: String,
    pub target: String,
    pub head: Option<String>,
    pub message_id: String,
    pub paused: bool,
    /// Why it is paused.
    pub reason: Option<String>,
    /// Where a merge stands as the merge line last read it, and why it can't go on.
    pub stands: Option<String>,
    pub why: Option<String>,
    /// Whether what it waits for of its task has come; none where it waits for nothing such.
    pub due: Option<bool>,
    /// A step before it in its errand isn't a merge on its way, so neither is this one.
    pub blocked: bool,
    pub says: Option<String>,
    pub request: Value,
    pub waits: Vec<Value>,
}

/// An errand's step as the person reads it: a wait Althar has no words for isn't one a card says.
pub fn said_step(errand: &Errand) -> SaidStep {
    let waits = errand.waits.iter().map(|wait| Wait {
        kind: text(wait, "kind").to_owned(),
        says: text_or_none(wait, "says").map(str::to_owned),
    });
    SaidStep {
        tool: errand.tool.clone(),
        target: errand.target.clone(),
        says: errand.says.clone(),
        request: errand.request.clone(),
        waits: waits.filter(known_wait).collect(),
    }
}

/// A pull request's or issue's number from its address, in its host's words: GitLab's merge requests are !, the rest #.
fn short_of(url: &str) -> Option<String> {
    let number =
        |found: Option<[Option<&str>; 2]>| found.and_then(|[_, number]| number.map(str::to_owned));
    (number(MERGE_REQUEST.exec(url)).map(|number| format!("!{number}")))
        .or_else(|| number(NUMBERED.exec(url)).map(|number| format!("#{number}")))
}

/// Cut to `most` characters between words, with an ellipsis where anything went.
fn one_line(text: &str, most: usize) -> String {
    let flat = SPACES.replace_all(text, " ");
    let flat = trim(&flat);
    if length(flat) <= most {
        return flat.to_owned();
    }
    let cut = slice_to(flat, most);
    let word = cut.rfind(' ').filter(|at| length(&cut[..*at]) * 3 > most);
    let kept = word.map_or(cut.as_str(), |at| &cut[..at]);
    format!("{}…", CUT.without_first(kept))
}

fn is_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '-')
}

/// "AltharIDE/althar main" left out: a repository's owner and name with the branch after it, which says nothing the card
/// doesn't. A file's path, whose name has an extension, stays, with the word after it.
fn without_branches(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let other = rest.find(is_token).unwrap_or(rest.len());
        said.push_str(&rest[..other]);
        rest = &rest[other..];
        let first = rest.find(|c| !is_token(c)).unwrap_or(rest.len());
        let (place, after) = rest.split_at(first);
        let branch = after.trim_start_matches(althar_kit::js::is_space);
        let ends = branch.find(|c| !is_token(c)).unwrap_or(branch.len());
        let spaced = branch.len() < after.len();
        let named = spaced && !branch[..ends].is_empty() && !branch[..ends].ends_with(['.', '/']);
        match OWNER_AND_NAME.exec::<2>(place) {
            Some([_, Some(name)]) if named => {
                let whole = rest.len() - branch.len() + ends;
                if FILE.test(name) {
                    said.push_str(&rest[..whole]);
                }
                rest = &rest[whole..];
            }
            _ => {
                said.push_str(place);
                rest = after;
            }
        }
    }
    said
}

/// Free text made fit for a card: each address its short form (#773) or gone, "owner/repo branch" and commit hashes gone,
/// tool names in words, on one line cut between words. Empty where nothing is left.
fn plain_text(text: &str, most: usize) -> String {
    let words = URL.replace_each::<1>(text, |[url]| {
        let url = url.unwrap_or_default();
        let bare = URL_STOP.without_first(url);
        format!(
            "{}{}",
            short_of(&bare).unwrap_or_default(),
            &url[bare.len()..]
        )
    });
    let words = SHA.replace_each::<2>(&without_branches(&words), |[whole, hash]| {
        let is = hash.is_some_and(|hash| DIGIT.test(hash));
        if is {
            String::new()
        } else {
            whole.unwrap_or_default().to_owned()
        }
    });
    let words =
        A_TOOL.replace_each::<1>(&words, |[tool]| tool.unwrap_or_default().replace('_', " "));
    let words = EMPTY.replace_all(&words, "");
    // What the cuts left: a colon or comma with nothing before it, doubled ones.
    let kept = |[_, stop]: [Option<&str>; 2]| stop.unwrap_or_default().to_owned();
    let words = BEFORE_A_STOP.replace_each::<2>(&words, kept);
    let words = TWICE.replace_each::<2>(&words, kept);
    let words = LAST.without_first(&FIRST.without_first(&words));
    let words = SPACES.replace_all(&words, " ");
    let words = trim(&words);
    if words.is_empty() || ONLY_STOPS.test(words) {
        return String::new();
    }
    one_line(
        &with_first(words, |first| first.to_uppercase().to_string()),
        most,
    )
}

fn with_first(text: &str, said: impl Fn(char) -> String) -> String {
    let mut chars = text.chars();
    chars.next().map(said).unwrap_or_default() + chars.as_str()
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// A pull request by its own short name (`#773`, or `!773`) said as "it", with the "PR " before it where `named`.
fn as_it(text: &str, own: &str, named: bool) -> String {
    // Where `rest` starts with the name, and no word goes on after it.
    let own_at = |rest: &str| -> Option<usize> {
        let mut found = rest.char_indices();
        let mut any = true;
        for expected in own.chars() {
            let (_, c) = found.next()?;
            let either = any && matches!(expected, '#' | '!');
            any &= !either;
            if !(c == expected || (either && matches!(c, '#' | '!'))) {
                return None;
            }
        }
        let after = found.next();
        let ends =
            own.chars().last().is_some_and(is_word) != after.is_some_and(|(_, c)| is_word(c));
        ends.then(|| after.map_or(rest.len(), |(at, _)| at))
    };
    let mut said = String::with_capacity(text.len());
    let mut before: Option<char> = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let mut found = None;
        if named && !before.is_some_and(is_word) {
            found = (["PR ", "MR ", "pull request "].into_iter())
                .find_map(|word| own_at(rest.strip_prefix(word)?).map(|end| word.len() + end));
        }
        if found.is_none() && !before.is_some_and(|c| is_word(c) || matches!(c, '#' | '!')) {
            found = own_at(rest);
        }
        let end = found.filter(|end| *end > 0);
        let (taken, after) = rest.split_at(end.unwrap_or(c.len_utf8()));
        said.push_str(if end.is_some() { "it" } else { taken });
        before = taken.chars().last();
        rest = after;
    }
    said
}

/// Why a merge is held, in a few words: its first clause, the tool that held it and the record's "the person" said as
/// "you", its own pull request as "it". Empty where nothing plain is left.
fn hold_words(reason: &str, own: Option<&str>) -> String {
    let clause = REASON.find(reason).map_or(reason, |(at, _)| &reason[..at]);
    let clause = WITH_A_TOOL.replace_all(clause, "");
    let clause = THE_PERSON.replace_all(&THE_PERSONS.replace_all(&clause, "your"), "you");
    let plain = plain_text(&clause, usize::MAX);
    let plain = plain.strip_suffix('.').unwrap_or(&plain);
    let it = own.map_or_else(|| plain.to_owned(), |own| as_it(plain, own, false));
    with_first(&it, |first| first.to_lowercase().to_string())
}

fn same_url(a: &str, b: &str) -> bool {
    let bare = |url: &str| SLASHES.without_first(url).to_lowercase();
    bare(a) == bare(b)
}

fn is(change: Option<&Change>, key: &str) -> bool {
    change.and_then(|change| change.get(key)) == Some(&Value::Bool(true))
}

fn said<'c>(change: &'c Change, key: &str) -> &'c str {
    change.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A merge the person asked for, from where the merge line last read it stands, else from its pull request as the card
/// shows it. `of` names it, with a space before, where the card doesn't.
fn merge_line(
    errand: &Errand,
    change: Option<&Change>,
    of: &str,
    queue_shown: bool,
) -> Option<String> {
    let way = (errand.waits.iter().map(|wait| text(wait, "kind"))).find(|kind| {
        [
            "merge_queue",
            "merge_train",
            "merge_line",
            "merge_in_flight",
        ]
        .contains(kind)
    });
    let queue = if way == Some("merge_train") {
        "merge train"
    } else {
        "merge queue"
    };
    let named = if of.is_empty() {
        String::new()
    } else {
        format!(":{of}")
    };
    let its = if of.is_empty() {
        " its".to_owned()
    } else {
        format!("{of}’s")
    };
    let queued = || (!queue_shown).then(|| format!("In the {queue}{named}"));
    if errand.paused {
        let own = change.map(|change| said(change, "short"));
        let why =
            (errand.reason.as_deref()).map_or_else(String::new, |reason| hold_words(reason, own));
        let line = if why.is_empty() {
            format!("Merge{of} on hold")
        } else {
            format!("On hold: {why}")
        };
        return Some(one_line(&line, LINE_MOST));
    }
    if change.is_some_and(|change| said(change, "state") != "open") {
        return None;
    }
    match errand.stands.as_deref() {
        // Landed: over, whoever its step's turn still has to say so to.
        Some("settle" | "merged") => return None,
        Some("queued") => return queued(),
        Some("conflict") => return Some(format!("Merges{of} once its conflict is settled")),
        Some("stuck") => return Some(format!("Can’t bring{its} branch up to date")),
        Some("update") => return Some(format!("Bringing{its} branch up to date")),
        Some("behind") => return Some(format!("Waiting its turn to merge{of}")),
        Some("ahead") => return Some(format!("Merges{of} after the merge ahead")),
        Some("automerge") => return Some(format!("Auto-merges{of} once checks pass")),
        Some("merge" | "auto" | "merging") => return Some(format!("Merging{of}")),
        Some("enqueue") => return Some(format!("Going into the {queue}{named}")),
        Some("empty") => return Some(format!("No commits to merge{of}")),
        Some("checks" | "red") => return Some(format!("Merges{of} once checks pass")),
        _ => {}
    }
    // Not read by the line yet: from the pull request as the card shows it.
    if is(change, "queued") {
        return queued();
    }
    if is(change, "conflicts") {
        return Some(format!("Merges{of} once its conflict is settled"));
    }
    let checks = change.and_then(|change| change.get("checks"));
    match checks.map(|checks| text(checks, "outcome")) {
        Some("passed" | "none") if matches!(way, Some("merge_queue" | "merge_train")) => {
            Some(format!("Going into the {queue}{named}"))
        }
        Some("passed" | "none") => Some(format!("Merges{of} next")),
        _ => Some(format!("Merges{of} once checks pass")),
    }
}

/// Whether a kept merge goes on by itself: not on hold, what it waits for of its task come, no earlier step of its errand
/// in the way, and the line waiting on checks, the queue or its turn, or merging, or not at it yet.
pub fn merge_goes(errand: &Errand) -> bool {
    let going = |stands: &str| {
        matches!(
            stands,
            "queued"
                | "checks"
                | "automerge"
                | "merging"
                | "merge"
                | "auto"
                | "enqueue"
                | "update"
                | "behind"
                | "ahead"
                | "wait"
                | "merged"
        )
    };
    errand.tool == MERGE
        && !errand.paused
        && errand.due != Some(false)
        && !errand.blocked
        && errand.stands.as_deref().is_none_or(going)
}

/// Why a kept merge of the pull request named (`#773`) can't go on, as its task's change card says it beside Merge. None
/// where it goes on, or where its card says what is missing already.
pub fn not_merged_words(errand: &Errand, short: &str) -> Option<String> {
    if errand.tool != MERGE || merge_goes(errand) || errand.blocked {
        return None;
    }
    if !errand.paused {
        return errand.why.clone();
    }
    let why = as_it(&plain_reason(errand.reason.as_deref()), short, true);
    Some(if why.is_empty() {
        "Not merged: it’s on hold.".to_owned()
    } else {
        format!("Not merged: {why}.")
    })
}

/// Its own pull request, by its address, or the task's, which is the card's (`task:<slug>`).
fn is_ours(errand: &Errand, change: Option<&Change>) -> bool {
    change.is_some_and(|change| {
        same_url(&errand.target, said(change, "url")) || errand.target.starts_with("task:")
    })
}

/// Whether Althar carries a merge the person asked for of the card's own open pull request, with nothing in it theirs.
pub fn carries_merge(errands: &[Errand], change: Option<&Change>) -> bool {
    change.is_some_and(goes_by_itself)
        && (errands.iter()).any(|errand| merge_goes(errand) && is_ours(errand, change))
}

/// The one line a card has for its errands, or none: the merge of the pull request it shows first, then any other merge,
/// then the next step kept after. `queue_shown` where the card's own word says its pull request is in the merge queue.
pub fn errand_card_lines(
    errands: &[Errand],
    change: Option<&Change>,
    queue_shown: bool,
) -> Vec<String> {
    // One after a step that isn't done says nothing: that step does.
    let mut said: Vec<&Errand> = (errands.iter())
        .filter(|errand| errand.tool != MERGE || !errand.blocked)
        .collect();
    said.sort_by_key(
        |errand| match (errand.tool == MERGE, is_ours(errand, change)) {
            (false, _) => 2,
            (true, false) => 1,
            (true, true) => 0,
        },
    );
    for errand in said {
        let ours = is_ours(errand, change);
        let stuck =
            (errand.why.as_deref()).filter(|_| ours && !errand.paused && !merge_goes(errand));
        let line = match stuck {
            Some(why) => Some(plain_text(why.strip_suffix('.').unwrap_or(why), LINE_MOST)),
            // Its own pull request goes unnamed, as the chip names it; another is named short, #773, and any other target
            // not at all.
            None if errand.tool == MERGE && ours => merge_line(errand, change, "", queue_shown),
            None if errand.tool == MERGE => {
                let of =
                    short_of(&errand.target).map_or_else(String::new, |short| format!(" {short}"));
                merge_line(errand, None, &of, queue_shown)
            }
            None => other_line(errand),
        };
        if let Some(line) = line.filter(|line| !line.is_empty()) {
            return vec![line];
        }
        // What the card shows of its own pull request says where its merge stands: no other line stands in for it.
        if errand.tool == MERGE && ours {
            return Vec::new();
        }
    }
    Vec::new()
}

/// Any other step kept: what it does and what it waits for, in its agent's words or Althar's; none where neither has any.
fn other_line(errand: &Errand) -> Option<String> {
    let says = errand.says.as_deref();
    let known =
        ["push_tag", "approve_release_run", "publish_release"].contains(&errand.tool.as_str());
    if says.is_none_or(|says| trim(says).is_empty()) && !known {
        return None;
    }
    let step = said_step(errand);
    let what = step_words(&step);
    // A wait already over isn't said, nor one of a kind Althar has no words for.
    let waits = if errand.due == Some(true) {
        String::new()
    } else {
        waits_words(&step)
    };
    let line = if errand.paused {
        format!("{what} on hold")
    } else if waits.is_empty() {
        format!("{what} next")
    } else {
        format!("{what} {waits}")
    };
    Some(plain_text(&line, LINE_MOST))
}
