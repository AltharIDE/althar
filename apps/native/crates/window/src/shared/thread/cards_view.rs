//! The cards an agent leaves in its thread, drawn with the kit's (`cards` holds them).

use althar_contract::{IssueChangesCard, IssueDraftCard, SettingChangeCard, TaskAskItemContent};
use althar_kit::css::El;
use althar_kit::primitives::{Problem, ProblemSize};
use althar_kit_coordinator::{
    FiledIssue, IssueChange, IssueChanges, IssueChangesIssue, IssueChangesProps, IssueChangesState,
    IssueDraft, IssueDraftProps, IssueDraftState, SettingChange, SettingChangeMove,
    SettingChangeProps, SettingChangeState, TaskAsk, TaskAskProps, TaskAskState, TaskMove,
};
use althar_kit_thread::part::Held;
use althar_words::words;
use gpui_kit::SharedString;
use jiff::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::cards::Cards;
use super::kit;
use super::view::{OnAct, ThreadAct, id_of};
use crate::shared::cards::draft_card::DraftEdit;
use crate::shared::words::Brand;

/// A value of the wire's as the kit has it, by the names both give it.
fn same<T: DeserializeOwned>(value: &impl Serialize) -> Option<T> {
    serde_json::from_value(serde_json::to_value(value).ok()?).ok()
}

fn mark(brand: Brand) -> althar_kit::foundations::Brand {
    kit::brand(&format!("{brand:?}")).unwrap_or(althar_kit::foundations::Brand::Linear)
}

fn all(words: &[String]) -> Vec<SharedString> {
    words.iter().cloned().map(Into::into).collect()
}

/// A card with what went wrong under it.
fn with_error(id: &str, card: impl gpui_kit::IntoElement, error: Option<String>) -> Held {
    let mut held = El::new().element(card);
    if let Some(error) = error {
        held = held.element(Problem::new(id_of("card-failed", id), error).size(ProblemSize::Small));
    }
    Held::El(held)
}

/// An issue drafted: nothing is filed until the person files it here.
pub fn draft(id: &str, draft: &IssueDraftCard, cards: &Cards, now: Timestamp) -> Held {
    let model = cards.draft(id, draft);
    let props = IssueDraftProps {
        mark: mark(model.mark()),
        source: draft.tracker.clone().into(),
        container: draft.container.clone().into(),
        title: draft.title.clone().into(),
        body: draft.body.clone().into(),
        labels: all(&draft.labels),
        priority: model.priority().map(Into::into),
        details: all(&model.details()),
        left_off: all(model.left_off()),
        direct: model.direct(),
        state: same(&draft.state).unwrap_or(IssueDraftState::Pending),
        error: draft.error.clone().map(Into::into),
        waiting_until: model.waiting_until(now).map(Into::into),
        issue: draft.issue.as_ref().map(|issue| FiledIssue {
            key: issue.key.clone().into(),
            href: issue.url.clone().into(),
        }),
        saving: model.saving(),
    };
    let (files, changes, discards, at_once, asks) = (
        model.clone(),
        model.clone(),
        model.clone(),
        model.clone(),
        model,
    );
    Held::any(
        IssueDraft::new(id_of("issue-draft", id), props)
            .on_file(move |_, _| files.file())
            .on_change(move |edit, _, _| {
                changes.change(DraftEdit {
                    title: edit.title.to_string(),
                    body: edit.body.to_string(),
                    labels: edit.labels.iter().map(ToString::to_string).collect(),
                })
            })
            .on_discard(move |_, _| discards.discard())
            .on_always_at_once(move |_, _| at_once.always_at_once())
            .on_always_ask(move |_, _| asks.always_ask()),
    )
}

/// Changes to issues: nothing changes until the person applies them here.
pub fn changes(id: &str, changes: &IssueChangesCard, cards: &Cards) -> Held {
    let model = std::rc::Rc::new(cards.changes(changes));
    let props = IssueChangesProps {
        issues: model
            .issues()
            .into_iter()
            .map(|issue| IssueChangesIssue {
                mark: mark(issue.mark),
                source: issue.source.into(),
                key: issue.key.into(),
                href: issue.href.into(),
                title: issue.title.into(),
                from: issue.from.map(Into::into),
                became: issue.became.map(Into::into),
                changes: issue
                    .changes
                    .iter()
                    .filter_map(same::<IssueChange>)
                    .collect(),
                applied: issue.applied,
                error: issue.error.map(Into::into),
            })
            .collect(),
        note: model.note().map(|note| note.to_owned().into()),
        note_href: model.note_href().map(|href| href.to_owned().into()),
        task: model.task().map(|task| task.to_owned().into()),
        state: same(&changes.state).unwrap_or(IssueChangesState::Pending),
    };
    let (applies, discards, at_once, asks) =
        (model.clone(), model.clone(), model.clone(), model.clone());
    let mut card = IssueChanges::new(id_of("issue-changes", id), props)
        .on_apply(move |_, _| applies.apply())
        .on_discard(move |_, _| discards.discard())
        .on_always_at_once(move |_, _| at_once.always_at_once());
    if model.offers_always_ask() {
        card = card.on_always_ask(move |_, _| asks.always_ask());
    }
    Held::any(card)
}

/// The coordinator asking the person to move a task on: its button does it as the task's own would.
pub fn task_ask(id: &str, ask: &TaskAskItemContent, cards: &Cards, on: &OnAct) -> Held {
    let Some(step) = same::<TaskMove>(&ask.r#move) else {
        // A move a newer workspace asks for: this window can't say what it does.
        return Held::El(El::new());
    };
    let props = TaskAskProps {
        title: ask.title.clone().into(),
        step,
        to: ask.to.clone().map(Into::into),
        why: ask.why.clone().map(Into::into),
        state: same(&ask.state).unwrap_or(TaskAskState::Moot),
        said: ask.said.clone().map(Into::into),
        busy: cards.busy(id, ask),
    };
    let (answers, asked, item) = (cards.clone(), ask.clone(), id.to_owned());
    let (on, thread) = (on.clone(), ask.thread_id.clone());
    let card = TaskAsk::new(id_of("task-ask", id), props)
        .on_answer(move |yes, _, _| answers.answer_ask(&item, &asked, yes))
        .on_open(move |window, cx| on(ThreadAct::OpenTask(thread.clone()), window, cx));
    let error = cards
        .error(id)
        .map(|error| words().app.projects.task_ask.failed(&error));
    with_error(id, card, error)
}

/// An agent's change to a setting: a line with Undo, or a card the person presses first.
pub fn setting(id: &str, change: &SettingChangeCard, cards: &Cards) -> Held {
    let busy = cards.busy(id, change);
    let props = SettingChangeProps {
        section: change.title.clone().into(),
        project: change.project.clone().map(Into::into),
        moves: change
            .moves
            .iter()
            .filter_map(same::<SettingChangeMove>)
            .collect(),
        state: same(&change.state).unwrap_or(SettingChangeState::Moot),
        words: change.words.clone().map(Into::into),
        why: change.why.clone().map(Into::into),
        said: change.said.clone().map(Into::into),
        busy,
    };
    let (answers, asked, item) = (cards.clone(), change.clone(), id.to_owned());
    let mut card = SettingChange::new(id_of("setting-change", id), props)
        .on_answer(move |yes, _, _| answers.answer_setting(&item, &asked, yes));
    if !busy {
        let (undoes, asked, item) = (cards.clone(), change.clone(), id.to_owned());
        card = card.on_undo(move |_, _| undoes.undo_setting(&item, &asked));
    }
    let error = cards
        .error(id)
        .map(|error| words().app.conversation.setting_change_of.failed(&error));
    with_error(id, card, error)
}
