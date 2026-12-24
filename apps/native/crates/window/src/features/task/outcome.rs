//! What a task came to, as its Outputs page tells it (the renderer's `shared/tasks/outcome.ts`, `outcomeOf`): what it is,
//! in the words its pull request says it, how it looks now, what its lead last checked of it, and what it couldn't.

use std::collections::HashSet;
use std::sync::LazyLock;

use althar_contract::{
    Evidence, EvidenceGalleryShot, EvidenceKind, HomeEventStepResultStep, StepResultItem, TaskKind,
    ThreadItem, ThreadSnapshot,
};
use althar_words::words;
use indexmap::IndexMap;
use regex::Regex;

use crate::shared::items::model::id_of;
use crate::shared::tasks::{Story, split_story};
use crate::shared::thread::evidence::{EvidencePiece, EvidenceShot, Form, piece_of, pieces_of};

/// A picture as Outputs shows it, by its view's key, by which it is left out of a pull request's comment.
#[derive(Clone, Debug, PartialEq)]
pub struct OutcomeShot {
    pub key: String,
    pub id: String,
    pub caption: String,
    pub note: Option<&'static str>,
    pub shot: EvidenceShot,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub story: Option<Story>,
    pub shots: Vec<OutcomeShot>,
    /// What the last round that ran anything showed of it working, other than pictures.
    pub checked: Vec<EvidencePiece>,
    pub unverified: Vec<String>,
    /// Its lead's latest report, by its id: its round shows every picture as it stands.
    pub latest: Option<String>,
}

impl Outcome {
    /// Whether it has anything to show for itself: something it said it is, or pictures.
    pub fn tells(&self) -> bool {
        self.story.is_some() || !self.shots.is_empty()
    }
}

/// What follows a view's name in the key of its before.
const BEFORE: &str = ":before";

fn view_of_key(key: &str) -> &str {
    key.strip_suffix(BEFORE).unwrap_or(key)
}

/// A picture's name, from its caption, where it has one (`viewOf`): A1, Z. A later picture of the same name is the same
/// view taken again.
pub fn view_of(caption: &str) -> Option<&str> {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)^([A-Z][0-9]+)(?:\s*[·:].|\s\s*.)|^([A-Z])\s*[·:].").expect("a pattern")
    });
    let found = NAMED.captures(caption)?;
    let named = found.get(1).or_else(|| found.get(2))?;
    Some(named.as_str())
}

/// A picture's view where it has a name: the one its lead gave, else its caption's; its before kept apart from it.
fn picture_view_key(piece: &Evidence) -> Option<String> {
    let given = piece.view.as_deref().map(str::trim);
    let named = given
        .filter(|given| !given.is_empty())
        .or_else(|| view_of(&piece.caption))?;
    Some(if piece.before == Some(true) {
        format!("{named}{BEFORE}")
    } else {
        named.to_owned()
    })
}

type Shown = IndexMap<String, EvidenceGalleryShot>;

/// One report over what was shown before it (`updateScreenshots`): an earlier release's keeps its old selection, a newer
/// one patches it.
fn update(mut shown: Shown, report: &StepResultItem, change: bool, since: Option<&str>) -> Shown {
    if change && since.is_some_and(|since| report.created_at.as_str() < since) {
        return shown;
    }
    let shots: Vec<EvidenceGalleryShot> = report
        .content
        .evidence
        .iter()
        .enumerate()
        .filter(|(_, piece)| !(change && piece.option == Some(true)))
        .filter_map(|(index, piece)| {
            let id = format!("{}:{index}", report.id);
            Some(EvidenceGalleryShot {
                key: picture_view_key(piece).unwrap_or_else(|| id.clone()),
                id,
                caption: piece.caption.clone(),
                picture: piece.picture.clone()?,
                sequence: Some(report.sequence),
                reported_at: Some(report.created_at.clone()),
                earlier: None,
                needs_refresh: None,
                extra: Default::default(),
            })
        })
        .collect();
    let kept = report.content.kept_views.iter().flatten();
    let kept: HashSet<&str> = kept.map(|view| view.trim()).collect();
    if let Some(gallery) = &report.content.gallery {
        let before = shown.clone();
        // A failed capture never takes away a usable earlier one, even in a replacement report.
        let usable = |shot: &&EvidenceGalleryShot| shot.picture.digest.is_some();
        if gallery.mode.as_str() == "replace"
            && (shots.is_empty() || shots.iter().any(|shot| usable(&shot)))
        {
            shown.clear();
        }
        for view in gallery.remove.iter().flatten() {
            shown.retain(|key, _| view_of_key(key) != view);
        }
        for view in gallery.invalidate.iter().flatten() {
            for (key, shot) in &mut shown {
                if view_of_key(key) == view {
                    shot.needs_refresh = Some(true);
                }
            }
        }
        for failed in shots.iter().filter(|shot| shot.picture.digest.is_none()) {
            let earlier = shown.get(&failed.key).or_else(|| before.get(&failed.key));
            let mut stale = earlier.unwrap_or(failed).clone();
            stale.needs_refresh = Some(true);
            shown.insert(failed.key.clone(), stale);
        }
        for shot in shots.iter().filter(usable) {
            shown.insert(shot.key.clone(), shot.clone());
        }
        return shown;
    }
    if shots.is_empty() && kept.is_empty() {
        return shown;
    }
    // Only views taken again: a follow-up that leaves the others as they were. A view counts by its name, so a before
    // added to a view, or a view's own picture, is a retake too.
    let known: HashSet<String> = shown
        .keys()
        .map(|key| view_of_key(key).to_owned())
        .collect();
    let retaken = !shots.is_empty()
        && shots
            .iter()
            .all(|shot| known.contains(view_of_key(&shot.key)));
    if !retaken {
        shown.retain(|key, _| kept.contains(view_of_key(key)));
    }
    for shot in shots {
        shown.insert(shot.key.clone(), shot);
    }
    shown
}

/// What a task came to, from its lead's reports, whatever page they're on, and any that came since.
pub fn outcome_of(head: &ThreadSnapshot, items: &[ThreadItem]) -> Outcome {
    let task = &head.task;
    let mut by_id: IndexMap<&str, &StepResultItem> = IndexMap::new();
    for item in head.reports.iter().chain(items) {
        if let ThreadItem::StepResultItem(report) = item
            && matches!(
                report.content.step,
                HomeEventStepResultStep::Implement | HomeEventStepResultStep::Settle
            )
        {
            by_id.insert(id_of(item), report);
        }
    }
    let mut lead: Vec<&StepResultItem> = by_id.into_values().collect();
    lead.sort_by(|one, other| one.sequence.get().total_cmp(&other.sequence.get()));

    // Each repository's description as its lead last gave it, in the order they were first given.
    let mut described: IndexMap<&str, &str> = IndexMap::new();
    for report in &lead {
        for (slug, given) in report.content.descriptions.iter().flatten() {
            described.insert(slug, given);
        }
    }
    let whole = lead
        .iter()
        .rev()
        .find_map(|report| report.content.built.as_deref())
        .or_else(|| lead.last().map(|report| report.content.summary.as_str()));
    let one = described.values().next().copied();
    let story = if described.len() > 1 {
        let parts: Vec<String> = described
            .iter()
            .map(|(slug, given)| format!("# {slug}\n\n{}", given.trim()))
            .collect();
        Some(Story {
            lede: split_story(whole.or(one).unwrap_or_default()).lede,
            rest: parts.join("\n\n"),
        })
    } else {
        one.or(whole).map(split_story)
    };

    let change = task.kind == Some(TaskKind::Change) || !task.changes.is_empty();
    let now: Vec<EvidenceGalleryShot> = match &head.gallery {
        Some(gallery) => gallery.shots.clone(),
        None => lead
            .iter()
            .fold(Shown::new(), |shown, report| {
                update(shown, report, change, task.made_change_at.as_deref())
            })
            .into_values()
            .collect(),
    };
    let notes = &words().errors.work.screenshot_note;
    let shots = now
        .into_iter()
        .filter_map(|one| {
            let note = if one.needs_refresh == Some(true) {
                Some(notes.needs_refresh)
            } else if one.earlier == Some(true) {
                Some(notes.earlier)
            } else {
                None
            };
            let evidence = Evidence {
                kind: EvidenceKind::Screenshot,
                caption: one.caption.clone(),
                picture: Some(one.picture),
                command: None,
                exit: None,
                text: None,
                dropped: 0.0.into(),
                before: None,
                option: None,
                view: None,
                extra: Default::default(),
            };
            match piece_of(&evidence, &one.id).form {
                Form::Picture { shot } => Some(OutcomeShot {
                    key: one.key,
                    id: one.id,
                    caption: one.caption,
                    note,
                    shot,
                }),
                _ => None,
            }
        })
        .collect();
    let checked = lead
        .iter()
        .rev()
        .map(|report| {
            let mut pieces = pieces_of(&report.id, &report.content.evidence);
            pieces.retain(|piece| !matches!(piece.form, Form::Picture { .. }));
            pieces
        })
        .find(|rest| !rest.is_empty())
        .unwrap_or_default();
    // The last list it said, even empty: what an earlier step couldn't show, a later one may have.
    let unverified = lead
        .iter()
        .rev()
        .find_map(|report| report.content.unverified.clone())
        .unwrap_or_default();
    Outcome {
        latest: lead.last().map(|report| report.id.clone()),
        story,
        shots,
        checked,
        unverified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_named_by_its_caption_s_start() {
        assert_eq!(view_of("A1 · One quiet line"), Some("A1"));
        assert_eq!(view_of("T1 Today: the list"), Some("T1"));
        assert_eq!(view_of("Z: the end"), Some("Z"));
        assert_eq!(view_of("A list of tasks"), None);
        assert_eq!(view_of("A1"), None);
        assert_eq!(view_of("the board"), None);
    }
}
