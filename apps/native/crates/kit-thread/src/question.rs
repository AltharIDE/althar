//! `thread/Question`: an agent asking the person something, as Claude Code's AskUserQuestion and Codex's
//! request_user_input do: one to four questions in one form, each with its options (one of them, or several) and,
//! unless the agent rules it out, something else in the person's own words. A question with no options is answered in
//! words only. It waits in the thread, violet, until answered; then it folds to one line per question saying what was
//! said. It can also be withdrawn, when the agent stops asking or the task stops: then each question says it wasn't
//! answered, and why, quietly.
//!
//! Keys 1 to 9 pick within the question that has focus. Not yet as the web's: an option's focus ring is drawn on the
//! option as its input takes focus (`.option:has(.input:focus-visible)`), as an inline outline; where the answer was
//! given, and a question cut short, say their whole as their `title` to a play's query, with no tooltip on hover.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use althar_kit::half_written::{half_written, keep_half_written};
use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::{Pointer, focus_as_drawn, focus_handle},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::IconName,
    observe::Observe as _,
    primitives::{
        AskAnswered, AskCard, AskFoot, Button, ButtonVariant, Field, FieldError, FieldProps, Form,
        LineInput, Problem, ProblemSize, Provide, VisuallyHidden,
    },
    theme::colour,
};
use althar_words::{types::QuestionText, words};
use gpui_kit::{
    App, ElementId, Entity, EntityId, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, accesskit,
    base::input::{InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
    px,
};
use serde::{Deserialize, Serialize};

static STYLES: Module = Module::new("thread/Question/Question.module.css");

/// One of a question's options.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct QuestionOption {
    pub id: SharedString,
    pub label: SharedString,
    /// What it means, under it, as the agent explains it.
    pub note: Option<SharedString>,
}

/// One question.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct QuestionPart {
    pub id: SharedString,
    pub question: SharedString,
    /// A short name the agent gave it: shown quietly, and only where there are several questions.
    pub header: Option<SharedString>,
    /// What it may be answered with. None: it is answered in words only.
    pub options: Vec<QuestionOption>,
    /// Several may be picked.
    pub multiple: bool,
    /// Whether something else, in the person's own words, is offered beside the options. It is, unless false.
    pub words: Option<bool>,
}

impl QuestionPart {
    /// A question with no options is answered in words whatever it says.
    fn takes_words(&self) -> bool {
        self.options.is_empty() || self.words != Some(false)
    }
}

/// What was said to one question: the options picked, by id, and the person's own words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestionPick {
    pub option_ids: Vec<SharedString>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<SharedString>,
}

/// Every question's answer, by the question's id.
pub type QuestionAnswer = BTreeMap<SharedString, QuestionPick>;

/// What a story's JSON gives a question.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestionProps {
    /// What the agent said above several questions.
    pub title: Option<SharedString>,
    pub parts: Vec<QuestionPart>,
    /// The answer, when the consumer holds it: null for not yet answered.
    #[serde(deserialize_with = "present")]
    pub answer: Option<Option<QuestionAnswer>>,
    pub default_answer: Option<QuestionAnswer>,
    /// Answered elsewhere than here: the device, by its name.
    pub answered_from: Option<SharedString>,
    /// The answer is on its way.
    pub answering: bool,
    /// Why the last answer didn't go through.
    pub error: Option<SharedString>,
    /// No longer asked, and why.
    pub withdrawn: Option<SharedString>,
    /// Picked or written before the person touches it.
    pub default_pick: Option<QuestionAnswer>,
    /// What is half written in it is kept under this name while it isn't drawn, its own among every card's.
    pub memory: Option<SharedString>,
    /// Once shown, its first question takes focus.
    pub focus_on_mount: bool,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(de).map(Some)
}

/// What is picked or written for one question, before it is an answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Draft {
    option_ids: Vec<SharedString>,
    other: bool,
    words: SharedString,
}

fn draft_of(part: &QuestionPart, pick: Option<&QuestionPick>) -> Draft {
    let Some(pick) = pick else {
        return Draft::default();
    };
    let words = pick.words.clone().unwrap_or_default();
    if part.multiple {
        return Draft {
            option_ids: pick.option_ids.clone(),
            other: !words.is_empty(),
            words,
        };
    }
    Draft {
        option_ids: pick.option_ids.iter().take(1).cloned().collect(),
        other: pick.option_ids.is_empty() && !words.is_empty(),
        words,
    }
}

/// The draft as an answer, or none where it doesn't answer the question yet.
fn pick_of(part: &QuestionPart, draft: &Draft) -> Option<QuestionPick> {
    let words = draft.words.trim();
    if part.options.is_empty() {
        return (!words.is_empty()).then(|| QuestionPick {
            option_ids: Vec::new(),
            words: Some(words.to_owned().into()),
        });
    }
    let own: Option<SharedString> =
        (draft.other && part.takes_words() && !words.is_empty()).then(|| words.to_owned().into());
    if !part.multiple {
        if draft.other {
            return own.map(|own| QuestionPick {
                option_ids: Vec::new(),
                words: Some(own),
            });
        }
        return draft.option_ids.first().map(|id| QuestionPick {
            option_ids: vec![id.clone()],
            words: None,
        });
    }
    // in the options' order, whatever order they were picked in
    let option_ids: Vec<SharedString> = part
        .options
        .iter()
        .filter(|o| draft.option_ids.contains(&o.id))
        .map(|o| o.id.clone())
        .collect();
    if option_ids.is_empty() && own.is_none() {
        return None;
    }
    Some(QuestionPick {
        option_ids,
        words: own,
    })
}

/// What is said under a question left unanswered.
fn missing_said(part: &QuestionPart, t: &QuestionText) -> &'static str {
    match (part.options.is_empty(), part.multiple, part.takes_words()) {
        (true, ..) => t.missing_words,
        (false, true, true) => t.missing_many,
        (false, true, false) => t.missing_many_pick,
        (false, false, true) => t.missing,
        (false, false, false) => t.missing_pick,
    }
}

/// What was said to a question, as one phrase; empty where nothing was.
fn said_of(part: &QuestionPart, pick: Option<&QuestionPick>, t: &QuestionText) -> String {
    let Some(pick) = pick else {
        return String::new();
    };
    let mut said: Vec<&str> = pick
        .option_ids
        .iter()
        .map(|id| {
            part.options
                .iter()
                .find(|o| &o.id == id)
                .map(|o| o.label.as_ref())
                .unwrap_or(id.as_ref())
        })
        .collect();
    if let Some(words) = &pick.words {
        said.push(words);
    }
    t.join(&said)
}

/// Keys 1 to 9 pick; past nine there is no key.
fn key_of(i: usize) -> Option<String> {
    (i < 9).then(|| (i + 1).to_string())
}

/// What the question keeps across frames.
#[derive(Default)]
struct Kept {
    answer: Option<QuestionAnswer>,
    answered_here: bool,
    /// Focus was in the form as it was last drawn: if the form goes, answered or withdrawn from elsewhere, focus goes
    /// to what replaces it.
    focus_in: bool,
    drafts: HashMap<SharedString, Draft>,
    missing: HashSet<SharedString>,
    started: bool,
    brought: bool,
    /// The own-words fields' subscriptions, by question.
    heard: HashMap<SharedString, (EntityId, Subscription)>,
    /// What Answer does, as this frame gives it: Enter in a field does it too.
    send: Option<Sends>,
}

type OnAnswer = Rc<dyn Fn(&QuestionAnswer, &mut Window, &mut App)>;
/// What Answer does.
type Sends = Rc<dyn Fn(&mut Window, &mut App)>;
/// Picks a question's choice by its place: an option, or its own words after them.
type ChooseAt = Rc<dyn Fn(usize, &mut App)>;

/// One to four questions from an agent, answerable in place, with one Answer for all of them.
#[derive(IntoElement)]
pub struct Question {
    id: ElementId,
    props: QuestionProps,
    on_answer: Option<OnAnswer>,
    on_undo: Option<OnAnswer>,
    text: QuestionText,
}

impl Question {
    pub fn new(id: impl Into<ElementId>, props: QuestionProps) -> Question {
        Question {
            id: id.into(),
            props,
            on_answer: None,
            on_undo: None,
            text: words().kit.thread.question,
        }
    }

    /// Answered: every question has a pick or words. Called at once.
    pub fn on_answer(
        mut self,
        on: impl Fn(&QuestionAnswer, &mut Window, &mut App) + 'static,
    ) -> Question {
        self.on_answer = Some(Rc::new(on));
        self
    }

    /// Take the answer back. Without it there is no Undo.
    pub fn on_undo(
        mut self,
        on: impl Fn(&QuestionAnswer, &mut Window, &mut App) + 'static,
    ) -> Question {
        self.on_undo = Some(Rc::new(on));
        self
    }
}

/// The question's id for its parts.
fn named(id: &ElementId, what: String) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), what.into())
}

impl RenderOnce for Question {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Question {
            id,
            props,
            on_answer,
            on_undo,
            text: t,
        } = self;
        let parts = Rc::new(props.parts.clone());
        let kept = window.use_keyed_state(named(&id, "kept".into()), cx, |_, _| Kept::default());
        if !kept.read(cx).started {
            let start = props.default_pick.clone().or(props.default_answer.clone());
            let parts = parts.clone();
            let default_answer = props.default_answer.clone();
            let memory = props.memory.clone();
            kept.update(cx, |kept, _| {
                kept.started = true;
                kept.answer = default_answer;
                kept.drafts = half_written(memory.as_ref()).unwrap_or_else(|| {
                    parts
                        .iter()
                        .map(|p| {
                            let pick = start.as_ref().and_then(|start| start.get(&p.id));
                            (p.id.clone(), draft_of(p, pick))
                        })
                        .collect()
                });
            });
        }
        let answer = match &props.answer {
            Some(answer) => answer.clone(),
            None => kept.read(cx).answer.clone(),
        };
        let one = parts.len() == 1;
        let writing = answer.is_none() && props.withdrawn.is_none();
        let drafts = &kept.read(cx).drafts;
        let half = writing && drafts.values().any(|draft| *draft != Draft::default());
        keep_half_written(props.memory.as_ref(), half.then(|| drafts.clone()));

        if let Some(answer) = answer {
            let focus_line = kept.read(cx).answered_here || kept.read(cx).focus_in;
            let from = || {
                props
                    .answered_from
                    .as_ref()
                    .map(|from| t.answered_from(from))
                    .map(|from| {
                        el(&STYLES, "from")
                            .tag("span")
                            .attr("title", from.clone())
                            .text(from)
                    })
            };
            let mut lines = el(&STYLES, "lines");
            for (i, part) in parts.iter().enumerate() {
                let said = said_of(part, answer.get(&part.id), &t);
                let mut block = el(&STYLES, "block")
                    .tag("span")
                    .child(
                        el(&STYLES, "asked")
                            .tag("span")
                            .attr("title", part.question.clone())
                            .text(part.question.clone()),
                    )
                    .child(match said.is_empty() {
                        true => el(&STYLES, "quiet").tag("span").text(t.not_answered),
                        false => el(&STYLES, "saidLine").tag("span").text(said.clone()),
                    });
                if one && let Some(from) = from() {
                    block = block.child(from);
                }
                let mut line = AskAnswered::new(named(&id, format!("said-{i}")), block)
                    .wrap(true)
                    .denied(said.is_empty())
                    .focus_on_mount(focus_line && i == 0)
                    .undo(t.undo);
                if let (0, Some(undo)) = (i, &on_undo) {
                    let (undo, kept, answer) = (undo.clone(), kept.clone(), answer.clone());
                    line = line.on_undo(move |window, cx| {
                        kept.update(cx, |kept, cx| {
                            kept.answered_here = false;
                            kept.focus_in = false;
                            kept.answer = None;
                            cx.notify();
                        });
                        undo(&answer, window, cx);
                    });
                }
                lines = lines.element(line);
            }
            if !one && let Some(from) = from() {
                lines = lines.child(from);
            }
            return lines;
        }

        if let Some(withdrawn) = &props.withdrawn {
            let focus_in = kept.read(cx).focus_in;
            let mut lines = el(&STYLES, "lines");
            for (i, part) in parts.iter().enumerate() {
                let mut quiet = el(&STYLES, "quiet")
                    .tag("span")
                    .child(el(&STYLES, "notAnswered").tag("span").text(t.not_answered));
                if i == 0 && !withdrawn.is_empty() {
                    quiet = quiet.text(format!(" · {withdrawn}"));
                }
                let block = el(&STYLES, "block")
                    .tag("span")
                    .child(
                        el(&STYLES, "asked")
                            .tag("span")
                            .attr("title", part.question.clone())
                            .text(part.question.clone()),
                    )
                    .child(quiet);
                lines = lines.element(
                    AskAnswered::new(named(&id, format!("said-{i}")), block)
                        .wrap(true)
                        .denied(true)
                        .focus_on_mount(focus_in && i == 0),
                );
            }
            return lines;
        }

        // The form: each question, and Answer.
        let several = parts.len() > 1;
        let answering = props.answering;
        let fields: Vec<Option<Entity<InputState>>> = parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                (!part.options.is_empty() && part.takes_words()).then(|| {
                    let state = window.use_keyed_state(named(&id, format!("other-{i}")), cx, {
                        let words = kept
                            .read(cx)
                            .drafts
                            .get(&part.id)
                            .map(|draft| draft.words.clone())
                            .unwrap_or_default();
                        let placeholder = SharedString::from(t.other);
                        move |window, cx| {
                            InputState::new(window, cx)
                                .placeholder(placeholder)
                                .default_value(words)
                        }
                    });
                    let theme = cx.theme().tokens;
                    state.update(cx, |input, _| {
                        input.set_editor_style(InputEditorStyle {
                            foreground: colour(theme.t_1),
                            muted_foreground: colour(theme.t_3),
                            caret: colour(theme.t_1),
                            selection: colour(theme.selection),
                            diagnostics: althar_kit::spelling::marks(),
                            ..InputEditorStyle::default()
                        })
                    });
                    // The field drawn now: one drawn again, its answer undone or refused, is another.
                    let hears = kept.read(cx).heard.get(&part.id).map(|(field, _)| *field);
                    if hears != Some(state.entity_id()) {
                        let (kept_now, part_now) = (kept.downgrade(), part.clone());
                        let heard =
                            window.subscribe(&state, cx, move |state, event, window, cx| {
                                if let InputEvent::PressEnter { .. } = event {
                                    let send = kept_now
                                        .upgrade()
                                        .and_then(|kept| kept.read(cx).send.clone());
                                    if let Some(send) = send {
                                        send(window, cx);
                                    }
                                    return;
                                }
                                // Come to, as typed in, it is what is picked (`onFocus`).
                                if !matches!(event, InputEvent::Change | InputEvent::Focus) {
                                    return;
                                }
                                let value = state.read(cx).value();
                                if let Some(kept) = kept_now.upgrade() {
                                    kept.update(cx, |kept, cx| {
                                        let draft =
                                            kept.drafts.entry(part_now.id.clone()).or_default();
                                        draft.words = value;
                                        draft.other = true;
                                        if !part_now.multiple {
                                            draft.option_ids.clear();
                                        }
                                        kept.missing.remove(&part_now.id);
                                        cx.notify();
                                    });
                                }
                                window.refresh();
                            });
                        kept.update(cx, |kept, _| {
                            let field = state.entity_id();
                            kept.heard.insert(part.id.clone(), (field, heard));
                        });
                    }
                    state
                })
            })
            .collect();
        let fields = Rc::new(fields);

        // Every choice's focus, by question: its options' inputs, then its own words' input.
        let focuses: Vec<Vec<FocusHandle>> = parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                let mut handles: Vec<FocusHandle> = (0..part.options.len())
                    .map(|j| focus_handle(&named(&id, format!("q{i}-o{j}")), window, cx))
                    .collect();
                if part.options.is_empty() {
                    let line = Field::state(named(&id, format!("words-{i}")), window, cx);
                    handles.push(line.read(cx).focus_handle(cx));
                } else if part.takes_words() {
                    handles.push(focus_handle(&named(&id, format!("q{i}-other")), window, cx));
                    if let Some(Some(field)) = fields.get(i) {
                        handles.push(field.read(cx).focus_handle(cx));
                    }
                }
                handles
            })
            .collect();
        let focuses = Rc::new(focuses);
        // Answer's focus, and whether focus is in the form: on a choice, in a field or on Answer.
        let answer_focus = focus_handle(&named(&id, "answer-focus".into()), window, cx);
        let focus_in = answer_focus.is_focused(window)
            || focuses.iter().flatten().any(|h| h.is_focused(window));
        if kept.read(cx).focus_in != focus_in {
            kept.update(cx, |kept, _| kept.focus_in = focus_in);
        }

        // Brought here to answer it: its first choice focused, once.
        if props.focus_on_mount && !kept.read(cx).brought {
            kept.update(cx, |kept, _| kept.brought = true);
            if let Some(first) = focuses.first().and_then(|handles| handles.first()) {
                focus_as_drawn(first, window, cx);
            }
        }

        let send: Sends = {
            let (kept, parts, on_answer, focuses) = (
                kept.clone(),
                parts.clone(),
                on_answer.clone(),
                focuses.clone(),
            );
            Rc::new(move |window, cx| {
                if answering {
                    return;
                }
                let picks: Vec<(SharedString, Option<QuestionPick>)> = parts
                    .iter()
                    .map(|part| {
                        let draft = kept
                            .read(cx)
                            .drafts
                            .get(&part.id)
                            .cloned()
                            .unwrap_or_default();
                        (part.id.clone(), pick_of(part, &draft))
                    })
                    .collect();
                let unanswered: HashSet<SharedString> = picks
                    .iter()
                    .filter(|(_, pick)| pick.is_none())
                    .map(|(id, _)| id.clone())
                    .collect();
                if !unanswered.is_empty() {
                    // to the first question still to answer: its first option, or its field
                    let first = parts.iter().position(|part| unanswered.contains(&part.id));
                    kept.update(cx, |kept, cx| {
                        kept.missing = unanswered;
                        cx.notify();
                    });
                    if let Some(handle) = first.and_then(|at| focuses[at].first()) {
                        handle.focus(window, cx);
                    }
                    window.refresh();
                    return;
                }
                let given: QuestionAnswer = picks
                    .into_iter()
                    .filter_map(|(id, pick)| pick.map(|pick| (id, pick)))
                    .collect();
                if let Some(on) = &on_answer {
                    on(&given, window, cx);
                }
                kept.update(cx, |kept, cx| {
                    kept.answered_here = true;
                    kept.answer = Some(given);
                    cx.notify();
                });
                window.refresh();
            })
        };
        kept.update(cx, |kept, _| kept.send = Some(send.clone()));

        // A change to one question's draft.
        let change = {
            let kept = kept.clone();
            Rc::new(
                move |part: &QuestionPart, edit: &dyn Fn(&mut Draft), cx: &mut App| {
                    kept.update(cx, |kept, cx| {
                        edit(kept.drafts.entry(part.id.clone()).or_default());
                        kept.missing.remove(&part.id);
                        cx.notify();
                    });
                },
            )
        };
        let pick = {
            let change = change.clone();
            Rc::new(
                move |part: &QuestionPart, option: SharedString, cx: &mut App| {
                    let multiple = part.multiple;
                    change(
                        part,
                        &|draft: &mut Draft| {
                            if !multiple {
                                draft.option_ids = vec![option.clone()];
                                draft.other = false;
                            } else if let Some(at) =
                                draft.option_ids.iter().position(|x| x == &option)
                            {
                                draft.option_ids.remove(at);
                            } else {
                                draft.option_ids.push(option.clone());
                            }
                        },
                        cx,
                    )
                },
            )
        };
        let pick_other = {
            let change = change.clone();
            Rc::new(move |part: &QuestionPart, on: bool, cx: &mut App| {
                let multiple = part.multiple;
                change(
                    part,
                    &|draft: &mut Draft| {
                        if multiple {
                            draft.other = on;
                        } else {
                            draft.other = true;
                            draft.option_ids.clear();
                        }
                    },
                    cx,
                )
            })
        };

        let drafts = kept.read(cx).drafts.clone();
        let missing = kept.read(cx).missing.clone();
        let mut list = el(&STYLES, "parts");
        for (i, part) in parts.iter().enumerate() {
            let draft = drafts.get(&part.id).cloned().unwrap_or_default();
            let many = part.multiple && !part.options.is_empty();
            let mut block = el(&STYLES, "part").attr("data-part", i.to_string());
            if several {
                let mut head = el(&STYLES, "head");
                if let Some(header) = &part.header {
                    head = head.child(el(&STYLES, "header").tag("span").text(header.clone()));
                }
                let mut question = el(&STYLES, "question")
                    .tag("p")
                    .child(El::new().tag("span").text(part.question.clone()));
                if many {
                    question = question.child(el(&STYLES, "many").tag("span").text(t.many));
                }
                block = block.child(head.child(question));
            }
            let is_missing = missing.contains(&part.id);
            if part.options.is_empty() {
                let change = change.clone();
                let part_now = part.clone();
                // `.words` is the field's own class on the web; the kit's Field isn't the engine's, so it is given its
                // height and its type's size, as the module has them
                let words = named(&id, format!("words-{i}"));
                let line = Field::state(words.clone(), window, cx);
                block = block.child(
                    El::new().element(
                        Field::new(words)
                            .on_line(&line)
                            .props(FieldProps {
                                placeholder: Some(t.words_field.to_owned()),
                                invalid: is_missing,
                                disabled: answering,
                                default_value: Some(draft.words.to_string()),
                                aria_label: Some(part.question.to_string()),
                                ..FieldProps::default()
                            })
                            .on_change(move |value, _, cx| {
                                let value = value.clone();
                                change(
                                    &part_now,
                                    &|draft: &mut Draft| draft.words = value.clone(),
                                    cx,
                                )
                            })
                            .h(px(36.))
                            .text_size(px(13.)),
                    ),
                );
            } else {
                let group_id = named(&id, format!("q{i}-options"));
                // described by "pick any", and by what is missing
                let described: Vec<&str> = [
                    many.then_some(t.many),
                    is_missing.then(|| missing_said(part, &t)),
                ]
                .into_iter()
                .flatten()
                .collect();
                let described = (!described.is_empty()).then(|| described.join(" "));
                let mut options = el(&STYLES, "options")
                    .tag("fieldset")
                    .disabled(answering)
                    .id(group_id.clone())
                    .on(div()
                        .id(group_id)
                        .role(if part.multiple {
                            Role::Group
                        } else {
                            Role::RadioGroup
                        })
                        .aria_label(part.question.clone())
                        .when_some(described, |group, described| {
                            group.aria_description(described)
                        }))
                    .observed();
                let checked_at = draft
                    .option_ids
                    .first()
                    .and_then(|first| part.options.iter().position(|o| &o.id == first));
                // Tab stops at each choice while none is made, as it does in this card in Chrome, and then at the one made.
                let stop_at = match (part.multiple, checked_at, draft.other) {
                    (true, ..) | (false, None, false) => None,
                    (false, Some(at), _) => Some(at),
                    (false, None, true) => Some(part.options.len()),
                };
                let count = part.options.len() + usize::from(part.takes_words());
                let choose_at: ChooseAt = {
                    let (pick, pick_other, part, kept) =
                        (pick.clone(), pick_other.clone(), part.clone(), kept.clone());
                    Rc::new(move |at: usize, cx: &mut App| match part.options.get(at) {
                        Some(option) => pick(&part, option.id.clone(), cx),
                        None => {
                            let other = kept.read(cx).drafts.get(&part.id).is_some_and(|d| d.other);
                            pick_other(&part, !(part.multiple && other), cx)
                        }
                    })
                };
                for (j, option) in part.options.iter().enumerate() {
                    let on = draft.option_ids.contains(&option.id);
                    let row = option_row(
                        &id,
                        i,
                        j,
                        count,
                        part.multiple,
                        on,
                        answering,
                        stop_at.is_none_or(|at| at == j),
                        option.label.clone(),
                        option.note.clone(),
                        key_of(j),
                        choose_at.clone(),
                        focuses.clone(),
                        send.clone(),
                        window,
                        cx,
                    );
                    options = options.child(row);
                }
                if part.takes_words() {
                    let on = draft.other;
                    let j = part.options.len();
                    let other_id = named(&id, format!("q{i}-other"));
                    let focus = focus_handle(&other_id, window, cx);
                    let pointer = Pointer::read(
                        &other_id,
                        &focus,
                        forced::take(Kind::new("input")),
                        window,
                        cx,
                    );
                    let mut pick_el = el(&STYLES, "otherPick").tag("label").child(input(
                        &other_id,
                        &focus,
                        part.multiple,
                        on,
                        answering,
                        stop_at.is_none_or(|at| at == j),
                        t.other.into(),
                        None,
                        j,
                        count,
                        choose_at.clone(),
                        focuses[i].clone(),
                        send.clone(),
                    ));
                    if let Some(key) = key_of(j) {
                        pick_el = pick_el.child(
                            el(&STYLES, "key")
                                .tag("span")
                                .attr("aria-hidden", "true")
                                .text(key),
                        );
                    }
                    pick_el = pick_el.element(VisuallyHidden::new(t.other));
                    let host = Pointer::track(
                        &other_id,
                        div().id(named(&other_id, "row".into())).on_click({
                            let choose_at = choose_at.clone();
                            move |_, window, cx| {
                                choose_at(j, cx);
                                window.refresh();
                            }
                        }),
                        window,
                        cx,
                    );
                    let field = fields[i].clone().expect("an own-words field");
                    let field_id = named(&id, format!("q{i}-field"));
                    let other_focus = field.read(cx).focus_handle(cx);
                    let mut row = el(&STYLES, "option")
                        .class(&STYLES, "other")
                        .when(on, |row| row.class(&STYLES, "on"))
                        .child(
                            pick_el
                                .id(named(&other_id, "pick".into()))
                                .on(host)
                                .observed(),
                        )
                        .child(
                            el(&STYLES, "field")
                                .tag("input")
                                .id(field_id.clone())
                                .on(div()
                                    .id(field_id)
                                    .role(Role::TextInput)
                                    .aria_label(t.other_field)
                                    .aria_placeholder(t.other)
                                    .when(!draft.words.is_empty(), |field| {
                                        field.aria_value(draft.words.clone())
                                    }))
                                .finish(move |host| {
                                    host.aria(Aria {
                                        disabled: answering,
                                        ..Aria::default()
                                    })
                                    .focused_by(&other_focus)
                                    .observe()
                                    .into_any_element()
                                })
                                // an input centres its line in its height
                                .when(answering, |shown| {
                                    shown
                                        .style("display", "flex")
                                        .style("align-items", "center")
                                })
                                .map(|shown| match answering {
                                    // waiting, its words alone, as a disabled input draws them: gpui-base's halves their
                                    // ink
                                    true => match draft.words.is_empty() {
                                        true => shown.child(
                                            El::new()
                                                .tag("span")
                                                .style("color", "var(--t-3)")
                                                .text(t.other),
                                        ),
                                        false => shown.text(draft.words.clone()),
                                    },
                                    false => shown.element(LineInput::new(&field)),
                                }),
                        );
                    if pointer.focus_visible {
                        row = row
                            .style("outline", "1.5px solid var(--signal)")
                            .style("outline-offset", "1px");
                    }
                    options = options.child(row.pointer(Pointer {
                        focus_visible: false,
                        ..pointer
                    }));
                }
                block = block.child(options);
            }
            if is_missing {
                block = block.element(FieldError::new(
                    named(&id, format!("missing-{i}")),
                    missing_said(part, &t),
                ));
            }
            list = list.child(block);
        }

        let submit = {
            let send = send.clone();
            Button::new(named(&id, "answer".into()), t.answer)
                .variant(ButtonVariant::Signal)
                .kbd("↵")
                .busy(answering)
                .submit(true)
                .track_focus(&answer_focus)
                .on_click(move |_, window, cx| send(window, cx))
        };
        let mut foot = AskFoot::new().child(submit);
        if let Some(error) = &props.error {
            foot = foot.child(
                Problem::new(named(&id, "error".into()), error.clone()).size(ProblemSize::Small),
            );
        }

        let form_id = named(&id, "form".into());
        let keys = {
            let (parts, focuses, pick, pick_other, kept, fields) = (
                parts.clone(),
                focuses.clone(),
                pick.clone(),
                pick_other.clone(),
                kept.clone(),
                fields.clone(),
            );
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let keys = &event.keystroke;
                if answering
                    || keys.modifiers.platform
                    || keys.modifiers.control
                    || keys.modifiers.alt
                {
                    return;
                }
                // typing in a field is typing
                if fields
                    .iter()
                    .flatten()
                    .any(|field| field.read(cx).focus_handle(cx).is_focused(window))
                {
                    return;
                }
                let Ok(n) = keys.key.parse::<usize>() else {
                    return;
                };
                if !(1..=9).contains(&n) {
                    return;
                }
                // the question with focus; with one question, it wherever focus is in the form
                let at = focuses
                    .iter()
                    .position(|handles| handles.iter().any(|h| h.is_focused(window)))
                    .or((!several).then_some(0));
                let Some(part) = at.and_then(|at| parts.get(at)) else {
                    return;
                };
                let i = n - 1;
                if let Some(option) = part.options.get(i) {
                    cx.stop_propagation();
                    pick(part, option.id.clone(), cx);
                } else if i == part.options.len() && !part.options.is_empty() && part.takes_words()
                {
                    cx.stop_propagation();
                    let other = kept.read(cx).drafts.get(&part.id).is_some_and(|d| d.other);
                    let on = if part.multiple { !other } else { true };
                    pick_other(part, on, cx);
                    if on && let Some(Some(field)) = at.and_then(|at| fields.get(at)) {
                        field.read(cx).focus_handle(cx).focus(window, cx);
                    }
                }
                window.refresh();
            }
        };
        let form = El::new()
            .tag("form")
            .when(several, |form| {
                form.class(
                    &STYLES,
                    if props.title.is_some() {
                        "titled"
                    } else {
                        "untitled"
                    },
                )
            })
            .id(form_id.clone())
            .on(div()
                .id(form_id)
                .role(Role::Form)
                .aria_label(match several {
                    true => format!("{} · {}", t.kicker, t.count(parts.len() as f64)),
                    false => t.kicker.to_owned(),
                })
                .on_key_down(keys))
            .observed()
            // Enter in a field answers, as it submits a form
            .element(Provide::new(Rc::new(Form::new(send.clone())), list))
            .element(foot);

        let kicker = match several {
            true => El::new().tag("span").text(format!("{} ", t.kicker)).child(
                el(&STYLES, "count")
                    .tag("span")
                    .text(format!("· {}", t.count(parts.len() as f64))),
            ),
            false => El::new().tag("span").text(t.kicker),
        };
        let what: Option<El> = match (several, parts.first()) {
            (true, _) => props
                .title
                .clone()
                .map(|title| el(&STYLES, "message").tag("span").text(title)),
            (false, Some(only)) => {
                let mut what = El::new()
                    .tag("span")
                    .child(El::new().tag("span").text(only.question.clone()));
                if only.multiple && !only.options.is_empty() {
                    what = what.child(el(&STYLES, "many").tag("span").text(t.many));
                }
                Some(what)
            }
            (false, None) => None,
        };
        let mut card = AskCard::new(id.clone(), IconName::Answer, kicker);
        if let Some(what) = what {
            card = card.what(what);
        }
        El::new().element(card.child(form))
    }
}

/// One option: its input (the radio or the box), its key, and what it is and means.
#[allow(clippy::too_many_arguments)]
fn option_row(
    id: &ElementId,
    i: usize,
    j: usize,
    count: usize,
    multiple: bool,
    on: bool,
    disabled: bool,
    stop: bool,
    label: SharedString,
    note: Option<SharedString>,
    key: Option<String>,
    choose_at: ChooseAt,
    focuses: Rc<Vec<Vec<FocusHandle>>>,
    send: Sends,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let input_id = named(id, format!("q{i}-o{j}"));
    let focus = focus_handle(&input_id, window, cx);
    let pointer = Pointer::read(
        &input_id,
        &focus,
        forced::take(Kind::new("input")),
        window,
        cx,
    );
    let host = Pointer::track(
        &input_id,
        div()
            .id(named(&input_id, "row".into()))
            .when(!disabled, |row| {
                let choose_at = choose_at.clone();
                row.on_click(move |_, window, cx| {
                    choose_at(j, cx);
                    window.refresh();
                })
            }),
        window,
        cx,
    );
    let mut says = el(&STYLES, "says")
        .tag("span")
        .child(el(&STYLES, "label").tag("span").text(label.clone()));
    if let Some(note) = &note {
        says = says.child(el(&STYLES, "note").tag("span").text(note.clone()));
    }
    let mut row = el(&STYLES, "option")
        .tag("label")
        .when(on, |row| row.class(&STYLES, "on"))
        .id(named(&input_id, "label".into()))
        .on(host)
        .finish(|row| row.observe().into_any_element())
        .child(input(
            &input_id,
            &focus,
            multiple,
            on,
            disabled,
            stop,
            label,
            note,
            j,
            count,
            choose_at,
            focuses[i].clone(),
            send,
        ));
    if let Some(key) = key {
        row = row.child(
            el(&STYLES, "key")
                .tag("span")
                .attr("aria-hidden", "true")
                .text(key),
        );
    }
    if pointer.focus_visible {
        row = row
            .style("outline", "1.5px solid var(--signal)")
            .style("outline-offset", "1px");
    }
    row.child(says).pointer(Pointer {
        focus_visible: false,
        ..pointer
    })
}

/// The real input under an option, for the keyboard and assistive technology: a radio, or a box to tick.
#[allow(clippy::too_many_arguments)]
fn input(
    id: &ElementId,
    focus: &FocusHandle,
    multiple: bool,
    on: bool,
    disabled: bool,
    stop: bool,
    label: SharedString,
    note: Option<SharedString>,
    j: usize,
    count: usize,
    choose_at: ChooseAt,
    handles: Vec<FocusHandle>,
    send: Sends,
) -> El {
    let toggled = if on {
        accesskit::Toggled::True
    } else {
        accesskit::Toggled::False
    };
    let mut host = div()
        .id(id.clone())
        .role(if multiple {
            Role::CheckBox
        } else {
            Role::RadioButton
        })
        .aria_label(label)
        .aria_toggled(toggled);
    if let Some(note) = note {
        host = host.aria_description(note);
    }
    if !disabled {
        host = host
            .key_context(crate::CHOICE)
            .track_focus(&focus.clone().tab_stop(stop))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                match key {
                    "space" => choose_at(j, cx),
                    "enter" => send(window, cx),
                    "down" | "right" | "up" | "left" if !multiple => {
                        let to = match key {
                            "down" | "right" => (j + 1) % count,
                            _ => (j + count - 1) % count,
                        };
                        if let Some(handle) = handles.get(to) {
                            handle.focus(window, cx);
                        }
                        // the radio the arrows move to is picked, as a browser's is
                        choose_at(to, cx);
                    }
                    _ => return,
                }
                cx.stop_propagation();
                window.refresh();
            });
    }
    // a disabled fieldset's inputs are disabled, as a browser says them
    el(&STYLES, "input")
        .tag("input")
        .attr("type", if multiple { "checkbox" } else { "radio" })
        .id(id.clone())
        .on(host)
        .finish(move |host| {
            host.aria(Aria {
                disabled,
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(json: &str) -> QuestionPart {
        serde_json::from_str(json).unwrap()
    }

    fn options() -> &'static str {
        r#"[{ "id": "refuse", "label": "Refuse" }, { "id": "queue", "label": "Queue it" }]"#
    }

    #[test]
    fn one_pick_answers_with_the_option_or_its_own_words() {
        let one = part(&format!(
            r#"{{ "id": "q", "question": "?", "options": {} }}"#,
            options()
        ));
        let mut draft = Draft::default();
        assert_eq!(pick_of(&one, &draft), None);
        draft.option_ids = vec!["queue".into()];
        assert_eq!(
            pick_of(&one, &draft).unwrap().option_ids,
            vec![SharedString::from("queue")]
        );
        draft.other = true;
        assert_eq!(pick_of(&one, &draft), None);
        draft.words = " Refuse, but log it ".into();
        let pick = pick_of(&one, &draft).unwrap();
        assert!(pick.option_ids.is_empty());
        assert_eq!(pick.words.as_deref(), Some("Refuse, but log it"));
    }

    #[test]
    fn several_picks_keep_the_options_order() {
        let many = part(&format!(
            r#"{{ "id": "q", "question": "?", "multiple": true, "options": {} }}"#,
            options()
        ));
        let draft = Draft {
            option_ids: vec!["queue".into(), "refuse".into()],
            ..Draft::default()
        };
        assert_eq!(
            pick_of(&many, &draft).unwrap().option_ids,
            vec![SharedString::from("refuse"), SharedString::from("queue")]
        );
    }

    #[test]
    fn a_question_with_no_options_is_answered_in_words() {
        let only = part(r#"{ "id": "q", "question": "Who?", "words": false }"#);
        assert!(only.takes_words());
        let draft = Draft {
            words: "Acme".into(),
            ..Draft::default()
        };
        assert_eq!(
            pick_of(&only, &draft).unwrap().words.as_deref(),
            Some("Acme")
        );
        let t = words().kit.thread.question;
        assert_eq!(missing_said(&only, &t), t.missing_words);
    }

    #[test]
    fn what_was_said_names_the_options_and_the_words() {
        let one = part(&format!(
            r#"{{ "id": "q", "question": "?", "options": {} }}"#,
            options()
        ));
        let t = words().kit.thread.question;
        let pick = QuestionPick {
            option_ids: vec!["queue".into()],
            words: None,
        };
        assert_eq!(said_of(&one, Some(&pick), &t), t.join(&["Queue it"]));
        assert_eq!(said_of(&one, None, &t), "");
    }

    #[test]
    fn an_answer_goes_out_as_the_web_writes_it() {
        let pick = QuestionPick {
            option_ids: vec!["refuse".into()],
            words: None,
        };
        assert_eq!(
            serde_json::to_string(&pick).unwrap(),
            r#"{"optionIds":["refuse"]}"#
        );
        assert_eq!(key_of(0).as_deref(), Some("1"));
        assert_eq!(key_of(9), None);
    }

    #[test]
    fn joins_what_was_said_as_a_phrase() {
        let t = words().kit.thread.question;
        assert_eq!(t.join(&[]), "");
        assert_eq!(t.join(&["Postgres"]), "Postgres");
        assert_eq!(t.join(&["Slack", "email"]), "Slack and email");
        assert_eq!(
            t.join(&["Slack", "email", "a page"]),
            "Slack, email and a page"
        );
    }

    /// The web's cases, pressed and typed as a person does, in GPUI's test window.
    mod window {
        use std::cell::RefCell;

        use gpui_kit::{AnyElement, VisualTestContext};

        use super::*;
        use crate::harness::{
            all, app, content, find, focus_drawn, frame, key, node, open, page, press, press_on,
            text_of, type_words, with_role,
        };

        const OVER_LIMIT: &str = r#"{
            "id": "over-limit",
            "question": "Should a partner over the limit get the refund queued, or refused?",
            "options": [
                { "id": "refuse", "label": "Refuse with 429 and Retry-After",
                  "note": "The partner retries after the window, as charges already do. Nothing new to run or watch." },
                { "id": "queue", "label": "Queue it and return 202",
                  "note": "The refund goes through once the limit allows. Goes against the project note that refunds never wait." }
            ]
        }"#;
        const DATABASE: &str = r#"{
            "id": "store",
            "header": "Database",
            "question": "Which database should the refund queue live in?",
            "options": [
                { "id": "postgres", "label": "Postgres, beside refunds",
                  "note": "One migration, in the database refunds already use. Retries poll the table." },
                { "id": "redis", "label": "Redis streams",
                  "note": "Fastest to consume, but a new service to run and back up." },
                { "id": "sqs", "label": "SQS, as payouts use",
                  "note": "The same setup as payouts. Needs an AWS role for the refunds service." }
            ]
        }"#;
        const WAITING: &str = r#"{
            "id": "wait",
            "header": "Waiting",
            "question": "How long may a queued refund wait before it is refused after all?",
            "options": [
                { "id": "15m", "label": "15 minutes", "note": "Covers a burst over the limit; anything longer is refused." },
                { "id": "1h", "label": "An hour", "note": "Covers the partner’s hourly batch." },
                { "id": "day", "label": "Until the end of the day",
                  "note": "Waits until midnight UTC, when the partner’s limit resets." }
            ]
        }"#;
        const WHO_HEARS: &str = r#"{
            "id": "notify",
            "header": "Who hears",
            "question": "Who should hear when a refund has waited over 15 minutes?",
            "multiple": true,
            "options": [
                { "id": "partner", "label": "The partner",
                  "note": "Through a new refund.delayed webhook, which they have to subscribe to." },
                { "id": "success", "label": "Partner success", "note": "A message in their Slack channel." },
                { "id": "oncall", "label": "The on-call engineer", "note": "A page, at any hour." }
            ]
        }"#;
        const FIRST_PARTNER: &str = r#"{
            "id": "first-partner",
            "question": "Which partner should try the queue first?",
            "options": []
        }"#;

        const REFUSE: &str = "Refuse with 429 and Retry-After";
        const POSTGRES: &str = "Postgres, beside refunds";
        const REDIS: &str = "Redis streams";

        type Log = Rc<RefCell<Vec<QuestionAnswer>>>;
        type Given = Rc<RefCell<QuestionProps>>;

        fn t() -> QuestionText {
            words().kit.thread.question
        }

        /// A question's props: `parts`, and the rest as the web's JSON says it.
        fn props(parts: &[QuestionPart], rest: &str) -> Given {
            let mut props: QuestionProps = serde_json::from_str(rest).unwrap();
            props.parts = parts.to_vec();
            Rc::new(RefCell::new(props))
        }

        fn answer(json: &str) -> QuestionAnswer {
            serde_json::from_str(json).unwrap()
        }

        /// The question of `props` as they are at each frame, 700 px wide, its answers written in `answers` and what
        /// Undo takes back in `undone`.
        fn shown(
            props: &Given,
            answers: &Log,
            undone: Option<&Log>,
        ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
            let (props, answers, undone) = (props.clone(), answers.clone(), undone.cloned());
            move |_, _| {
                let answers = answers.clone();
                let mut question = Question::new("question", props.borrow().clone())
                    .on_answer(move |answer, _, _| answers.borrow_mut().push(answer.clone()));
                if let Some(undone) = undone.clone() {
                    question = question
                        .on_undo(move |answer, _, _| undone.borrow_mut().push(answer.clone()));
                }
                div().w(px(700.)).child(question).into_any_element()
            }
        }

        /// A question of `props`, shown, and the frame after it: where it is brought to be answered, its first choice
        /// has focus, as a key on the web's form finds it.
        fn asked<'a>(
            app: &'a mut gpui_kit::TestAppContext,
            props: &Given,
            answers: &Log,
        ) -> &'a mut VisualTestContext {
            let cx = open(app, shown(props, answers, None));
            frame(cx);
            cx
        }

        /// A press on Answer, named with its key as a screen reader says it.
        fn submit(cx: &mut VisualTestContext) {
            press(Role::Button, &format!("{} ↵", t().answer), cx);
        }

        fn checked(role: Role, name: &str, cx: &mut VisualTestContext) -> bool {
            node(role, name, cx).node.toggled() == Some(accesskit::Toggled::True)
        }

        fn none_checked(cx: &mut VisualTestContext) -> bool {
            with_role(Role::RadioButton, cx)
                .iter()
                .all(|radio| radio.node.toggled() == Some(accesskit::Toggled::False))
        }

        fn alerts(cx: &mut VisualTestContext) -> Vec<String> {
            with_role(Role::Alert, cx)
                .iter()
                .map(|alert| text_of(alert, cx))
                .collect()
        }

        /// What the own-words field of the question at `at` holds.
        fn own_words(at: usize, cx: &mut VisualTestContext) -> Option<String> {
            all(Role::TextInput, t().other_field, cx)[at]
                .node
                .value()
                .map(str::to_owned)
        }

        /// A key with a modifier, a digit past the options and a letter pick nothing; a digit in a field is typed.
        #[test]
        fn ignores_keys_with_a_modifier_keys_past_the_options_and_keys_typed_into_a_field() {
            let mut app = app();
            let given = props(&[part(OVER_LIMIT)], r#"{ "focusOnMount": true }"#);
            let cx = asked(&mut app, &given, &Log::default());
            key("cmd-2", cx);
            key("7", cx);
            key("x", cx);
            assert!(none_checked(cx));
            press(Role::TextInput, t().other_field, cx);
            type_words("1", cx);
            assert_eq!(own_words(0, cx).as_deref(), Some("1"));
            assert!(!checked(Role::RadioButton, REFUSE, cx));
        }

        /// Tab stops at each choice while none is made, and once one is, at that one alone; the arrows pick on from it.
        #[test]
        fn tab_stops_at_each_choice_until_one_is_made() {
            let mut app = app();
            let given = props(&[part(DATABASE)], r#"{ "focusOnMount": true }"#);
            let cx = asked(&mut app, &given, &Log::default());
            let stops = |cx: &mut VisualTestContext| {
                let on = cx.update(|window, cx| window.focused(cx)).expect("focus");
                let mut passed = 0;
                loop {
                    cx.update(|window, cx| window.focus_next(cx));
                    frame(cx);
                    if cx.update(|window, _| on.is_focused(window)) {
                        return passed;
                    }
                    passed += 1;
                }
            };
            let choices = with_role(Role::RadioButton, cx).len();
            let unanswered = stops(cx);
            key("1", cx);
            assert_eq!(stops(cx), unanswered - (choices - 1));
            key("down", cx);
            assert!(
                checked(Role::RadioButton, REDIS, cx) || checked(Role::RadioButton, POSTGRES, cx)
            );
        }

        /// The key after the options' picks the person's own words, and what is typed next goes to their field.
        #[test]
        fn picks_something_else_with_its_key_and_puts_focus_in_its_field() {
            let mut app = app();
            let given = props(
                &[part(OVER_LIMIT)],
                r#"{ "focusOnMount": true, "defaultPick": { "over-limit": { "optionIds": ["refuse"] } } }"#,
            );
            let cx = asked(&mut app, &given, &Log::default());
            assert!(checked(Role::RadioButton, REFUSE, cx));
            key("3", cx);
            assert!(checked(Role::RadioButton, t().other, cx));
            assert!(!checked(Role::RadioButton, REFUSE, cx));
            type_words("x", cx);
            assert_eq!(own_words(0, cx).as_deref(), Some("x"));
        }

        /// One with no options is brought to with the focus in its field, and what is typed answers it.
        #[test]
        fn one_answered_in_words_has_focus_in_its_field_as_it_is_brought() {
            let mut app = app();
            let given = props(&[part(FIRST_PARTNER)], r#"{ "focusOnMount": true }"#);
            let answers = Log::default();
            let cx = asked(&mut app, &given, &answers);
            type_words("Kestrel", cx);
            key("enter", cx);
            let said: Vec<_> = answers
                .borrow()
                .iter()
                .map(|one| format!("{one:?}"))
                .collect();
            assert!(said.iter().any(|one| one.contains("Kestrel")), "{said:?}");
        }

        /// An option's name is its label, and its note describes it and shows.
        #[test]
        fn names_each_option_by_what_it_is_and_describes_it_by_what_it_means() {
            let database = part(DATABASE);
            let mut app = app();
            let given = props(std::slice::from_ref(&database), "{}");
            let cx = asked(&mut app, &given, &Log::default());
            let postgres = node(Role::RadioButton, POSTGRES, cx);
            assert_eq!(
                postgres.node.description(),
                database.options[0].note.as_deref()
            );
            assert!(page(cx).contains(database.options[1].note.as_deref().unwrap()));
        }

        /// A digit picks in the question focus is in, and in none while focus is on Answer.
        #[test]
        fn with_several_questions_picks_only_in_the_one_with_focus() {
            let mut app = app();
            let given = props(
                &[part(DATABASE), part(WAITING)],
                r#"{ "focusOnMount": true }"#,
            );
            let cx = asked(&mut app, &given, &Log::default());
            cx.update(|window, _| window.activate_window());
            cx.run_until_parked();
            // back from the first question's first radio, round to Answer
            key("shift-tab", cx);
            key("1", cx);
            assert!(none_checked(cx));
            // the second question's own words, which are picked as they are come to, then its radio picked
            key("shift-tab", cx);
            frame(cx);
            cx.run_until_parked();
            frame(cx);
            assert!(!none_checked(cx));
            key("shift-tab", cx);
            key("2", cx);
            assert!(checked(Role::RadioButton, "An hour", cx));
            assert!(!checked(Role::RadioButton, POSTGRES, cx));
        }

        /// Digits tick and untick the boxes, the last their own words, which go out trimmed beside the boxes ticked.
        #[test]
        fn toggles_several_picks_and_their_own_words_with_keys() {
            let answers = Log::default();
            let mut app = app();
            let given = props(&[part(WHO_HEARS)], r#"{ "focusOnMount": true }"#);
            let cx = asked(&mut app, &given, &answers);
            key("1", cx);
            key("3", cx);
            key("1", cx);
            key("4", cx);
            assert!(checked(Role::CheckBox, t().other, cx));
            // the field has focus: what is typed goes to it
            type_words("  Finance, once a day  ", cx);
            key("enter", cx);
            assert_eq!(
                *answers.borrow(),
                [answer(
                    r#"{ "notify": { "optionIds": ["oncall"], "words": "Finance, once a day" } }"#
                )]
            );
        }

        /// Own words unticked go out with the answer no more than none written.
        #[test]
        fn leaves_out_own_words_that_are_switched_off_or_empty() {
            let answers = Log::default();
            let mut app = app();
            let given = props(
                &[part(WHO_HEARS)],
                r#"{ "focusOnMount": true,
                     "defaultPick": { "notify": { "optionIds": ["success"], "words": "Finance" } } }"#,
            );
            let cx = asked(&mut app, &given, &answers);
            assert!(checked(Role::CheckBox, t().other, cx));
            key("4", cx);
            assert!(!checked(Role::CheckBox, t().other, cx));
            submit(cx);
            assert_eq!(
                answers.borrow().last(),
                Some(&answer(r#"{ "notify": { "optionIds": ["success"] } }"#))
            );
        }

        /// While it answers, a digit picks nothing, Answer sends nothing, and its field takes no words.
        #[test]
        fn ignores_keys_and_enter_while_the_answer_is_on_its_way() {
            let answers = Log::default();
            let mut app = app();
            let given = props(
                &[part(OVER_LIMIT)],
                r#"{ "answer": null, "answering": true, "focusOnMount": true }"#,
            );
            let cx = asked(&mut app, &given, &answers);
            key("1", cx);
            key("enter", cx);
            submit(cx);
            assert!(!checked(Role::RadioButton, REFUSE, cx));
            assert!(answers.borrow().is_empty());
            assert!(
                node(Role::TextInput, t().other_field, cx)
                    .node
                    .is_disabled()
            );
        }

        /// Asked again, its answer refused or undone, its own words are heard as they were: typed on, and sent by Enter.
        #[test]
        fn hears_its_own_words_once_asked_again() {
            let (answers, undone) = (Log::default(), Log::default());
            let mut app = app();
            let given = props(&[part(OVER_LIMIT)], r#"{ "focusOnMount": true }"#);
            let cx = open(&mut app, shown(&given, &answers, Some(&undone)));
            frame(cx);
            press(Role::TextInput, t().other_field, cx);
            type_words("Queue", cx);
            key("enter", cx);
            frame(cx);
            press(Role::Button, t().undo, cx);
            frame(cx);
            press(Role::TextInput, t().other_field, cx);
            key("end", cx);
            type_words(" it", cx);
            key("enter", cx);
            let answers = answers.borrow();
            let said = answers.iter().map(|one| one["over-limit"].words.clone());
            let said: Vec<_> = said.collect();
            assert_eq!(said, [Some("Queue".into()), Some("Queue it".into())]);
        }

        /// One pick, several, words, and picks or words: each is asked for in its own words, the first with focus.
        #[test]
        fn says_each_kind_of_question_needs_its_own_kind_of_answer() {
            let first_partner = part(FIRST_PARTNER);
            let parts = [
                QuestionPart {
                    words: Some(false),
                    ..part(DATABASE)
                },
                QuestionPart {
                    words: Some(false),
                    ..part(WHO_HEARS)
                },
                first_partner.clone(),
                QuestionPart {
                    id: "notify-words".into(),
                    ..part(WHO_HEARS)
                },
            ];
            let mut app = app();
            let given = props(&parts, "{}");
            let cx = asked(&mut app, &given, &Log::default());
            submit(cx);
            assert_eq!(
                alerts(cx),
                [
                    t().missing_pick,
                    t().missing_many_pick,
                    t().missing_words,
                    t().missing_many
                ]
            );
            assert!(all(Role::RadioButton, t().other, cx).is_empty());
            let words = node(Role::TextInput, &first_partner.question, cx);
            assert!(words.node.invalid().is_some());
            press_on(&words, cx);
            type_words("Acme", cx);
            let words = node(Role::TextInput, &first_partner.question, cx);
            assert!(!words.node.invalid().is_some());
            assert_eq!(alerts(cx).len(), 3);
        }

        /// Answer puts focus on the first question still to answer: Space there picks its first option.
        #[test]
        fn says_each_kind_of_question_needs_its_own_kind_of_answer_from_the_first() {
            let mut app = app();
            let given = props(&[part(DATABASE), part(WAITING)], "{}");
            let cx = asked(&mut app, &given, &Log::default());
            submit(cx);
            key("space", cx);
            assert!(checked(Role::RadioButton, POSTGRES, cx));
        }

        /// Its own words picked and left blank are no answer, and it says what it needs.
        #[test]
        fn counts_something_else_picked_with_nothing_written_as_no_answer() {
            let answers = Log::default();
            let mut app = app();
            let given = props(&[part(OVER_LIMIT)], "{}");
            let cx = asked(&mut app, &given, &answers);
            press(Role::RadioButton, t().other, cx);
            press(Role::TextInput, t().other_field, cx);
            type_words("   ", cx);
            submit(cx);
            assert!(answers.borrow().is_empty());
            assert_eq!(alerts(cx), [t().missing]);
        }

        /// Several questions are named by how many they are, with nothing said over the first but its own name.
        #[test]
        fn names_several_questions_by_the_count_and_none_above_them_when_the_agent_said_nothing() {
            let database = part(DATABASE);
            let mut app = app();
            let given = props(&[database.clone(), part(WAITING)], "{}");
            let cx = asked(&mut app, &given, &Log::default());
            let name = format!("{} · {}", t().kicker, t().count(2.));
            let form = node(Role::Form, &name, cx);
            let header = database.header.as_deref().unwrap();
            assert!(
                text_of(&form, cx).starts_with(&format!("{header}{}", database.question)),
                "{}",
                text_of(&form, cx)
            );
        }

        /// An answer reads as a phrase of its options' names and its words; an option it doesn't know, as its id.
        #[test]
        fn says_each_answer_as_one_phrase_an_id_it_cant_name_as_itself_and_a_question_left_out_as_not_answered()
         {
            let mut app = app();
            let given = props(
                &[part(DATABASE), part(WAITING), part(WHO_HEARS)],
                r#"{ "defaultAnswer": {
                    "store": { "optionIds": ["cockroach"] },
                    "notify": { "optionIds": ["partner", "success"], "words": "Finance" }
                } }"#,
            );
            let cx = asked(&mut app, &given, &Log::default());
            let read = page(cx);
            assert!(read.contains("cockroach"), "{read}");
            assert!(read.contains(t().not_answered));
            assert!(read.contains(&t().join(&["The partner", "Partner success", "Finance"])));
        }

        /// Answered, its first line alone offers Undo, which gives the answer back and asks again as it was left.
        #[test]
        fn offers_undo_once_on_the_first_line_and_asks_again_with_what_was_picked() {
            let (answers, undone) = (Log::default(), Log::default());
            let mut app = app();
            let given = props(&[part(DATABASE), part(WAITING)], "{}");
            let cx = open(&mut app, shown(&given, &answers, Some(&undone)));
            press(Role::RadioButton, REDIS, cx);
            let wait_words = all(Role::TextInput, t().other_field, cx).remove(1);
            press_on(&wait_words, cx);
            type_words("Until the next payout run", cx);
            submit(cx);
            let given = answer(
                r#"{ "store": { "optionIds": ["redis"] },
                     "wait": { "optionIds": [], "words": "Until the next payout run" } }"#,
            );
            assert_eq!(*answers.borrow(), std::slice::from_ref(&given));
            assert_eq!(all(Role::Button, t().undo, cx).len(), 1);
            press(Role::Button, t().undo, cx);
            assert_eq!(*undone.borrow(), [given]);
            assert!(checked(Role::RadioButton, REDIS, cx));
            assert_eq!(
                own_words(1, cx).as_deref(),
                Some("Until the next payout run")
            );
        }

        /// Withdrawn while focus is in one of its fields, focus goes to its first line, which says why.
        #[test]
        fn moves_focus_to_the_first_line_when_it_is_withdrawn_while_you_are_in_it() {
            let database = part(DATABASE);
            let mut app = app();
            let given = props(&[database.clone(), part(WAITING)], "{}");
            let cx = asked(&mut app, &given, &Log::default());
            let field = all(Role::TextInput, t().other_field, cx).remove(0);
            press_on(&field, cx);
            given.borrow_mut().withdrawn = Some("the lead stopped asking".into());
            frame(cx);
            frame(cx);
            assert!(
                find(
                    Role::Form,
                    &format!("{} · {}", t().kicker, t().count(2.)),
                    cx
                )
                .is_none()
            );
            assert!(focus_drawn(cx));
            assert!(content(cx).starts_with(&format!(
                "{}{} · the lead stopped asking",
                database.question,
                t().not_answered
            )));
        }

        /// Answered from elsewhere while focus is on one of its choices, focus goes to the line that says it.
        #[test]
        fn moves_focus_to_the_line_when_answered_elsewhere_while_you_are_in_it() {
            let mut app = app();
            let given = props(
                &[part(OVER_LIMIT)],
                r#"{ "answer": null, "focusOnMount": true }"#,
            );
            let cx = asked(&mut app, &given, &Log::default());
            given.borrow_mut().answer = Some(Some(answer(
                r#"{ "over-limit": { "optionIds": ["queue"] } }"#,
            )));
            frame(cx);
            frame(cx);
            assert!(find(Role::Form, t().kicker, cx).is_none());
            assert!(focus_drawn(cx));
            assert!(page(cx).contains("Queue it and return 202"));
        }

        /// Withdrawn with focus nowhere in it, focus stays nowhere, and no reason is no more than not answered.
        #[test]
        fn leaves_focus_alone_when_withdrawn_with_focus_elsewhere_and_says_no_reason_when_there_is_none()
         {
            let over_limit = part(OVER_LIMIT);
            let mut app = app();
            let given = props(std::slice::from_ref(&over_limit), "{}");
            let cx = asked(&mut app, &given, &Log::default());
            given.borrow_mut().withdrawn = Some("".into());
            frame(cx);
            frame(cx);
            assert!(cx.update(|window, cx| window.focused(cx).is_none()));
            assert!(find(Role::Form, t().kicker, cx).is_none());
            assert_eq!(
                page(cx),
                format!("{} {}", over_limit.question, t().not_answered)
            );
        }

        /// With no question to answer, Answer gives an answer to none.
        #[test]
        fn draws_no_question_when_given_none() {
            let answers = Log::default();
            let mut app = app();
            let given = props(&[], "{}");
            let cx = asked(&mut app, &given, &answers);
            submit(cx);
            assert_eq!(*answers.borrow(), [QuestionAnswer::new()]);
        }
    }
}
