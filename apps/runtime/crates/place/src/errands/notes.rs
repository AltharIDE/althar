//! The lines an errand itself leaves in its thread (packages/runtime/src/connections/errands/errandNotes.ts): kept, on
//! hold, going again, done, called off, still waiting.

use althar_kit::js::{is_space, length, patterns, slice_to, trim};

use super::labels::{NoteLink, add, label_of, subject};
use super::step_notes::{DETAILS_MOST, StepNote, TITLE_MOST, space_by, trimmed};
use super::step_words::{
    Plain, SaidStep, capital, lower, plain_reason, step_words, unstop, waits_words,
};

patterns! {
    MERGE = any_case(r"^Merge\s+(?:the\s+)?");
    A_VERSION = new(r"^v\d");
}

/// The reason Althar itself gives when it holds an errand for a wait it cannot watch; its lines say it in words instead.
pub const UNWATCHED_REASON: &str = "Althar cannot watch wait kinds:";

/// How many steps the kept line names before it counts the rest.
const NAMED_MOST: usize = 3;

fn with_waits(step: &SaidStep) -> String {
    let words = step_words(step);
    match waits_words(step).as_str() {
        "" => words,
        waits => format!("{words} {waits}"),
    }
}

/// Each step's target that has a label, where the line names it.
fn links_in(line: &str, steps: &[SaidStep]) -> Vec<NoteLink> {
    let mut links = Vec::new();
    for step in steps {
        if let Some(link) =
            label_of(subject(&step.target)).filter(|link| line.contains(&link.label))
        {
            add(&mut links, link);
        }
    }
    links
}

/// One merge an errand still has to make: its pull request as people say it (#1224), or its task's name while it has none.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct MergeLeft {
    pub label: String,
    pub url: Option<String>,
    /// Its task, where it has one: what tells it from another merge of the same name until its pull request is known.
    pub task: Option<String>,
    /// What it waits for, as "once its checks pass"; empty where it waits on nothing.
    pub once: String,
}

/// A task a step is of: its id, and its title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OfTask {
    pub id: String,
    pub title: Option<String>,
}

/// A step of an errand that may be done, and its task.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standing {
    pub step: SaidStep,
    pub done: bool,
    pub task: Option<OfTask>,
}

/// What an errand that only merges still has to merge, in order; none for an errand that does anything else, whose lines
/// stand as they are. A step with no pull request to name goes by its task's name, else its own words.
pub fn merges_left(steps: &[Standing]) -> Option<Vec<MergeLeft>> {
    if steps.is_empty() || steps.iter().any(|of| of.step.tool != "merge_pull_request") {
        return None;
    }
    let left = steps.iter().filter(|of| !of.done).map(|of| {
        let link = label_of(subject(&of.step.target));
        let titled = of.task.as_ref().and_then(|task| task.title.clone());
        MergeLeft {
            label: (link.as_ref().map(|link| link.label.clone()))
                .or(titled)
                .unwrap_or_else(|| MERGE.without_first(&step_words(&of.step))),
            url: link.map(|link| link.url),
            task: of.task.as_ref().map(|task| task.id.clone()),
            once: waits_words(&of.step),
        }
    });
    Some(left.collect())
}

/// Steps in order as one phrase: the first (with its waits, where asked), then the next two, then a count of the rest.
fn in_order(steps: &[SaidStep], waits: bool) -> String {
    let Some((first, rest)) = steps.split_first() else {
        return String::new();
    };
    let mut then: Vec<String> = (rest.iter().take(NAMED_MOST - 1))
        .map(|step| lower(&step_words(step)))
        .collect();
    match rest.len() - then.len() {
        0 => {}
        1 => then.push("1 more step".to_owned()),
        more => then.push(format!("{more} more steps")),
    }
    let mut said = lower(&if waits {
        with_waits(first)
    } else {
        step_words(first)
    });
    for step in then {
        said.push_str(", then ");
        said.push_str(&step);
    }
    said
}

/// A line cut to the longest a line may be, at a word, with an ellipsis.
fn fit(line: &str, most: usize) -> String {
    if length(line) <= most {
        return line.to_owned();
    }
    let word = usize::try_from(space_by(line, most - 1)).unwrap_or(0);
    let cut = slice_to(line, word.max(most / 2));
    format!("{}…", cut.trim_end_matches(is_space))
}

/// The line Althar says when it keeps an errand: its steps in plain words, in order, with what the first waits for (each
/// later one waits for the one before). The person's own words and every step with its waits fold under it.
pub fn kept_note(words: &str, steps: &[SaidStep]) -> StepNote {
    if steps.is_empty() {
        return StepNote {
            title: "Kept your errand".to_owned(),
            links: Vec::new(),
            details: None,
        };
    }
    let title = fit(
        &format!("Kept your errand: {}", in_order(steps, true)),
        TITLE_MOST,
    );
    let mut details = format!("You said: “{}”\n", trim(words));
    for (at, step) in steps.iter().enumerate() {
        details.push_str(&format!("\n{}. {}", at + 1, with_waits(step)));
    }
    StepNote {
        links: links_in(&title, steps),
        title,
        details: Some(trimmed(&details, DETAILS_MOST)),
    }
}

/// A step's note, said where its errand stands after it: the step that comes next, or that the errand is done.
pub fn after_step(note: StepNote, next: Option<&SaidStep>) -> StepNote {
    let said = unstop(&note.title);
    let title = match next {
        None => format!("{said}. Errand done"),
        Some(next) => format!("{said}. Next: {}", lower(&step_words(next))),
    };
    let mut links = note.links;
    for link in links_in(&title, next.map_or(&[], std::slice::from_ref)) {
        add(&mut links, link);
    }
    StepNote {
        title,
        links,
        details: note.details,
    }
}

/// A line of a lead, what the errand is, and why, cut to the longest a line may be. The reason is kept: the steps are cut
/// first, down to what leaves the reason room. Whatever was cut folds under Details, whole.
fn compose(lead: &str, what: &str, because: &str, tail: &str) -> (String, Option<String>) {
    let closing = if tail.is_empty() { 0 } else { length(tail) + 2 };
    let room = TITLE_MOST - closing;
    let line = |what: &str, because: &str| {
        let what = if what.is_empty() {
            String::new()
        } else {
            format!(": {what}")
        };
        let because = if because.is_empty() {
            String::new()
        } else {
            format!(" — {because}")
        };
        format!("{lead}{what}{because}")
    };
    let join = |head: String| match tail {
        "" => head,
        tail if head.ends_with('…') => format!("{head} {tail}"),
        tail => format!("{head}. {tail}"),
    };
    let whole = line(what, because);
    if length(&whole) <= room {
        return (join(whole), None);
    }
    let left = |taken: usize| room.saturating_sub(taken);
    let reason = if because.is_empty() {
        String::new()
    } else {
        fit(
            because,
            (room / 2).max(left(length(lead) + 2 + length(what) + 3)),
        )
    };
    let after = if reason.is_empty() {
        0
    } else {
        length(&reason) + 3
    };
    let steps = fit(what, left(length(lead) + 2 + after).max(24));
    let head = fit(&line(&steps, &reason), room);
    (join(head), Some(trimmed(&join(whole), DETAILS_MOST)))
}

/// A composed line as a note, its links those its steps have.
fn composed(line: (String, Option<String>), steps: &[SaidStep]) -> StepNote {
    let (title, details) = line;
    StepNote {
        links: links_in(&title, steps),
        title,
        details,
    }
}

/// An errand put on hold, in the person's words: what is left of it (the held step first), why in a phrase they know, and
/// what they can do. The reason the agents read stays on the errand, not here.
pub fn held_note(steps: &[SaidStep], reason: Option<&str>, plain: Option<&Plain>) -> StepNote {
    on_hold(steps, reason, plain, "Errand on hold")
}

fn on_hold(
    steps: &[SaidStep],
    reason: Option<&str>,
    plain: Option<&Plain>,
    lead: &str,
) -> StepNote {
    let why = plain.map_or_else(|| plain_reason(reason), |plain| plain.why.clone());
    let can = plain
        .and_then(|plain| plain.can.as_deref())
        .unwrap_or("Say go ahead to continue.");
    composed(compose(lead, &in_order(steps, false), &why, can), steps)
}

/// An errand called off: what it was, and why where it was not the person's own word.
pub fn called_off_note(steps: &[SaidStep], reason: Option<&str>, by_person: bool) -> StepNote {
    let why = if by_person {
        String::new()
    } else {
        plain_reason(reason)
    };
    let line = compose("Errand called off", &in_order(steps, false), &why, "");
    composed(line, steps)
}

/// What has happened to one of a held errand's steps, as the host shows it now: "v0.9.0 is tagged already", "#957 is
/// open".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Happened {
    pub said: String,
    pub links: Vec<NoteLink>,
}

/// What happened's links that a line names, each once.
fn links_of<'a>(said: impl Iterator<Item = &'a Happened>, title: &str) -> Vec<NoteLink> {
    let mut links = Vec::new();
    for link in said.flat_map(|one| &one.links) {
        add(&mut links, link.clone());
    }
    links.retain(|link| title.contains(&link.label));
    links
}

fn said_all<'a>(happened: impl Iterator<Item = &'a Happened>) -> String {
    let said: Vec<&str> = happened.map(|one| one.said.as_str()).collect();
    said.join("; ")
}

/// A held errand that closed by itself, since what it waited on has happened: done, where every step left was done
/// already; else closed, where the next step's wait came while Althar couldn't watch for it, so that step and those after
/// it are the person's to ask for again.
pub fn settled_note(done: &[Happened], left: Option<(&[SaidStep], &Happened)>) -> StepNote {
    // A merge said done already isn't said again as what the next step waited for.
    let new = (left.map(|(_, happened)| happened))
        .filter(|happened| !done.iter().any(|one| one.said.starts_with(&happened.said)));
    let said = || done.iter().chain(new);
    let what = said_all(said());
    let line = match left {
        None => format!("Errand done: {what}"),
        Some((steps, _)) => format!(
            "Errand closed: {what}, which Althar couldn’t watch for. Ask again to {}.",
            in_order(steps, false)
        ),
    };
    let title = fit(&line, TITLE_MOST);
    StepNote {
        links: links_of(said(), &title),
        title,
        details: None,
    }
}

/// An errand that can't go on, said once: what it was to do, what happened that stops it ("its run on v0.11.0 failed"),
/// and what the person can do. Steps done already on the way, by someone else, are said first.
pub fn ended_note(
    done: &[Happened],
    steps: &[SaidStep],
    happened: &Happened,
    can: &str,
) -> StepNote {
    let all = || done.iter().chain([happened]);
    let because = said_all(all());
    let line = compose("Errand closed", &in_order(steps, false), &because, can);
    with_happened(line, links_of_line(all()), steps)
}

/// An errand that waits on something only the person can do on the host, said once: what, and that it goes on after.
pub fn yours_note(steps: &[SaidStep], happened: &Happened, can: &str) -> StepNote {
    let what = in_order(steps, false);
    let line = compose("Errand waits on you", &what, &happened.said, can);
    with_happened(line, links_of_line(std::iter::once(happened)), steps)
}

fn links_of_line<'a>(
    said: impl Iterator<Item = &'a Happened>,
) -> impl FnOnce(&str) -> Vec<NoteLink> {
    let said: Vec<&Happened> = said.collect();
    move |title| links_of(said.into_iter(), title)
}

/// A composed line whose links are what happened's, then its steps'.
fn with_happened(
    line: (String, Option<String>),
    happened: impl FnOnce(&str) -> Vec<NoteLink>,
    steps: &[SaidStep],
) -> StepNote {
    let mut note = composed(line, steps);
    let of_steps = std::mem::take(&mut note.links);
    note.links = happened(&note.title);
    note.links.extend(of_steps);
    note
}

/// Steps someone else did already, while the errand goes on with the next: "v0.11.0 is published already. Next: …".
pub fn progress_note(done: &[Happened], next: &SaidStep) -> StepNote {
    let said = said_all(done.iter());
    // A tag starts as it is written (v0.11.0), never capitalised.
    let said = if A_VERSION.test(&said) {
        said
    } else {
        capital(&said)
    };
    let line = format!("{said}. Next: {}", lower(&step_words(next)));
    let title = fit(&line, TITLE_MOST);
    let mut links = links_of(done.iter(), &title);
    links.extend(links_in(&title, std::slice::from_ref(next)));
    StepNote {
        title,
        links,
        details: None,
    }
}

/// An errand the person set going again: what it goes on with.
pub fn resumed_note(steps: &[SaidStep]) -> StepNote {
    composed(
        compose("Errand resumed", &in_order(steps, true), "", ""),
        steps,
    )
}

/// Where an errand still waits, said once, where nothing has moved for days (`quiet`) or a check it needs is missing: its
/// steps to go and what the first waits for; quiet, that the person can call it off. Held, why it is on hold.
pub fn still_note(
    paused: bool,
    reason: Option<&str>,
    steps: &[SaidStep],
    plain: Option<&Plain>,
    quiet: Option<&str>,
) -> StepNote {
    if paused {
        return on_hold(steps, reason, plain, "Errand still on hold");
    }
    if let Some(quiet) = quiet {
        let because = format!("nothing new for {quiet}");
        let can = "Call it off if it’s no longer wanted.";
        let line = compose("Errand still waits", &in_order(steps, true), &because, can);
        return composed(line, steps);
    }
    let full = if steps.is_empty() {
        "Errand still waits".to_owned()
    } else {
        format!("Errand still waits to {}", in_order(steps, true))
    };
    let title = fit(&full, TITLE_MOST);
    let details = (title != full).then(|| trimmed(&full, DETAILS_MOST));
    composed((title, details), steps)
}
