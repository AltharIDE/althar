//! Where a turn's time went (a task is a conversation plus parts, "Where a turn's time goes"), as its line says it: the
//! total, and, where one part took most of it and wasn't the agent's own work, that part after it, "Worked for 4m · 3m
//! 10s waiting for a place". Opening the line says every part. A block of the thread may hold several of the runtime's
//! turns, as a step's report and the words that close it: their times add up (the renderer's `shared/thread/turnTime.ts`).

use std::collections::{BTreeMap, HashMap, HashSet};

use althar_contract::{ThreadItem, TurnTime, TurnTimeStarting};
use althar_words::words;

use crate::shared::items::model::{id_of, turn_of};

/// Where a block's time went, its turns added up, in milliseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spent {
    pub total: f64,
    pub place: f64,
    pub session: f64,
    /// A session's first turn that handed it over to a fresh one, rather than starting it for the work.
    pub handover: bool,
    pub work: f64,
    pub tools: f64,
    /// In a task of several changes, where its commits went: each change by name, its commits added up, in the order
    /// first made.
    pub went: Vec<Went>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Went {
    pub name: String,
    pub commits: f64,
}

/// A part names itself on the line only where it took at least this long, and at least a quarter of the whole.
const NAMED_FROM: f64 = 10_000.0;

/// How long, as a turn's line says it: "12s", "3m 5s", "1h 4m".
pub fn duration(ms: f64) -> String {
    let seconds = (ms / 1000.0 + 0.5).floor().max(0.0);
    let said = &words().app.conversation.turn_time;
    if seconds < 60.0 {
        return said.seconds(seconds);
    }
    let minutes = (seconds / 60.0).floor();
    if minutes < 60.0 {
        return said.minutes(minutes, seconds % 60.0);
    }
    said.hours((minutes / 60.0).floor(), minutes % 60.0)
}

/// The runtime's turns, by id, as a snapshot carries them.
pub fn turns_by_id(turns: Option<&[TurnTime]>) -> HashMap<String, TurnTime> {
    turns
        .unwrap_or_default()
        .iter()
        .map(|turn| (turn.id.clone(), turn.clone()))
        .collect()
}

/// Each item's turn, by the item's id.
pub fn turn_of_items(items: &[ThreadItem]) -> BTreeMap<String, String> {
    items
        .iter()
        .filter_map(|item| Some((id_of(item).to_owned(), turn_of(item)?.to_owned())))
        .collect()
}

/// Where the time went of the turns its items came in, added up; none where none of them kept it.
pub fn spent_of<'a>(
    turns: impl IntoIterator<Item = &'a str>,
    kept: &HashMap<String, TurnTime>,
) -> Option<Spent> {
    let mut found = false;
    let mut sum = Spent::default();
    let mut seen: HashSet<&str> = HashSet::new();
    for id in turns {
        if !seen.insert(id) {
            continue;
        }
        let Some(turn) = kept.get(id) else { continue };
        found = true;
        sum.place += turn.place.get();
        sum.session += turn.session.get();
        sum.handover |= turn.starting == Some(TurnTimeStarting::Handover);
        sum.work += turn.work.get();
        sum.tools += turn.tools.get();
        for one in turn.changes.iter().flatten() {
            match sum.went.iter_mut().find(|went| went.name == one.name) {
                Some(went) => went.commits += one.commits.get(),
                None => sum.went.push(Went {
                    name: one.name.clone(),
                    commits: one.commits.get(),
                }),
            }
        }
    }
    found.then(|| {
        sum.total = sum.place + sum.session + sum.work;
        sum
    })
}

/// A part of a turn's time.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Place,
    Session,
    Thinking,
    Tools,
}

impl Part {
    /// How the line says a part that took `time`.
    fn said(self, spent: &Spent, time: &str) -> String {
        let said = &words().app.conversation.turn_time;
        match self {
            Part::Place => said.place(time),
            Part::Session if spent.handover => said.handover(time),
            Part::Session => said.starting(time),
            Part::Thinking => said.thinking(time),
            Part::Tools => said.tools(time),
        }
    }
}

/// Where the time went, a few words each part that took a second or more, in the order the turn spent it.
pub fn spent_words(spent: &Spent) -> Vec<String> {
    [
        (spent.place, Part::Place),
        (spent.session, Part::Session),
        (spent.work - spent.tools, Part::Thinking),
        (spent.tools, Part::Tools),
    ]
    .into_iter()
    .filter(|(ms, _)| *ms >= 1000.0)
    .map(|(ms, part)| part.said(spent, &duration(ms)))
    .collect()
}

/// Where its commits went, in a task of several changes: "2 commits to Lane heights", "2 commits to Lane heights, 1 to
/// Card sizes".
pub fn went_words(spent: &Spent) -> Option<String> {
    let (first, rest) = spent.went.split_first()?;
    let said = &words().app.conversation.turn_time;
    let mut parts = vec![said.commits_to(first.commits, &first.name)];
    parts.extend(rest.iter().map(|one| said.more_to(one.commits, &one.name)));
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    Some(said.went(&parts))
}

/// What a turn's line says after its total: the part that took most, where one did, and where its commits went.
pub fn line_of(spent: &Spent) -> Option<String> {
    let line: Vec<String> = [most_of(spent), went_words(spent)]
        .into_iter()
        .flatten()
        .collect();
    (!line.is_empty()).then(|| line.join(" · "))
}

/// The part that took most, where one did and it wasn't the agent's thinking and writing: what its line names after the
/// total.
pub fn most_of(spent: &Spent) -> Option<String> {
    // Thinking and writing is never named.
    let parts = [
        (spent.place, Some(Part::Place)),
        (spent.session, Some(Part::Session)),
        (spent.tools, Some(Part::Tools)),
        (spent.work - spent.tools, None),
    ];
    // `reduce`: the first part keeps its place unless a later one is longer.
    let (ms, named) = parts
        .into_iter()
        .reduce(|most, part| if part.0 > most.0 { part } else { most })?;
    let named = named?;
    (ms >= NAMED_FROM && ms * 4.0 >= spent.total).then(|| named.said(spent, &duration(ms)))
}
