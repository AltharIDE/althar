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

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::{Pointer, focus_handle},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::IconName,
    observe::Observe as _,
    primitives::{
        AskAnswered, AskCard, AskFoot, Button, ButtonVariant, Field, FieldError, FieldProps, Form,
        Problem, ProblemSize, Provide, VisuallyHidden,
    },
    theme::colour,
};
use althar_words::{types::QuestionText, words};
use gpui_kit::{
    App, ElementId, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Subscription, Window, accesskit,
    base::input::{Input, InputEditorStyle, InputEvent, InputState},
    div,
    prelude::FluentBuilder as _,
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
    drafts: HashMap<SharedString, Draft>,
    missing: HashSet<SharedString>,
    started: bool,
    brought: bool,
    /// The own-words fields' subscriptions, by question.
    heard: HashMap<SharedString, Subscription>,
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
            kept.update(cx, |kept, _| {
                kept.started = true;
                kept.answer = default_answer;
                kept.drafts = parts
                    .iter()
                    .map(|p| {
                        let pick = start.as_ref().and_then(|start| start.get(&p.id));
                        (p.id.clone(), draft_of(p, pick))
                    })
                    .collect();
            });
        }
        let answer = match &props.answer {
            Some(answer) => answer.clone(),
            None => kept.read(cx).answer.clone(),
        };
        let one = parts.len() == 1;

        if let Some(answer) = answer {
            let focus_line = kept.read(cx).answered_here;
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
                        .denied(true),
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
                            ..InputEditorStyle::default()
                        })
                    });
                    if !kept.read(cx).heard.contains_key(&part.id) {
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
                                if !matches!(event, InputEvent::Change) {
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
                            kept.heard.insert(part.id.clone(), heard);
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
                    handles.push(
                        Field::state(named(&id, format!("words-{i}")), window, cx)
                            .read(cx)
                            .focus_handle(cx),
                    );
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

        // Brought here to answer it: its first choice focused, once.
        if props.focus_on_mount && !kept.read(cx).brought {
            kept.update(cx, |kept, _| kept.brought = true);
            if let Some(first) = focuses.first().and_then(|handles| handles.first()) {
                let first = first.clone();
                window.defer(cx, move |window, cx| first.focus(window, cx));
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
                block = block.child(
                    el(&STYLES, "words").element(
                        Field::new(named(&id, format!("words-{i}")))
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
                            }),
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
                let stop_at = match (part.multiple, checked_at, draft.other) {
                    (true, ..) => None,
                    (false, Some(at), _) => Some(at),
                    (false, None, true) => Some(part.options.len()),
                    (false, None, false) => Some(0),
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
                                    false => shown.element(Input::new(&field)),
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
        .observed()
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
        host = host.track_focus(&focus.clone().tab_stop(stop)).on_key_down(
            move |event: &KeyDownEvent, window, cx| {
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
            },
        );
    }
    // a disabled fieldset's inputs are disabled, as a browser says them
    el(&STYLES, "input")
        .tag("input")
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
}
