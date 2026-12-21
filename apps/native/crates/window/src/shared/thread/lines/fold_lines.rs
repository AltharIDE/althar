//! What Althar did between two messages, as one quiet line (the renderer's `shared/thread/lines/foldLines.ts`). A thread's
//! blocks go in as they are worked out (`blocks`, `rounds`), and each run of small lines comes back as one block, which
//! says what happened in a few words and opens to the whole of it.
//!
//! A line folds only where this knows it went as it should: by its kind, or by the sentence the runtime wrote. Anything
//! else keeps its own place in the open: a warning, a failure that didn't recover before the next message, an errand on
//! hold, what waits for an answer, and any sentence not known here. A sentence the runtime words anew stands open again,
//! and is never lost.

use std::collections::HashMap;
use std::sync::LazyLock;

use althar_contract::{
    CheckLogShown, NoticeItemContent, NoticeItemContentRole, NoticeItemContentSeverity,
    NoticeItemContentSource, SettingChangeCard, ThreadItem,
};
use althar_words::words;
use regex::{Captures, Regex};

use crate::shared::items::model::id_of;
use crate::shared::thread::blocks::{ArrivalBlock, Block, common};
use crate::shared::thread::model::carried_on;
use crate::shared::thread::parts::notice_text;

/// What a line did, by the word the locale says it with (`words.app.conversation.systemLines.did`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Lost,
    Retried,
    Reconnected,
    CarriedOn,
    Restarted,
    StartedAgain,
    Compacted,
    CompactingStopped,
    CompactingFailed,
    Kept,
    Queued,
    WillMerge,
    Merged,
    Closed,
    Ready,
    Found,
    Followed,
    Tagged,
    Pushed,
    ForcePushed,
    Shipped,
    ApprovedRun,
    Published,
    ChecksPassed,
    ChecksFailed,
    ChecksTaken,
    ChecksFixed,
    Conflicted,
    Resolved,
    Model,
    Effort,
    Setting,
}

impl Act {
    /// What the line says it did, of what, and how often.
    pub fn did(self, on: &[&str], times: usize) -> String {
        let did = &words().app.conversation.system_lines.did;
        match self {
            Act::Lost => did.lost(on),
            Act::Retried => did.retried(on),
            Act::Reconnected => did.reconnected(),
            Act::CarriedOn => did.carried_on(),
            Act::Restarted => did.restarted(),
            Act::StartedAgain => did.started_again(),
            Act::Compacted => did.compacted(),
            Act::CompactingStopped => did.compacting_stopped(),
            Act::CompactingFailed => did.compacting_failed(),
            Act::Kept => did.kept(on, times as f64),
            Act::Queued => did.queued(on),
            Act::WillMerge => did.will_merge(on),
            Act::Merged => did.merged(on),
            Act::Closed => did.closed(on),
            Act::Ready => did.ready(on),
            Act::Found => did.found(on),
            Act::Followed => did.followed(on),
            Act::Tagged => did.tagged(on),
            Act::Pushed => did.pushed(on),
            Act::ForcePushed => did.force_pushed(on),
            Act::Shipped => did.shipped(on),
            Act::ApprovedRun => did.approved_run(on),
            Act::Published => did.published(on),
            Act::ChecksPassed => did.checks_passed(on),
            Act::ChecksFailed => did.checks_failed(on),
            Act::ChecksTaken => did.checks_taken(),
            Act::ChecksFixed => did.checks_fixed(),
            Act::Conflicted => did.conflicted(on),
            Act::Resolved => did.resolved(),
            Act::Model => did.model(on),
            Act::Effort => did.effort(on),
            Act::Setting => did.setting(on),
        }
    }

    /// The act's name as the renderer spells it.
    pub fn name(self) -> &'static str {
        match self {
            Act::Lost => "lost",
            Act::Retried => "retried",
            Act::Reconnected => "reconnected",
            Act::CarriedOn => "carriedOn",
            Act::Restarted => "restarted",
            Act::StartedAgain => "startedAgain",
            Act::Compacted => "compacted",
            Act::CompactingStopped => "compactingStopped",
            Act::CompactingFailed => "compactingFailed",
            Act::Kept => "kept",
            Act::Queued => "queued",
            Act::WillMerge => "willMerge",
            Act::Merged => "merged",
            Act::Closed => "closed",
            Act::Ready => "ready",
            Act::Found => "found",
            Act::Followed => "followed",
            Act::Tagged => "tagged",
            Act::Pushed => "pushed",
            Act::ForcePushed => "forcePushed",
            Act::Shipped => "shipped",
            Act::ApprovedRun => "approvedRun",
            Act::Published => "published",
            Act::ChecksPassed => "checksPassed",
            Act::ChecksFailed => "checksFailed",
            Act::ChecksTaken => "checksTaken",
            Act::ChecksFixed => "checksFixed",
            Act::Conflicted => "conflicted",
            Act::Resolved => "resolved",
            Act::Model => "model",
            Act::Effort => "effort",
            Act::Setting => "setting",
        }
    }
}

/// A word of a line that is a link, and where it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub label: String,
    pub url: String,
    pub at: Option<f64>,
}

/// What a line opens to: its sentence with what it is built on, the summary a compaction kept, or a setting with its Undo.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum LineMore {
    Said {
        text: String,
        links: Vec<Link>,
        details: Option<String>,
        logs: Option<Vec<CheckLogShown>>,
    },
    Summary {
        text: String,
    },
    Setting {
        change: SettingChangeCard,
    },
}

/// One thing that happened.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Its item's id, so a search or a link finds the block that holds it.
    pub id: String,
    pub act: Act,
    /// What it was done to: #1571, v0.9.0, a model.
    pub on: Vec<String>,
    /// Where each of those is, for those that are links.
    pub links: Vec<Link>,
    /// How often the same news came, one after the other.
    pub times: usize,
    /// When, as an instant; none where its item is kept current and says only when it was made.
    pub at: Option<String>,
    /// The one fact that goes with it where it is said on its own: how far the context went.
    pub note: Option<String>,
    /// It goes on now, in words.
    pub going: Option<String>,
    pub more: Option<LineMore>,
}

/// A run of small lines, as one.
#[derive(Clone, Debug, PartialEq)]
pub struct LinesBlock {
    pub id: String,
    pub lines: Vec<Line>,
    /// What goes on now, at its end: the context compacting, the connection awaited.
    pub now: Option<String>,
}

/// A block a run of lines can be made of and be put back into: the thread's blocks, and a task's rounds.
pub trait Foldable: Sized {
    fn kind(&self) -> &'static str;
    fn id(&self) -> &str;
    fn as_arrival(&self) -> Option<&ArrivalBlock>;
    fn from_lines(lines: LinesBlock) -> Self;
    fn as_lines(&self) -> Option<&LinesBlock>;
    fn lines_mut(&mut self) -> Option<&mut LinesBlock>;
}

impl Foldable for Block {
    fn kind(&self) -> &'static str {
        Block::kind(self)
    }

    fn id(&self) -> &str {
        Block::id(self)
    }

    fn as_arrival(&self) -> Option<&ArrivalBlock> {
        match self {
            Block::Arrival(arrival) => Some(arrival),
            _ => None,
        }
    }

    fn from_lines(lines: LinesBlock) -> Self {
        Block::Lines(lines)
    }

    fn as_lines(&self) -> Option<&LinesBlock> {
        match self {
            Block::Lines(lines) => Some(lines),
            _ => None,
        }
    }

    fn lines_mut(&mut self) -> Option<&mut LinesBlock> {
        match self {
            Block::Lines(lines) => Some(lines),
            _ => None,
        }
    }
}

/// The kinds of block a small line is drawn as; a notice drawn any other way (an offer, a folder gone) isn't one.
fn small(kind: &str) -> bool {
    matches!(
        kind,
        "divider" | "althar" | "compacted" | "arrival" | "setting" | "merge_line" | "work_step"
    )
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern of the sentences the runtime writes")
}

/// A pull request as people say it, where words name one: #12, !12.
fn ref_in(said: &str) -> Option<String> {
    static REF: LazyLock<Regex> = LazyLock::new(|| pattern(r"[#!]\d+"));
    REF.find(said).map(|found| found.as_str().to_owned())
}

fn refs(said: &str) -> Vec<String> {
    ref_in(said).into_iter().collect()
}

/// A sentence the runtime writes of what went as it should, with what it did and what to.
struct Said {
    is: Regex,
    act: Act,
    on: fn(&Captures) -> Vec<String>,
    /// Most hold more than a few words can say, and open to the whole; one marked whole is all in its few words.
    whole: bool,
}

fn nothing(_: &Captures) -> Vec<String> {
    Vec::new()
}

fn first(found: &Captures) -> Vec<String> {
    vec![found.get(1).map_or("", |one| one.as_str()).to_owned()]
}

fn ref_of_all(found: &Captures) -> Vec<String> {
    refs(&found[0])
}

/// The sentences the runtime writes of what went as it should, each with what it did and what to.
static SAID: LazyLock<Vec<Said>> = LazyLock::new(|| {
    let said = |is: &str, act, on: fn(&Captures) -> Vec<String>, whole| Said {
        is: pattern(is),
        act,
        on,
        whole,
    };
    vec![
        said(r"^Lost the connection to (.+)\.$", Act::Lost, first, true),
        said(
            r"^(.+) failed\. Trying again in .+\.$",
            Act::Retried,
            first,
            false,
        ),
        said(
            r"^The connection is back\.$",
            Act::Reconnected,
            nothing,
            true,
        ),
        said(
            r"^What stopped it is gone: carrying on\.$",
            Act::CarriedOn,
            nothing,
            true,
        ),
        said(
            r"^Started again after its agent stopped on its own\.$",
            Act::StartedAgain,
            nothing,
            false,
        ),
        // `Compacted (?!the context of )` is checked beside it: this pattern has no look-ahead.
        said(r"^Compacted .+[’']s context", Act::Compacted, nothing, true),
        said(r"^Kept your errand\b", Act::Kept, nothing, false),
        said(
            r"^(?:.+ put )?(?:PR |MR )?[#!]\d+ (?:is )?in \S+ merge (?:queue|train) at ",
            Act::Queued,
            ref_of_all,
            false,
        ),
        said(
            r"^Auto-merge is on for .*?[#!]\d+",
            Act::WillMerge,
            ref_of_all,
            false,
        ),
        said(
            r"^Merged (?:PR |MR )?[#!]\d+",
            Act::Merged,
            ref_of_all,
            false,
        ),
        said(
            r"^Its task’s pull request is ([#!]\d+)",
            Act::Found,
            ref_of_all,
            false,
        ),
        said(
            r"^Following (?:PR |MR )?([#!]\d+)",
            Act::Followed,
            ref_of_all,
            false,
        ),
        said(r"^Pushed tag (\S+) to \S+\.$", Act::Tagged, first, true),
        said(r"^Pushed the tag (\S+) on ", Act::Tagged, first, false),
        said(r"^Pushed (\S+|\d+ branches)\.$", Act::Pushed, first, true),
        said(r"^Force-pushed to (.+)\.$", Act::ForcePushed, first, true),
        said(
            r"^Approved .+ for .+ on (\S+): it goes on now",
            Act::ApprovedRun,
            first,
            false,
        ),
        said(
            r"^Published (\S+?)(?:: \S+)?\. Everyone who can see the repository",
            Act::Published,
            first,
            false,
        ),
        said(
            r"^The lead resolved the conflict with .+(?:, and pushed .+|\. It goes up with Ship)\.$",
            Act::Resolved,
            nothing,
            false,
        ),
        said(
            r"^The lead fixed the checks on the merge(?:, and pushed .+|\. It goes up with Ship)\.$",
            Act::ChecksFixed,
            nothing,
            false,
        ),
        said(r"^Model changed to (.+)\.$", Act::Model, first, true),
        said(r"^Effort changed to (.+)\.$", Act::Effort, first, true),
    ]
});

/// What a notice's sentence says it did.
struct Read {
    act: Act,
    on: Vec<String>,
    whole: bool,
}

fn read_notice(content: &NoticeItemContent) -> Option<Read> {
    static WITH_LEAD: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"^The lead (?:is (?:resolving|fixing)|resolves|fixes) "));
    static FAILED_ON: LazyLock<Regex> = LazyLock::new(|| pattern(r" failed\b.* on "));
    let title = &content.title;
    if content.source != NoticeItemContentSource::Runtime
        || content.severity != NoticeItemContentSeverity::Info
    {
        return None;
    }
    if content.task.is_some() || content.offer.is_some() || content.copy.is_some() {
        return None;
    }
    if carried_on(content.source.as_str(), title) {
        return Some(Read {
            act: Act::Restarted,
            on: Vec::new(),
            whole: true,
        });
    }
    if let Some(step) = &content.step {
        let act = match step.kind.as_str() {
            "shipped" => Act::Shipped,
            "merged" => Act::Merged,
            _ => return None,
        };
        return Some(Read {
            act,
            on: vec![ref_in(&step.branch).unwrap_or_else(|| step.name.clone())],
            whole: false,
        });
    }
    if content
        .description
        .as_deref()
        .is_some_and(|description| WITH_LEAD.is_match(description))
    {
        if title.contains(" conflicts with ") {
            return Some(Read {
                act: Act::Conflicted,
                on: refs(title),
                whole: false,
            });
        }
        if FAILED_ON.is_match(title) {
            return Some(Read {
                act: Act::ChecksTaken,
                on: Vec::new(),
                whole: false,
            });
        }
    }
    for each in SAID.iter() {
        if let Some(found) = each.is.captures(title) {
            // Compacted the context of another: not a compaction of this one's.
            if each.act == Act::Compacted && title.starts_with("Compacted the context of ") {
                continue;
            }
            return Some(Read {
                act: each.act,
                on: (each.on)(&found),
                whole: each.whole,
            });
        }
    }
    None
}

fn bare(id: &str, at: Option<String>, act: Act, on: Vec<String>) -> Line {
    Line {
        id: id.to_owned(),
        act,
        on,
        links: Vec::new(),
        times: 1,
        at,
        note: None,
        going: None,
        more: None,
    }
}

/// News from the code host, as its block has it: the latest of those that say the same, and how often it came.
fn arrival_line(block: &ArrivalBlock) -> Option<Line> {
    let arrival = &block.arrival;
    let name = ref_in(&arrival.r#where).unwrap_or_else(|| arrival.r#where.clone());
    let links: Vec<Link> = arrival
        .url
        .iter()
        .map(|url| Link {
            label: name.clone(),
            url: url.clone(),
            at: None,
        })
        .collect();
    let whole = |text: String, logs: Option<&Vec<CheckLogShown>>| LineMore::Said {
        text,
        links: links.clone(),
        details: None,
        logs: logs.filter(|logs| !logs.is_empty()).cloned(),
    };
    let line = |act| Line {
        times: block.count,
        links: links.clone(),
        ..bare(&block.id, Some(block.when.clone()), act, vec![name.clone()])
    };
    match arrival.kind.as_str() {
        kind @ ("merged" | "closed" | "ready") => {
            let arrived = &words().app.conversation.system_lines.arrived;
            let from = arrival.from.as_deref();
            let text = match kind {
                "merged" => arrived.merged(from, &arrival.r#where),
                "closed" => arrived.closed(from, &arrival.r#where),
                _ => arrived.ready(from, &arrival.r#where),
            };
            Some(Line {
                more: from.is_some().then(|| whole(text, None)),
                ..line(match kind {
                    "merged" => Act::Merged,
                    "closed" => Act::Closed,
                    _ => Act::Ready,
                })
            })
        }
        "checks" => {
            let failed = arrival.failed.is_some_and(|failed| failed.get() > 0.0);
            let optional = arrival.optional.clone().unwrap_or_default();
            let said = &words().app.conversation.thread_blocks;
            let failing: Vec<&str> = arrival.failing.iter().map(String::as_str).collect();
            let optional: Vec<&str> = optional.iter().map(String::as_str).collect();
            let mut parts: Vec<String> = Vec::new();
            if !failing.is_empty() {
                parts.push(said.failing(&failing));
            }
            if !optional.is_empty() {
                parts.push(said.optional(&optional));
            }
            let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
            let about = said.checks_said(&parts);
            Some(Line {
                more: (!(about.is_empty() && arrival.logs.is_empty()))
                    .then(|| whole(about, Some(&arrival.logs))),
                ..line(if failed {
                    Act::ChecksFailed
                } else {
                    Act::ChecksPassed
                })
            })
        }
        _ => None,
    }
}

fn compaction_line(id: &str, at: &str, content: &NoticeItemContent) -> Line {
    let compaction = content.compaction.as_ref();
    let status = compaction.map_or("completed", |compaction| compaction.status.as_str());
    let summary = compaction
        .and_then(|compaction| compaction.summary.as_deref())
        .filter(|summary| !summary.is_empty())
        .map(|summary| LineMore::Summary {
            text: summary.to_owned(),
        });
    let at = Some(at.to_owned());
    match status {
        "in_progress" => Line {
            going: Some(words().app.conversation.system_lines.compacting.to_owned()),
            ..bare(id, at, Act::Compacted, Vec::new())
        },
        // Why, in the agent's own words, is as long as they are: a row opens to it.
        "failed" => Line {
            more: compaction
                .and_then(|compaction| compaction.error.as_deref())
                .filter(|error| !error.is_empty())
                .map(|error| LineMore::Said {
                    text: error.to_owned(),
                    links: Vec::new(),
                    details: None,
                    logs: None,
                }),
            ..bare(id, at, Act::CompactingFailed, Vec::new())
        },
        "cancelled" => Line {
            more: summary,
            ..bare(id, at, Act::CompactingStopped, Vec::new())
        },
        _ => Line {
            note: content
                .description
                .clone()
                .filter(|description| !description.is_empty()),
            more: summary,
            ..bare(id, at, Act::Compacted, Vec::new())
        },
    }
}

/// An item as a small line, where it is one that went as it should, or may yet be found to have.
fn line_of(item: &ThreadItem) -> Option<Line> {
    let id = id_of(item);
    let at = common(item)?.created_at;
    match item {
        ThreadItem::MergeLineItem(item) => {
            let rows = &item.content.rows;
            if rows.is_empty() || rows.iter().any(|row| row.state.as_str() != "merged") {
                return None;
            }
            let links: Vec<Link> = rows
                .iter()
                .map(|row| Link {
                    label: format!("#{}", row.number.get()),
                    url: row.url.clone(),
                    at: None,
                })
                .collect();
            Some(Line {
                links: links.clone(),
                ..bare(
                    id,
                    None,
                    Act::Merged,
                    links.iter().map(|link| link.label.clone()).collect(),
                )
            })
        }
        ThreadItem::SettingItem(item) => {
            if item.content.state.as_str() != "done" {
                return None;
            }
            Some(Line {
                more: Some(LineMore::Setting {
                    change: item.content.clone(),
                }),
                ..bare(
                    id,
                    Some(at.to_owned()),
                    Act::Setting,
                    item.content
                        .moves
                        .iter()
                        .map(|each| each.label.clone())
                        .collect(),
                )
            })
        }
        ThreadItem::NoticeItem(item) => {
            let content = &item.content;
            if content.role == Some(NoticeItemContentRole::Compacted) {
                return Some(compaction_line(id, at, content));
            }
            let read = read_notice(content)?;
            let links = content.links.clone().unwrap_or_default();
            let all = read.whole
                && content.description.is_none()
                && content.details.is_none()
                && !content.title.contains(". Next: ");
            let logs = content.logs.clone().unwrap_or_default();
            static COMPACTED: LazyLock<Regex> = LazyLock::new(|| pattern(r": (.+)\.$"));
            let compacted = (read.act == Act::Compacted)
                .then(|| COMPACTED.captures(&content.title))
                .flatten()
                .map(|found| found[1].to_owned());
            let as_link = |link: &althar_contract::NoticeItemContentLink| Link {
                label: link.label.clone(),
                url: link.url.clone(),
                at: link.at.map(|at| at.get()),
            };
            Some(Line {
                links: links
                    .iter()
                    .filter(|link| read.on.contains(&link.label))
                    .map(|link| Link {
                        label: link.label.clone(),
                        url: link.url.clone(),
                        at: None,
                    })
                    .collect(),
                note: compacted,
                more: (!all).then(|| LineMore::Said {
                    text: notice_text(content),
                    links: links.iter().map(as_link).collect(),
                    details: content.details.clone(),
                    logs: (!logs.is_empty()).then_some(logs),
                }),
                ..bare(id, Some(at.to_owned()), read.act, read.on)
            })
        }
        _ => None,
    }
}

/// What a later line makes old news, so the summary leaves it out; the row for it stays.
fn over_by(act: Act) -> &'static [Act] {
    match act {
        Act::CompactingFailed => &[Act::Compacted],
        Act::ChecksFailed => &[Act::ChecksPassed],
        Act::Lost | Act::Retried => &[Act::Reconnected, Act::CarriedOn],
        Act::Queued => &[Act::Merged],
        Act::WillMerge => &[Act::Merged, Act::Queued],
        Act::Conflicted => &[Act::Resolved],
        Act::ChecksTaken => &[Act::ChecksFixed],
        Act::ChecksPassed => &[Act::Merged],
        Act::Model => &[Act::Model],
        Act::Effort => &[Act::Effort],
        _ => &[],
    }
}

/// Those said of one pull request, which only news of that same one makes old: two repositories can each have a #12.
fn of_one(act: Act) -> bool {
    matches!(
        act,
        Act::ChecksFailed | Act::ChecksPassed | Act::Queued | Act::WillMerge
    )
}

/// Whether a later line is about every pull request this one is, by where each is; one whose address isn't known never
/// matches.
fn same_ones(line: &Line, later: &Line) -> bool {
    !line.links.is_empty()
        && line.links.len() >= line.on.len()
        && line
            .links
            .iter()
            .all(|each| later.links.iter().any(|link| link.url == each.url))
}

fn is_over(line: &Line, after: &[&Line]) -> bool {
    let by = over_by(line.act);
    !by.is_empty()
        && after.iter().any(|later| {
            by.contains(&later.act)
                && later.going.is_none()
                && (!of_one(line.act) || same_ones(line, later))
        })
}

/// What went wrong, which stands in the open until what makes it old news comes before the next message: failed checks,
/// until they pass on the same pull request; a compaction, until one goes through. The connection coming back settles
/// neither: no record says it was what failed the compaction.
fn failed(act: Act) -> bool {
    matches!(act, Act::ChecksFailed | Act::CompactingFailed)
}

/// A run of lines in the few words its line says: each thing once, with all it was done to, what is old news left out.
pub fn summary_of(lines: &[Line], now: Option<&str>) -> String {
    let said = &words().app.conversation.system_lines;
    // Each act, in the order of its last line, with what it was done to (each once) and how often.
    let mut done: Vec<(Act, Vec<String>, usize)> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        // What goes on now says itself, as a service that failed does with when it is tried again.
        if line.going.is_some() || (line.act == Act::Retried && now.is_some()) {
            continue;
        }
        let after: Vec<&Line> = lines[at + 1..].iter().collect();
        if is_over(line, &after) {
            continue;
        }
        // Placed by the last of it: merged in two goes, it says so once, at the second.
        let (mut on, times) = match done.iter().position(|(act, _, _)| *act == line.act) {
            Some(found) => {
                let (_, on, times) = done.remove(found);
                (on, times)
            }
            None => (Vec::new(), 0),
        };
        for one in &line.on {
            if !on.contains(one) {
                on.push(one.clone());
            }
        }
        done.push((line.act, on, times + 1));
    }
    if done.is_empty() {
        return String::new();
    }
    let sentences: Vec<String> = done
        .iter()
        .map(|(act, on, times)| {
            let on: Vec<&str> = on.iter().map(String::as_str).collect();
            act.did(&on, *times)
        })
        .collect();
    let sentences: Vec<&str> = sentences.iter().map(String::as_str).collect();
    said.sentence(&sentences)
}

/// One line in its own words, with the fact that goes with it.
pub fn words_of(line: &Line) -> String {
    let said = &words().app.conversation.system_lines;
    if let Some(going) = &line.going {
        return going.clone();
    }
    let on: Vec<&str> = line.on.iter().map(String::as_str).collect();
    let did = said.sentence(&[&line.act.did(&on, 1)]);
    let noted = match line.note.as_deref() {
        None | Some("") => did,
        Some(note) => said.noted(&did, note),
    };
    if line.times > 1 {
        said.noted(&noted, &said.times(line.times as f64))
    } else {
        noted
    }
}

/// What a thread waits out: the connection lost, or the service failing.
fn awaited(act: Act) -> bool {
    matches!(act, Act::Lost | Act::Retried)
}

/// A thread's blocks with each run of small lines as one. What didn't go as it should stays a block of its own, where it
/// stood. `waiting` is what the thread waits on now, in words, where its last lines are what led to it: the connection.
pub fn fold_lines<B: Foldable>(
    blocks: Vec<B>,
    items: &[ThreadItem],
    waiting: Option<&str>,
) -> Vec<B> {
    if !blocks.iter().any(|block| small(block.kind())) {
        return blocks;
    }
    let by_id: HashMap<&str, &ThreadItem> = items.iter().map(|item| (id_of(item), item)).collect();
    let mut out: Vec<B> = Vec::new();
    let mut run: Vec<(B, Line)> = Vec::new();
    fn close<B: Foldable>(run: &mut Vec<(B, Line)>, out: &mut Vec<B>) {
        if run.is_empty() {
            return;
        }
        let all = std::mem::take(run);
        // An agent's change to a setting, alone, is one short line already, with its Undo on it.
        if all.len() == 1 && all[0].1.act == Act::Setting {
            out.extend(all.into_iter().map(|(block, _)| block));
            return;
        }
        // A merge card is kept current where it was asked, so what it says now comes after what led to it.
        let id = all[0].0.id().to_owned();
        let (stamped, current): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|(_, line)| line.at.is_some());
        let lines: Vec<Line> = stamped
            .into_iter()
            .chain(current)
            .map(|(_, line)| line)
            .collect();
        let now = lines.iter().rev().find_map(|line| line.going.clone());
        out.push(B::from_lines(LinesBlock { id, lines, now }));
    }
    fn flush<B: Foldable>(run: &mut Vec<(B, Line)>, out: &mut Vec<B>) {
        let all = std::mem::take(run);
        let lines: Vec<Line> = all.iter().map(|(_, line)| line.clone()).collect();
        for (at, one) in all.into_iter().enumerate() {
            let after: Vec<&Line> = lines[at + 1..].iter().collect();
            let line = &lines[at];
            if !failed(line.act) || is_over(line, &after) {
                run.push(one);
            } else {
                // A compaction that failed as the connection went stands before its line, which says lost and back as one.
                if line.act != Act::CompactingFailed {
                    close(run, out);
                }
                out.push(one.0);
            }
        }
        close(run, out);
    }
    for block in blocks {
        let item = small(block.kind())
            .then(|| by_id.get(block.id()).copied())
            .flatten();
        let line = match block.as_arrival() {
            Some(arrival) => arrival_line(arrival),
            None => item.and_then(line_of),
        };
        match line {
            Some(line) => run.push((block, line)),
            None => {
                flush(&mut run, &mut out);
                out.push(block);
            }
        }
    }
    flush(&mut run, &mut out);
    if let (Some(waiting), Some(last)) = (waiting, out.last_mut())
        && let Some(lines) = last.lines_mut()
        && lines.now.is_none()
        && lines.lines.iter().any(|line| awaited(line.act))
    {
        lines.now = Some(waiting.to_owned());
    }
    out
}
