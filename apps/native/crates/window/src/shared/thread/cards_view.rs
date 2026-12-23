//! The cards an agent leaves in its thread, drawn with the kit's (`cards` holds them).

use althar_contract::{
    IssueChangesCard, IssueDraftCard, ModelMoveItemContent, NoticeItemContentOfferBringIn,
    NoticeItemContentOfferReview, Product, ReviewDraftCard, ReviewInstructions, SettingChangeCard,
    TaskAskItemContent,
};
use althar_kit::css::El;
use althar_kit::foundations::{Outside, ReviewDraftState, ReviewVerdict as KitVerdict};
use althar_kit::primitives::{Problem, ProblemSize};
use althar_kit_coordinator::{
    FiledIssue, IssueChange, IssueChanges, IssueChangesIssue, IssueChangesProps, IssueChangesState,
    IssueDraft, IssueDraftProps, IssueDraftState, SettingChange, SettingChangeMove,
    SettingChangeProps, SettingChangeState, TaskAsk, TaskAskProps, TaskAskState, TaskMove,
};
use althar_kit_reads::markdown::Markdown;
use althar_kit_thread::althar_line::AltharLine;
use althar_kit_thread::model_move::ModelMove;
use althar_kit_thread::not_brought_in::{self, NotBroughtIn};
use althar_kit_thread::part::Held;
use althar_kit_thread::review_draft::{
    PostedReview, ReviewDraft, ReviewDraftComment, ReviewDraftEdit, ReviewDraftProps,
};
use althar_kit_thread::review_offer::{ReviewOffer, ReviewOfferProps};
use althar_words::types::{Cut, Instructed};
use althar_words::{Part, words};
use gpui_kit::{App, SharedString, Window};
use jiff::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::cards::Cards;
use super::kit;
use super::view::{OnAct, ThreadAct, id_of};
use crate::features::elsewhere::not_brought_in::Tried;
use crate::features::team::offer::OfferStands;
use crate::shared::cards::draft_card::DraftEdit;
use crate::shared::models::model_names::ModelNames;
use crate::shared::words::{Brand, product_brand, product_name};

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
    with_error(id, crate::views::opens(&ask.thread_id, card), error)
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

/// Auto's line on moving a task's lead to a lighter model: Keep turns it back for this task, and Undo puts the move
/// again.
pub fn model_move(
    id: &str,
    moved: &ModelMoveItemContent,
    cards: &Cards,
    names: &ModelNames,
) -> Held {
    let pressed = cards.moving(id, moved.kept);
    let named = |agent: &str, model: Option<&str>| names.model(Some(agent), model, None).name;
    let (keeps, undoes) = (cards.clone(), cards.clone());
    let (kept, undone) = (id.to_owned(), id.to_owned());
    let line = ModelMove::new(
        id_of("model-move", id),
        named(&moved.from.agent_id, moved.from.model.as_deref()),
        named(&moved.to.agent_id, moved.to.model.as_deref()),
        moved.why.plan.clone(),
        moved.why.percent.get(),
        moved.why.window.clone(),
    )
    .resets_at(moved.why.resets_at.clone())
    .kept(pressed.kept == Some(true))
    .busy(pressed.busy)
    .on_keep(move |_, _| keeps.keep_model(&kept, true))
    .on_undo(move |_, _| undoes.keep_model(&undone, false));
    let error = pressed
        .error
        .map(|error| words().app.task.model_move.failed(&error));
    with_error(id, line, error)
}

/// A review offered a task with none, in a quiet line; none until the task is read.
pub fn review_offer(
    id: &str,
    ask: &str,
    offer: &NoticeItemContentOfferReview,
    cards: &Cards,
    names: &ModelNames,
) -> Option<Held> {
    let task = cards.offers().task(&offer.task_id)?;
    let named = |agent: &str, model: Option<&str>| names.model(Some(agent), model, None).name;
    let ask = Some(SharedString::from(ask.to_owned())).filter(|ask| !ask.is_empty());
    let stands = cards.offers().stands(id, &task)?;
    let line = id_of("offer", id);
    Some(Held::any(match stands {
        OfferStands::Answered(who) => ReviewOffer::new(
            line,
            ReviewOfferProps {
                ask,
                answered: Some(who.map(|who| named(&who.agent_id, who.model.as_deref()).into())),
                ..Default::default()
            },
        ),
        OfferStands::Open { step, error } => {
            let (adds, declines) = (cards.clone(), cards.clone());
            let (added, declined) = (
                (id.to_owned(), task.task_id.clone(), step.clone()),
                (id.to_owned(), task.task_id.clone(), step.clone()),
            );
            ReviewOffer::new(
                line,
                ReviewOfferProps {
                    who: named(&step.agent_id, step.model.as_deref()).into(),
                    ask,
                    error: error.map(Into::into),
                    ..Default::default()
                },
            )
            .on_add(move |_, _| adds.offers().add(&added.0, &added.1, &added.2))
            .on_decline(move |_, _| {
                declines
                    .offers()
                    .decline(&declined.0, &declined.1, &declined.2)
            })
        }
    }))
}

/// What was picked from other tools and didn't come in: each by name and why, with Try again where another try could
/// bring it in.
pub fn missed(id: &str, title: &str, offer: &NoticeItemContentOfferBringIn, cards: &Cards) -> Held {
    let model = cards.missed(id, offer);
    let missed = (model.missed().iter())
        .map(|one| not_brought_in::Missed {
            name: one.name.clone(),
            why: one.why.clone(),
        })
        .collect();
    let mut line = NotBroughtIn::new(id_of("missed", id), title.to_owned())
        .missed(missed)
        .tried(model.tried().map(|tried| match tried {
            Tried::Trying => not_brought_in::Tried::Trying,
            Tried::Tried => not_brought_in::Tried::Tried,
        }))
        .error(model.error());
    if model.can_try_again() {
        let again = model.clone();
        line = line.on_try_again(move |_, _| again.try_again());
    }
    Held::any(line)
}

/// What a review was given of the repository's own instructions: each file, by its repository where it read several, and
/// the branch it came from; and the one too long to give whole. None once the review folds to a line.
pub fn reviewed_with(
    id: &str,
    review: &ReviewDraftCard,
    window: &mut Window,
    cx: &mut App,
) -> Option<Held> {
    let state = same(&review.state).unwrap_or(ReviewDraftState::Pending);
    let instructions = review
        .instructions
        .as_ref()
        .filter(|all| !all.is_empty())
        .filter(|_| {
            !matches!(
                state,
                ReviewDraftState::Posted | ReviewDraftState::Discarded
            )
        })?;
    Some(instructed(id, instructions, window, cx))
}

/// The line naming the repository's own instructions a review was given in its brief, so the person sees what its reviewer
/// went by.
pub fn instructed(
    id: &str,
    instructions: &[ReviewInstructions],
    window: &mut Window,
    cx: &mut App,
) -> Held {
    let code = |words: &str| El::new().tag("code").text(words.to_owned());
    let mut repositories: Vec<&str> = Vec::new();
    for file in instructions {
        if !repositories.contains(&file.repository.as_str()) {
            repositories.push(&file.repository);
        }
    }
    let several = repositories.len() > 1;
    let cut = instructions.iter().find(|file| file.cut).map(|file| Cut {
        whose: several.then_some(file.repository.as_str()),
        path: code(&file.path),
    });
    let given = repositories
        .iter()
        .map(|repository| {
            let files: Vec<_> = instructions
                .iter()
                .filter(|file| file.repository == *repository)
                .collect();
            Instructed {
                whose: several.then_some(*repository),
                branch: code(files.first().map_or("", |file| &file.branch)),
                files: files.iter().map(|file| code(&file.path)).collect(),
            }
        })
        .collect();
    let parts = words().app.task.reports.reviewed_with(given, cut);
    Held::part(
        AltharLine::new(id_of("reviewed-with", id), move |line| {
            parts.into_iter().fold(line, |line, part| match part {
                Part::Words(words) => line.text(words.into_owned()),
                Part::Item(code) => line.child(code),
            })
        }),
        window,
        cx,
    )
}

/// A review its lead drafted of someone else's pull request: nothing is posted until the person posts it here. An
/// automation's first can also let its next ones post themselves.
pub fn review(id: &str, review: &ReviewDraftCard, cards: &Cards) -> Held {
    let chosen = cards.reviewing(&review.draft_id);
    let state = same(&review.state).unwrap_or(ReviewDraftState::Pending);
    let sign = if review.product == Product::Gitlab {
        '!'
    } else {
        '#'
    };
    let props = ReviewDraftProps {
        mark: mark(product_brand(review.product)),
        source: product_name(review.product).into(),
        repository: review.repository.clone().into(),
        number: format!("{sign}{}", review.number).into(),
        title: review.title.clone().into(),
        author: review.author.clone().into(),
        outside: review.outside.then_some(if review.fork {
            Outside::Fork
        } else {
            Outside::Author
        }),
        drafter: review.drafter.clone().map(Into::into),
        r#as: review.account.clone().map(Into::into),
        summary: review.summary.clone().into(),
        comments: review
            .comments
            .iter()
            .map(|comment| ReviewDraftComment {
                id: comment.id.clone().into(),
                path: comment.path.clone().into(),
                line: comment.line as u32,
                body: comment.body.clone().into(),
                kept: chosen
                    .kept
                    .get(&comment.id)
                    .copied()
                    .unwrap_or(comment.kept),
            })
            .collect(),
        suggested: same(&review.suggested).unwrap_or(KitVerdict::Comment),
        verdict: chosen
            .verdict
            .or(review.verdict)
            .and_then(|verdict| same(&verdict)),
        state,
        error: review.error.clone().map(Into::into),
        review: review.review.as_ref().map(|posted| PostedReview {
            href: posted.url.clone().into(),
        }),
        saving: chosen.saving,
    };
    let mut card = ReviewDraft::new(id_of("review-draft", id), props)
        .summary_view(Markdown::new(
            id_of("review-summary", id),
            review.summary.clone(),
        ))
        .on_verdict({
            let (cards, draft) = (cards.clone(), review.draft_id.clone());
            move |verdict, _, _| {
                if let Some(verdict) = same(&verdict) {
                    cards.choose_verdict(&draft, verdict);
                }
            }
        })
        .on_keep({
            let (cards, draft) = (cards.clone(), review.draft_id.clone());
            move |comment, kept, _, _| cards.keep_comment(&draft, comment, kept)
        })
        .on_change({
            let (cards, draft) = (cards.clone(), review.draft_id.clone());
            move |edit: &ReviewDraftEdit, _, _| {
                let comments: Vec<(String, String)> = edit
                    .comments
                    .iter()
                    .map(|one| (one.id.to_string(), one.body.to_string()))
                    .collect();
                cards.reword_review(&draft, &edit.summary, &comments);
            }
        })
        .on_post({
            let (cards, draft, revision) =
                (cards.clone(), review.draft_id.clone(), review.revision);
            move |_, _| cards.post_review(&draft, revision, None)
        })
        .on_discard({
            let (cards, draft) = (cards.clone(), review.draft_id.clone());
            move |_, _| cards.discard_review(&draft)
        });
    for comment in &review.comments {
        card = card.body_view(
            comment.id.clone(),
            Markdown::new(id_of("review-comment", &comment.id), comment.body.clone()),
        );
    }
    // An automation's first review waits for the person, who can let its next ones post themselves from here.
    if let Some(automation) = &review.automation
        && !automation.posts_reviews
        && state == ReviewDraftState::Pending
    {
        let (cards, draft, revision) = (cards.clone(), review.draft_id.clone(), review.revision);
        let automation = automation.id.clone();
        card = card
            .on_post_from_now(move |_, _| cards.post_review(&draft, revision, Some(&automation)));
    }
    Held::El(El::new().element(card))
}
