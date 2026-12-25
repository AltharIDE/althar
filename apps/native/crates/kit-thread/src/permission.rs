//! `thread/Permission`: an agent asking leave to do something, answered in place. ACP permission requests carry
//! options of four kinds: allow once, allow always, reject once, reject always. The agent asks; Althar answers, so a
//! rule saved here is Althar's and answers for every agent in the project. Most requests never get here: the project's
//! rules and the lead answer them, and only what the rules keep for the person arrives as a card.
//!
//! What can't be undone (ADR-097) is a card of its own: the action on its button, what can't be taken back, the words
//! it would post and where the call goes; Not now or the action.
//!
//! Several at once are a stack (`Permissions`), one at a time with the rest peeking underneath; what was allowed
//! without the person is one quiet line that opens to each (`Allowed`).
//!
//! Not yet as the web's: the card's beat and exit are drawn on a frame around the Ask card, its radius, since the card
//! is the kit's; the lead in "answered by the lead" is named in words, as an AskNote holds words only; an option's
//! focus ring is drawn on it as its radio takes focus (`:has(.radio:focus-visible)`), as an inline outline.

use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use althar_kit::half_written::{half_written, keep_half_written};
use althar_kit::{
    control::{Pointer, focus_handle},
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{
        Brand, BrandMark, Icon, IconName,
        vocabulary::{AllowedBy, Decision, PermissionScope},
    },
    motion::{heard, now, reduced_motion},
    observe::ObservePart as _,
    primitives::{
        AskAnswered, AskCard, AskFoot, AskNote, Button, ButtonVariant, Caret, CopyButton,
        Disclosure, DisclosureTrigger, Field, FieldProps, Fold, Form, Model, ModelInfo, OpenWith,
        Provide, Select, SelectOption, SelectVariant, VisuallyHidden, overlaid,
    },
};
use althar_tokens as tokens;
use althar_words::{Part, types::PermissionText, words};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    accesskit, div, prelude::FluentBuilder as _,
};
use serde::{Deserialize, Serialize};

use crate::part::IntoEl;

static STYLES: Module = Module::new("thread/Permission/Permission.module.css");
/// `primitives/Ask`'s module, which an answered line's note is drawn on where it holds more than words.
static ASK: Module = Module::new("primitives/Ask/Ask.module.css");
/// `primitives/Code`'s module, which a prefix among words is drawn on.
static CODE: Module = Module::new("primitives/Code/Code.module.css");

/// Where a call that can't be undone goes: one of the person's MCP servers, by name and mark, and its tool; or a
/// command.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum IrreversibleThrough {
    Server {
        server: SharedString,
        brand: Option<Brand>,
        tool: SharedString,
    },
    Command {
        command: SharedString,
    },
}

/// What a card that can't be undone says.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct IrreversibleWords {
    /// The action, as its button says it: Merge #635.
    pub verb: SharedString,
    /// What it did, once allowed: Merged #635.
    pub done: SharedString,
    /// What can't be taken back, in one line.
    pub stays: SharedString,
    /// The words it would post, for one that speaks for the person.
    #[serde(default)]
    pub words: Option<SharedString>,
    pub through: IrreversibleThrough,
}

/// One request.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionRequest {
    pub id: SharedString,
    /// What it wants to do, in a sentence.
    pub what: SharedString,
    pub cmd: SharedString,
    /// Why it asks, in its own words.
    pub why: Option<SharedString>,
    /// The model asking.
    pub agent: Option<ModelInfo>,
    /// The step it is on.
    pub step: Option<SharedString>,
    /// The start of the command an "always" would cover.
    pub prefix: Option<SharedString>,
    /// What the request is a kind of, as the scope of an "always".
    pub kind: Option<SharedString>,
    /// The answers the agent offers, in its order. Without them: allow once, allow always, deny.
    pub offers: Option<Vec<Decision>>,
    /// The scopes each "always" offers. Without it, every scope the request carries.
    pub scopes: Option<HashMap<Decision, Vec<PermissionScope>>>,
    /// What can't be undone.
    pub irreversible: Option<IrreversibleWords>,
    /// What to do instead, as the person wrote it with a Deny that didn't go through: there again, to be sent.
    pub unsent: Option<SharedString>,
    /// What the person is writing with a Deny is kept under this name while its card isn't drawn, its own among every
    /// card's.
    pub memory: Option<SharedString>,
    /// How many of the person's answers to it didn't go through: one more, and it waits in its stack again, behind the
    /// card in front.
    pub refused: usize,
}

/// An answer: what was decided about which command, and how far an "always" reaches or what to do instead.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PermissionAnswer {
    pub decision: Decision,
    pub cmd: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<PermissionScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<SharedString>,
}

impl PermissionAnswer {
    fn once(cmd: SharedString) -> PermissionAnswer {
        PermissionAnswer {
            decision: Decision::AllowOnce,
            cmd,
            scope: None,
            note: None,
        }
    }
}

/// Who answered a request before the person did.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "by", rename_all = "camelCase")]
pub enum AnsweredBy {
    /// The rule, as it is written.
    Rule {
        rule: SharedString,
    },
    Lead {
        lead: ModelInfo,
    },
}

/// Whether an answer is a no.
pub fn refuses(decision: Decision) -> bool {
    matches!(decision, Decision::Deny | Decision::DenyAlways)
}

const OFFERS: [Decision; 3] = [Decision::AllowOnce, Decision::AllowAlways, Decision::Deny];

/// The scopes an "always" offers for a request, with their words, narrowest first: this command, then how it starts,
/// then its kind, as far as the request carries them and the consumer allows.
pub fn scope_choices(
    request: &PermissionRequest,
    decision: Decision,
    exact: &str,
    prefix: &dyn Fn(&str) -> String,
) -> Vec<(PermissionScope, SharedString)> {
    let mut carried = vec![(PermissionScope::Exact, SharedString::from(exact.to_owned()))];
    if let Some(start) = request.prefix.as_ref().filter(|p| !p.is_empty()) {
        carried.push((PermissionScope::Prefix, prefix(start).into()));
    }
    if let Some(kind) = request.kind.as_ref().filter(|k| !k.is_empty()) {
        carried.push((PermissionScope::Kind, kind.clone()));
    }
    match request
        .scopes
        .as_ref()
        .and_then(|scopes| scopes.get(&decision))
    {
        None => carried,
        Some(allowed) => carried
            .into_iter()
            .filter(|(scope, _)| allowed.contains(scope))
            .collect(),
    }
}

/// The scopes an "always" offers for a request, narrowest first.
pub fn scopes_for(request: &PermissionRequest, decision: Decision) -> Vec<PermissionScope> {
    scope_choices(request, decision, "", &|_| String::new())
        .into_iter()
        .map(|(scope, _)| scope)
        .collect()
}

/// The answers a card offers: the request's own, less an "always" with no scope to keep it by.
pub fn offers_for(request: &PermissionRequest) -> Vec<Decision> {
    request
        .offers
        .clone()
        .unwrap_or_else(|| OFFERS.to_vec())
        .into_iter()
        .filter(|d| match d {
            Decision::AllowOnce | Decision::Deny => true,
            Decision::AllowAlways | Decision::DenyAlways => !scopes_for(request, *d).is_empty(),
        })
        .collect()
}

/// An option's words, or what was decided.
fn option_words(t: &PermissionText, decision: Decision, decided: bool) -> &'static str {
    let words = if decided { &t.decided } else { &t.option };
    match decision {
        Decision::AllowOnce => words.allow_once,
        Decision::AllowAlways => words.allow_always,
        Decision::Deny => words.deny,
        Decision::DenyAlways => words.deny_always,
    }
}

/// How far an "always" reaches, in words: a prefix in code.
fn scope_said(scope: PermissionScope, request: &PermissionRequest, t: &PermissionText) -> El {
    let said = El::new().tag("span");
    match scope {
        PermissionScope::Prefix => match &request.prefix {
            Some(prefix) => t
                .prefix_said(prefix.clone())
                .into_iter()
                .fold(said, |said, part| match part {
                    Part::Words(words) => said.text(words.into_owned()),
                    // `<Code>`, on its own module, a span of the line
                    Part::Item(prefix) => said.child(el(&CODE, "code").tag("code").text(prefix)),
                }),
            None => said.text(t.exact),
        },
        PermissionScope::Exact => said.text(t.exact),
        PermissionScope::Kind => said.text(request.kind.clone().unwrap_or(t.exact.into())),
    }
}

/// How an answer goes: a yes beats once in violet and lifts away, a no steps aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Beat,
    Out,
    OutNo,
}

impl Phase {
    fn class(self) -> &'static str {
        match self {
            Phase::Beat => "beat",
            Phase::Out => "out",
            Phase::OutNo => "outNo",
        }
    }
}

const BEAT: Duration = Duration::from_millis(420);
const OUT: Duration = tokens::EXIT;

/// Where a leaving card stands this long after its answer, or none once it has gone.
fn phase_at(denied: bool, since: Duration) -> Option<Phase> {
    match denied {
        true if since < OUT => Some(Phase::OutNo),
        true => None,
        false if since < BEAT => Some(Phase::Beat),
        false if since < BEAT + OUT => Some(Phase::Out),
        false => None,
    }
}

type OnAnswer = Rc<dyn Fn(&PermissionAnswer, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

fn named(id: &ElementId, what: impl Into<String>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), what.into().into())
}

/// What a card keeps across frames.
struct CardKept {
    /// What its note started from: what didn't go through, or was half written as it was last drawn.
    given: Option<SharedString>,
    pick: Decision,
    scope: PermissionScope,
    note: SharedString,
    brought: bool,
}

/// Keeps what is being written with its Deny, while its card isn't drawn.
fn keep_note(request: &PermissionRequest, kept: &CardKept, answered: bool) {
    let writing = kept.pick == Decision::Deny && !answered && !kept.note.trim().is_empty();
    keep_half_written(request.memory.as_ref(), writing.then(|| kept.note.clone()));
}

/// One card, as a lone permission and a stack's front draw it.
struct Card<'a> {
    id: ElementId,
    request: &'a PermissionRequest,
    project: SharedString,
    default_decision: Option<Decision>,
    default_scope: PermissionScope,
    pos: usize,
    total: usize,
    phase: Option<Phase>,
    focus_on_mount: Option<FocusOnMount>,
    waited: Option<SharedString>,
    held: Option<AnyElement>,
    words: PermissionWords,
    on_answer: OnAnswer,
    on_all: Option<Then>,
    t: PermissionText,
}

impl Card<'_> {
    fn render(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let Card {
            id,
            request,
            project,
            default_decision,
            default_scope,
            pos,
            total,
            phase,
            focus_on_mount,
            waited,
            held,
            words: given,
            on_answer,
            on_all,
            t,
        } = self;
        let instead_placeholder = given
            .instead_placeholder
            .unwrap_or_else(|| t.instead_placeholder.to_owned());
        let kicker = |words: &str| {
            let mut kicker = El::new().tag("span").text(words.to_owned());
            if total > 1 {
                kicker = kicker.child(
                    el(&STYLES, "pos")
                        .tag("span")
                        .text(format!(" · {}", t.position(pos as f64, total as f64))),
                );
            }
            kicker
        };
        let who = (request.step.is_some() || request.agent.is_some()).then(|| {
            // the step and the model, each an item of the head's row
            let mut who = El::new()
                .tag("span")
                .style("display", "flex")
                .style("align-items", "center")
                .style("gap", "5px");
            if let Some(step) = &request.step {
                who = who.child(El::new().tag("span").text(format!("{step} ·")));
            }
            if let Some(agent) = &request.agent {
                who = who.element(Model::new(named(&id, "agent"), agent.clone()).short(true));
            }
            who
        });
        let answered = phase.is_some();
        let waited = waited.filter(|waited| !waited.is_empty()).map(|waited| {
            el(&STYLES, "waited")
                .tag("p")
                .child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Clock).size(12.)),
                )
                .child(El::new().tag("span").text(waited))
        });

        if let Some(words) = &request.irreversible {
            let focus = focus_handle(&named(&id, "act"), window, cx);
            let mut card = AskCard::new(named(&id, "card"), IconName::Lock, kicker(t.irreversible))
                .what(El::new().tag("span").text(request.what.clone()));
            if let Some(who) = who {
                card = card.who(who);
            }
            let mut inside =
                El::new().child(el(&STYLES, "stays").tag("p").text(words.stays.clone()));
            if let Some(said) = &words.words {
                inside = inside.child(el(&STYLES, "words").tag("blockquote").text(said.clone()));
            }
            inside = inside.child(
                el(&STYLES, "from")
                    .tag("p")
                    .child(through(&id, &words.through)),
            );
            inside = inside.when_some(waited, |inside, waited| inside.child(waited));
            let (deny, allow) = (on_answer.clone(), on_answer.clone());
            let (cmd_no, cmd_yes) = (request.cmd.clone(), request.cmd.clone());
            let mut foot = AskFoot::new()
                .child(
                    Button::new(named(&id, "not-now"), t.not_now)
                        .variant(ButtonVariant::Quiet)
                        .disabled(answered)
                        .on_click(move |_, window, cx| {
                            deny(
                                &PermissionAnswer {
                                    decision: Decision::Deny,
                                    cmd: cmd_no.clone(),
                                    scope: None,
                                    note: Some("".into()),
                                },
                                window,
                                cx,
                            )
                        }),
                )
                .child(
                    Button::new(named(&id, "act"), words.verb.clone())
                        .variant(ButtonVariant::Signal)
                        .kbd("↵")
                        .disabled(answered)
                        .track_focus(&focus)
                        .on_click(move |_, window, cx| {
                            allow(&PermissionAnswer::once(cmd_yes.clone()), window, cx)
                        }),
                );
            if let (true, Some(all)) = (total > 1, on_all) {
                foot = foot.child(
                    Button::new(named(&id, "all"), t.allow_all((total - pos + 1) as f64))
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| all(window, cx)),
                );
            }
            // once, as it first shows, by what it was told then
            let brought = window.use_keyed_state(named(&id, "brought"), cx, |_, _| false);
            if !*brought.read(cx) {
                brought.update(cx, |b, _| *b = true);
                if let Some(how) = focus_on_mount {
                    window.defer(cx, move |window, cx| {
                        if how.takes(window, cx) {
                            focus.focus(window, cx)
                        }
                    });
                }
            }
            return framed(&id, phase, card.child(inside).child(foot));
        }

        let offers = offers_for(request);
        let unsent = request.unsent.clone();
        let kept = window.use_keyed_state(named(&id, "kept"), cx, {
            let offers = offers.clone();
            let unsent = unsent.or_else(|| half_written(request.memory.as_ref()));
            move |_, _| CardKept {
                given: unsent.clone(),
                pick: (unsent.is_some().then_some(Decision::Deny))
                    .or(default_decision)
                    .filter(|d| offers.contains(d))
                    .or(offers.first().copied())
                    .unwrap_or(Decision::AllowOnce),
                scope: default_scope,
                note: unsent.unwrap_or_default(),
                brought: false,
            }
        });
        let unsent = kept.read(cx).given.clone();
        let pick = kept.read(cx).pick;
        keep_note(request, kept.read(cx), answered);
        let scope = kept.read(cx).scope;
        let no = refuses(pick);
        let denying = pick == Decision::Deny;

        let choices_of =
            |d: Decision| scope_choices(request, d, t.exact, &|prefix| t.prefix_option(prefix));
        let scope_of = |d: Decision| {
            let offered: Vec<PermissionScope> = choices_of(d).into_iter().map(|(s, _)| s).collect();
            if offered.contains(&scope) {
                scope
            } else {
                offered.first().copied().unwrap_or(PermissionScope::Exact)
            }
        };
        let answer = {
            let (request, kept) = (request.clone(), kept.clone());
            move |cx: &App| -> PermissionAnswer {
                let kept = kept.read(cx);
                let offered = |d: Decision| -> PermissionScope {
                    let offered = scopes_for(&request, d);
                    if offered.contains(&kept.scope) {
                        kept.scope
                    } else {
                        offered.first().copied().unwrap_or(PermissionScope::Exact)
                    }
                };
                let cmd = request.cmd.clone();
                match kept.pick {
                    Decision::AllowOnce => PermissionAnswer::once(cmd),
                    d @ (Decision::AllowAlways | Decision::DenyAlways) => PermissionAnswer {
                        decision: d,
                        cmd,
                        scope: Some(offered(d)),
                        note: None,
                    },
                    Decision::Deny => PermissionAnswer {
                        decision: Decision::Deny,
                        cmd,
                        scope: None,
                        note: Some(kept.note.clone()),
                    },
                }
            }
        };
        let submit: Then = {
            let on_answer = on_answer.clone();
            Rc::new(move |window, cx| {
                if !answered {
                    on_answer(&answer(cx), window, cx);
                }
            })
        };
        let set_pick = {
            let kept = kept.clone();
            Rc::new(move |d: Decision, window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, cx| {
                    kept.pick = d;
                    cx.notify();
                });
                window.refresh();
            })
        };

        // the command, whole, to copy
        let cmd_id = named(&id, "cmd");
        let cmd = el(&STYLES, "cmd")
            .child(
                el(&STYLES, "prompt")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .text("$"),
            )
            .child(
                el(&STYLES, "cmdText")
                    .tag("code")
                    .id(cmd_id.clone())
                    .on(div()
                        .id(cmd_id.clone())
                        .role(Role::Code)
                        .aria_label(t.command)
                        .track_focus(&focus_handle(&cmd_id, window, cx).tab_stop(true)))
                    .observed()
                    .text(request.cmd.clone()),
            )
            .child(
                el(&STYLES, "copy")
                    .element(CopyButton::new(named(&id, "copy"), request.cmd.clone()).ghost(true)),
            )
            // the web's CopyButton says "Copied" in a live region after its button, an item of the row with its gap;
            // the kit's has none, and the engine draws a childless item as none: it holds a zero-width space
            .child(
                El::new()
                    .tag("span")
                    .attr("aria-live", "polite")
                    .text("\u{200b}"),
            );

        let handles: Vec<FocusHandle> = (0..offers.len())
            .map(|i| focus_handle(&named(&id, format!("radio-{i}")), window, cx))
            .collect();
        // once, as it first shows, by what it was told then
        if !kept.read(cx).brought {
            kept.update(cx, |kept, _| kept.brought = true);
            if let (Some(how), Some(at)) = (focus_on_mount, offers.iter().position(|d| *d == pick))
            {
                let handle = handles[at].clone();
                window.defer(cx, move |window, cx| {
                    if how.takes(window, cx) {
                        handle.focus(window, cx)
                    }
                });
            }
        }
        // a key that came up from the note: what is typed in it picks no answer
        let in_note = Rc::new(std::cell::Cell::new(false));
        let options_id = named(&id, "options");
        let mut options = el(&STYLES, "options")
            .tag("fieldset")
            .id(options_id.clone())
            .on(div().id(options_id).role(Role::Group).aria_label(t.legend))
            .observed()
            // `.legend`: there for assistive technology alone, as the group's name says it
            .element(VisuallyHidden::new(t.legend));
        let count = offers.len();
        for (i, d) in offers.iter().copied().enumerate() {
            let on = pick == d;
            let radio_id = named(&id, format!("radio-{i}"));
            let focus = handles[i].clone();
            let pointer = Pointer::read(
                &radio_id,
                &focus,
                forced::take(Kind::new("input")),
                window,
                cx,
            );
            let host = Pointer::track(
                &radio_id,
                div().id(named(&radio_id, "label")).on_click({
                    let set_pick = set_pick.clone();
                    move |_, window, cx| set_pick(d, window, cx)
                }),
                window,
                cx,
            );
            let radio = {
                let (set_pick, submit, handles, offers) = (
                    set_pick.clone(),
                    submit.clone(),
                    handles.clone(),
                    offers.clone(),
                );
                div()
                    .id(radio_id.clone())
                    .role(Role::RadioButton)
                    .aria_label(option_words(&t, d, false))
                    .aria_toggled(if on {
                        accesskit::Toggled::True
                    } else {
                        accesskit::Toggled::False
                    })
                    .track_focus(&focus.clone().tab_stop(on))
                    .key_context(crate::CHOICE)
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        let to = match key {
                            "down" | "right" => (i + 1) % count,
                            "up" | "left" => (i + count - 1) % count,
                            "space" => i,
                            "enter" => {
                                // with a modifier it is not the button's key, and gives nothing
                                if !event.is_held && event.keystroke.modifiers.modified() {
                                    return;
                                }
                                if !event.is_held {
                                    submit(window, cx);
                                }
                                cx.stop_propagation();
                                return;
                            }
                            _ => return,
                        };
                        cx.stop_propagation();
                        handles[to].focus(window, cx);
                        set_pick(offers[to], window, cx);
                    })
            };
            let label = el(&STYLES, "optionLabel")
                .tag("label")
                .id(named(&radio_id, "label"))
                .on(host)
                .observed()
                .child(
                    el(&STYLES, "radio")
                        .tag("input")
                        .attr("type", "radio")
                        .id(radio_id.clone())
                        .on(radio)
                        .observed(),
                )
                .child(
                    el(&STYLES, "key")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .text((i + 1).to_string()),
                )
                .child(El::new().tag("span").text(option_words(&t, d, false)));
            // a part of its own: its edge eases as it is pointed at and picked, which the web's capture samples
            let mut option = el(&STYLES, "option")
                .id(named(&radio_id, "option"))
                .on(div().id(named(&radio_id, "option")))
                .finish(|option| option.part("option").into_any_element())
                .when(on, |option| option.class(&STYLES, "on"))
                .child(label);
            if pointer.focus_visible {
                option = option
                    .style("outline", "1.5px solid var(--signal)")
                    .style("outline-offset", "1px");
            }
            option = option.pointer(Pointer {
                focus_visible: false,
                ..pointer
            });
            if matches!(d, Decision::AllowAlways | Decision::DenyAlways) {
                let offered = choices_of(d);
                if offered.len() > 1 {
                    let (kept, set_pick) = (kept.clone(), set_pick.clone());
                    let select = Select::new(
                        named(&id, format!("scope-{i}")),
                        offered
                            .iter()
                            .map(|(scope, label)| SelectOption {
                                value: scope_value(*scope).into(),
                                label: label.clone(),
                                disabled: false,
                            })
                            .collect(),
                        Some(scope_value(scope_of(d)).into()),
                    )
                    .variant(SelectVariant::Filled)
                    .label(if d == Decision::AllowAlways {
                        t.scope_label
                    } else {
                        t.never_scope_label
                    })
                    .on_change(move |value, window, cx| {
                        if let Some(next) = scope_of_value(&value) {
                            kept.update(cx, |kept, _| kept.scope = next);
                        }
                        set_pick(d, window, cx);
                    });
                    option = option.child(
                        el(&STYLES, "scopeLine")
                            .tag("span")
                            .element(select)
                            .child(El::new().tag("span").text(t.in_project(&project))),
                    );
                } else if let Some((only, _)) = offered
                    .first()
                    .filter(|(s, _)| *s != PermissionScope::Exact)
                {
                    option = option.child(
                        el(&STYLES, "scopeLine")
                            .tag("span")
                            .child(scope_said(*only, request, &t).class(&STYLES, "scopeOnly"))
                            .child(El::new().tag("span").text(t.in_project(&project))),
                    );
                }
            }
            if d == Decision::Deny && denying {
                let kept = kept.clone();
                let field_id = named(&id, "instead");
                // as Deny is picked its note takes focus, once
                // but not for one given back, which came by itself
                let given_back = unsent.is_some();
                let noting = window.use_keyed_state(named(&id, "noting"), cx, |_, _| given_back);
                let asked = window.use_keyed_state(named(&id, "asked"), cx, |_, _| {
                    Rc::new(std::cell::Cell::new(false))
                });
                if !*noting.read(cx) {
                    noting.update(cx, |n, _| *n = true);
                    asked.read(cx).set(true);
                }
                let asked = asked.read(cx).clone();
                let in_note = in_note.clone();
                let noted = request.clone();

                option = option.child(
                    el(&STYLES, "note")
                        .id(named(&id, "note"))
                        .on(div()
                            .id(named(&id, "note"))
                            .on_key_down(move |_: &KeyDownEvent, _, _| in_note.set(true)))
                        .element(
                            Field::new(field_id)
                                .props(FieldProps {
                                    placeholder: Some(instead_placeholder.clone()),
                                    aria_label: Some(t.instead.to_owned()),
                                    ..FieldProps::default()
                                })
                                .default_value(unsent.clone().unwrap_or_default().to_string())
                                .focus_when(asked)
                                .on_change(move |value, _, cx| {
                                    let value = value.clone();
                                    kept.update(cx, |kept, _| kept.note = value);
                                    keep_note(&noted, kept.read(cx), false);
                                }),
                        ),
                );
            } else if d == Decision::Deny {
                let noting = window.use_keyed_state(named(&id, "noting"), cx, |_, _| false);
                noting.update(cx, |n, _| *n = false);
            }
            options = options.child(option);
        }

        let mut form = El::new()
            .tag("form")
            .id(named(&id, "form"))
            .on(div()
                .id(named(&id, "form"))
                .role(Role::Form)
                .aria_label(match total > 1 {
                    true => format!("{} · {}", t.kicker, t.position(pos as f64, total as f64)),
                    false => t.kicker.to_owned(),
                })
                .on_key_down({
                    let (set_pick, offers) = (set_pick.clone(), offers.clone());
                    move |event: &KeyDownEvent, window, cx| {
                        let keys = &event.keystroke;
                        if in_note.replace(false) || answered || keys.modifiers.modified() {
                            return;
                        }
                        if let Some(d) = keys
                            .key
                            .parse::<usize>()
                            .ok()
                            .and_then(|n| n.checked_sub(1))
                            .and_then(|at| offers.get(at))
                        {
                            cx.stop_propagation();
                            set_pick(*d, window, cx);
                        }
                    }
                }))
            .observed()
            .element(Provide::new(Rc::new(Form::new(submit.clone())), options));
        form = form.when_some(waited, |form, waited| form.child(waited));
        if let Some(held) = held {
            form = form.child(el(&STYLES, "why").tag("p").element(held));
        }
        let mut foot = AskFoot::new().child({
            let submit = submit.clone();
            Button::new(named(&id, "answer"), if no { t.deny } else { t.allow })
                .variant(ButtonVariant::Signal)
                .kbd("↵")
                .submit(true)
                .on_click(move |_, window, cx| submit(window, cx))
        });
        if let (true, Some(all)) = (total > 1, on_all) {
            foot = foot.child(
                Button::new(named(&id, "all"), t.allow_all((total - pos + 1) as f64))
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| all(window, cx)),
            );
        }
        foot = foot.child(
            el(&STYLES, "keys")
                .tag("span")
                .attr("aria-hidden", "true")
                .text(t.keys(count as f64)),
        );
        let form = form.element(foot);

        let mut card = AskCard::new(named(&id, "card"), IconName::Lock, kicker(t.kicker))
            .what(El::new().tag("span").text(request.what.clone()));
        if let Some(who) = who {
            card = card.who(who);
        }
        let mut inside = El::new().child(cmd);
        if let Some(why) = &request.why {
            inside = inside.child(el(&STYLES, "why").tag("p").text(why.clone()));
        }
        framed(&id, phase, card.child(inside).child(form))
    }
}

/// The card in the frame its motion is drawn on: the part "card", as the web's motion capture names it.
fn framed(id: &ElementId, phase: Option<Phase>, card: AskCard) -> AnyElement {
    let mut frame = el(&STYLES, "card")
        .id(named(id, "frame"))
        .on(div().id(named(id, "frame")))
        .style("border-radius", "var(--r-lg)")
        .finish(|frame| frame.part("card").into_any_element());
    if let Some(phase) = phase {
        frame = frame.maybe_class(&STYLES, phase.class());
    }
    frame.element(card).into_any_element()
}

fn scope_value(scope: PermissionScope) -> &'static str {
    match scope {
        PermissionScope::Prefix => "prefix",
        PermissionScope::Exact => "exact",
        PermissionScope::Kind => "kind",
    }
}

fn scope_of_value(value: &str) -> Option<PermissionScope> {
    Some(match value {
        "prefix" => PermissionScope::Prefix,
        "exact" => PermissionScope::Exact,
        "kind" => PermissionScope::Kind,
        _ => return None,
    })
}

/// Where a call that can't be undone goes, quietly: the server's mark, its name and the tool; or the command.
fn through(id: &ElementId, through: &IrreversibleThrough) -> El {
    match through {
        IrreversibleThrough::Command { command } => {
            let code = named(id, "through");
            el(&STYLES, "throughCommand")
                .tag("code")
                .id(code.clone())
                .on(div().id(code).role(Role::Code).tab_index(0))
                .observed()
                .text(command.clone())
        }
        IrreversibleThrough::Server {
            server,
            brand,
            tool,
        } => {
            let mark = match brand {
                Some(brand) => El::new()
                    .tag("svg")
                    .styling(BrandMark::new(*brand).size(11.)),
                None => El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Plug).size(11.)),
            };
            el(&STYLES, "through")
                .tag("span")
                .child(mark)
                .text(server.clone())
                .child(el(&STYLES, "tool").tag("span").text(tool.clone()))
        }
    }
}

/// An answered line's note with more than words in it (`<AskNote>` around a `<Code>` or a `<Model>`): the `<span>`
/// AskNote draws, on Ask's own module, since the native AskNote holds words alone.
fn note() -> El {
    el(&ASK, "note").tag("span")
}

/// What follows an answer once given: the command, its scope, or its note.
fn said(
    answer: &PermissionAnswer,
    request: &PermissionRequest,
    project: &str,
    t: &PermissionText,
) -> AnyElement {
    match answer.decision {
        Decision::AllowOnce => AskNote::new(answer.cmd.clone())
            .code(true)
            .into_any_element(),
        Decision::Deny => AskNote::new(
            answer
                .note
                .clone()
                .filter(|n| !n.is_empty())
                .unwrap_or(answer.cmd.clone()),
        )
        .code(true)
        .into_any_element(),
        Decision::AllowAlways | Decision::DenyAlways => note()
            .text("· ")
            .child(scope_said(
                answer.scope.unwrap_or(PermissionScope::Exact),
                request,
                t,
            ))
            .text(format!(" · {}", t.saved_to(project)))
            .into_any_element(),
    }
}

/// Who answered before the person did.
fn by(id: &ElementId, who: &AnsweredBy, t: &PermissionText) -> AnyElement {
    match who {
        AnsweredBy::Rule { rule } => {
            AskNote::new(format!("· {}", t.answered_by_rule(rule))).into_any_element()
        }
        AnsweredBy::Lead { lead } => t
            .answered_by_lead(())
            .into_iter()
            .fold(note().text("· "), |note, part| match part {
                Part::Words(words) => note.text(words.into_owned()),
                Part::Item(()) => {
                    note.inline(Model::new(named(id, "lead"), lead.clone()).short(true))
                }
            })
            .into_any_element(),
    }
}

/// What a story's JSON gives a permission beside its request.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionProps {
    /// What it asks: read beside these from the same props (`{...request}`).
    #[serde(skip)]
    pub request: PermissionRequest,
    /// The project whose rules an "always" answer is saved to.
    pub project: SharedString,
    /// The answer, when the consumer holds it: null for not yet answered.
    #[serde(deserialize_with = "present")]
    pub answer: Option<Option<PermissionAnswer>>,
    pub default_answer: Option<PermissionAnswer>,
    /// It was answered before the person did, by a rule or the lead. Shown without Undo.
    pub answered_by: Option<AnsweredBy>,
    pub default_decision: Option<Decision>,
    pub default_scope: Option<PermissionScope>,
    /// Take focus as it first shows (`true` or `"idle"`).
    pub focus_on_mount: Option<FocusOnMount>,
    /// How long it has waited, and where else it reached the person: "Waiting 40 min · sent to your iPhone at 13:20".
    pub waited: Option<SharedString>,
    /// Its words, in place of the kit's, where given.
    pub text: PermissionWords,
}

/// The words a consumer gives in place of the kit's (`text`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionWords {
    pub instead_placeholder: Option<String>,
}

/// Whether a card takes focus as it first shows: always, or only while focus is nowhere else (`"idle"`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum FocusOnMount {
    Always(bool),
    Idle(String),
}

impl FocusOnMount {
    /// Only while focus is nowhere else.
    fn idle() -> FocusOnMount {
        FocusOnMount::Idle("idle".into())
    }

    /// Whether a card told so takes focus now.
    fn takes(&self, window: &Window, cx: &App) -> bool {
        match self {
            FocusOnMount::Always(always) => *always,
            FocusOnMount::Idle(_) => focus_is_idle(window, cx),
        }
    }
}

/// Focus is on the window itself, with nothing open over the page: nothing the person is at that a card would take
/// focus from. Focus left with a part that has gone is on the window, as the web's goes to the page's body. The web
/// also asks that no text is selected, which a window here has no one selection to ask of.
fn focus_is_idle(window: &Window, cx: &App) -> bool {
    window
        .focused(cx)
        .is_none_or(|focus| !focus.is_rendered(window))
        && !overlaid(window, cx)
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(de).map(Some)
}

/// What a permission keeps across frames.
#[derive(Default)]
struct Kept {
    started: bool,
    answer: Option<PermissionAnswer>,
    answered_here: bool,
    /// The answer given here, and when, held on the card until its motion is done.
    leaving: Option<(PermissionAnswer, Instant)>,
}

/// One request, answerable in place. Once answered it folds to a line saying what was said, with Undo when the
/// consumer can take it back.
#[derive(IntoElement)]
pub struct Permission {
    id: ElementId,
    props: PermissionProps,
    held: Option<AnyElement>,
    on_answer: Option<OnAnswer>,
    on_undo: Option<OnAnswer>,
    text: PermissionText,
}

impl Permission {
    pub fn new(id: impl Into<ElementId>, props: PermissionProps) -> Permission {
        Permission {
            id: id.into(),
            props,
            held: None,
            on_answer: None,
            on_undo: None,
            text: words().kit.thread.permission,
        }
    }

    /// Where the rules keep it for the person: why no "always allow" is offered, and a way out.
    pub fn held(mut self, held: impl IntoElement) -> Permission {
        self.held = Some(held.into_any_element());
        self
    }

    pub fn on_answer(
        mut self,
        on: impl Fn(&PermissionAnswer, &mut Window, &mut App) + 'static,
    ) -> Permission {
        self.on_answer = Some(Rc::new(on));
        self
    }

    pub fn on_undo(
        mut self,
        on: impl Fn(&PermissionAnswer, &mut Window, &mut App) + 'static,
    ) -> Permission {
        self.on_undo = Some(Rc::new(on));
        self
    }
}

/// Where a leaving card stands now, asking for the next frame while it moves.
fn leaving_phase(denied: bool, at: Instant, window: &mut Window, cx: &App) -> Option<Phase> {
    if reduced_motion(cx) {
        return None;
    }
    let phase = phase_at(denied, now(cx).saturating_duration_since(at));
    if phase.is_some() {
        window.request_animation_frame();
    }
    phase
}

impl RenderOnce for Permission {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Permission {
            id,
            props,
            held,
            on_answer,
            on_undo,
            text: t,
        } = self;
        let kept =
            window.use_keyed_state(named(&id, "kept-permission"), cx, |_, _| Kept::default());
        if !kept.read(cx).started {
            let start = props.default_answer.clone();
            kept.update(cx, |kept, _| {
                kept.started = true;
                kept.answer = start;
            });
        }
        // the card stays while its answer's motion plays
        let leaving = kept.read(cx).leaving.clone();
        let phase = leaving
            .as_ref()
            .and_then(|(answer, at)| leaving_phase(refuses(answer.decision), *at, window, cx));
        if let (Some((answer, _)), None) = (&leaving, phase) {
            let answer = answer.clone();
            kept.update(cx, |kept, _| {
                kept.leaving = None;
                kept.answer = Some(answer);
            });
        }
        let leaving = phase.is_some();
        let answer = match &props.answer {
            Some(answer) => answer.clone(),
            None => kept.read(cx).answer.clone(),
        };
        let request = &props.request;
        if let (Some(answer), false) = (answer, leaving) {
            let said_words: SharedString = match &request.irreversible {
                None => option_words(&t, answer.decision, true).into(),
                Some(_) if refuses(answer.decision) => t.not_now_said.into(),
                Some(words) => words.done.clone(),
            };
            let mut line = AskAnswered::new(named(&id, "answered"), said_words)
                .denied(refuses(answer.decision))
                .undo(t.undo)
                .focus_on_mount(kept.read(cx).answered_here);
            if let (None, Some(undo)) = (&props.answered_by, on_undo) {
                let (kept, answer) = (kept.clone(), answer.clone());
                line = line.on_undo(move |window, cx| {
                    kept.update(cx, |kept, _| {
                        kept.answered_here = false;
                        kept.answer = None;
                    });
                    undo(&answer, window, cx);
                    window.refresh();
                });
            }
            if request.irreversible.is_none() {
                line = line.child(said(&answer, request, &props.project, &t));
            }
            if let Some(who) = &props.answered_by {
                line = line.child(by(&id, who, &t));
            }
            return El::new().element(line).into_any_element();
        }
        let answered: OnAnswer = {
            let kept = kept.clone();
            Rc::new(
                move |answer: &PermissionAnswer, window: &mut Window, cx: &mut App| {
                    if let Some(on) = &on_answer {
                        on(answer, window, cx);
                    }
                    let at = heard(cx);
                    let answer = answer.clone();
                    kept.update(cx, |kept, _| {
                        kept.answered_here = true;
                        kept.leaving = Some((answer, at));
                    });
                    window.refresh();
                },
            )
        };
        Card {
            id: id.clone(),
            request,
            project: props.project.clone(),
            default_decision: props.default_decision,
            default_scope: props.default_scope.unwrap_or(PermissionScope::Exact),
            pos: 1,
            total: 1,
            phase,
            focus_on_mount: props.focus_on_mount.clone(),
            waited: props.waited.clone(),
            held,
            words: props.text.clone(),
            on_answer: answered,
            on_all: None,
            t,
        }
        .render(window, cx)
    }
}

/// What a stack keeps across frames.
#[derive(Default)]
struct StackKept {
    /// Each with how many before it hadn't gone through: one more since, and it is no answer.
    answers: BTreeMap<SharedString, (PermissionAnswer, usize)>,
    answered_here: bool,
    /// The card that came to the front as the last was answered: it stays there.
    front: Option<SharedString>,
    /// The card in front while its motion plays: its id, whether it was a no, and when.
    leaving: Option<(SharedString, bool, Instant)>,
}

type OnEach = Rc<dyn Fn(&PermissionRequest, &PermissionAnswer, &mut Window, &mut App)>;

/// What a request of a stack says under it, as [`Permission::held`] does for one alone.
type WaitedOf = Rc<dyn Fn(&PermissionRequest) -> Option<SharedString>>;
type HeldOf = Rc<dyn Fn(&PermissionRequest) -> Option<AnyElement>>;

/// Several waiting at once, as a stack: one at a time, the rest showing underneath.
#[derive(IntoElement)]
pub struct Permissions {
    id: ElementId,
    items: Vec<PermissionRequest>,
    project: SharedString,
    on_answer: Option<OnEach>,
    on_undo: Option<OnEach>,
    focus_on_mount: Option<FocusOnMount>,
    held: Option<HeldOf>,
    waited: Option<WaitedOf>,
    text: PermissionText,
}

impl Permissions {
    pub fn new(
        id: impl Into<ElementId>,
        items: Vec<PermissionRequest>,
        project: impl Into<SharedString>,
    ) -> Permissions {
        Permissions {
            id: id.into(),
            items,
            project: project.into(),
            on_answer: None,
            on_undo: None,
            focus_on_mount: None,
            held: None,
            waited: None,
            text: words().kit.thread.permission,
        }
    }

    /// The first card takes focus as it shows, as a lone card's does; each card after one answered here takes it
    /// while nothing else has.
    pub fn focus_on_mount(mut self, focus: FocusOnMount) -> Permissions {
        self.focus_on_mount = Some(focus);
        self
    }

    /// How long a request has waited, beside the one in front.
    pub fn waited(
        mut self,
        waited: impl Fn(&PermissionRequest) -> Option<SharedString> + 'static,
    ) -> Permissions {
        self.waited = Some(Rc::new(waited));
        self
    }

    /// Why a request has no "always allow", under the one in front.
    pub fn held(
        mut self,
        held: impl Fn(&PermissionRequest) -> Option<AnyElement> + 'static,
    ) -> Permissions {
        self.held = Some(Rc::new(held));
        self
    }

    pub fn on_answer(
        mut self,
        on: impl Fn(&PermissionRequest, &PermissionAnswer, &mut Window, &mut App) + 'static,
    ) -> Permissions {
        self.on_answer = Some(Rc::new(on));
        self
    }

    pub fn on_undo(
        mut self,
        on: impl Fn(&PermissionRequest, &PermissionAnswer, &mut Window, &mut App) + 'static,
    ) -> Permissions {
        self.on_undo = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Permissions {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Permissions {
            id,
            items,
            project,
            on_answer,
            on_undo,
            focus_on_mount,
            held,
            waited,
            text: t,
        } = self;
        let kept = window.use_keyed_state(named(&id, "stack"), cx, |_, _| StackKept::default());
        let leaving = kept.read(cx).leaving.clone();
        let phase = leaving
            .as_ref()
            .and_then(|(_, denied, at)| leaving_phase(*denied, *at, window, cx));
        if leaving.is_some() && phase.is_none() {
            kept.update(cx, |kept, _| kept.leaving = None);
        }
        let answers: BTreeMap<SharedString, PermissionAnswer> = {
            let kept = &kept.read(cx).answers;
            (items.iter())
                .filter_map(|it| {
                    let (answer, refused) = kept.get(&it.id)?;
                    (*refused == it.refused).then(|| (it.id.clone(), answer.clone()))
                })
                .collect()
        };
        // Unless it didn't go through meanwhile: then it is there to answer at once.
        let leaving_id =
            (phase.and(leaving.map(|(id, ..)| id))).filter(|leaving| answers.contains_key(leaving));
        let waiting: Vec<&PermissionRequest> = items
            .iter()
            .filter(|it| !answers.contains_key(&it.id) || leaving_id.as_ref() == Some(&it.id))
            .collect();
        let answered_here = kept.read(cx).answered_here;

        let front = kept.read(cx).front.clone();
        let in_front = (leaving_id.iter().chain(&front))
            .find_map(|id| waiting.iter().find(|it| it.id == *id))
            .or(waiting.first())
            .copied();
        let Some(current) = in_front else {
            let given: Vec<(&PermissionRequest, &PermissionAnswer)> = items
                .iter()
                .filter_map(|it| answers.get(&it.id).map(|a| (it, a)))
                .collect();
            let denied = given.iter().filter(|(_, a)| refuses(a.decision)).count();
            let undo_all = on_undo.map(|undo| {
                let given: Vec<(PermissionRequest, PermissionAnswer)> = given
                    .iter()
                    .map(|(it, a)| ((*it).clone(), (*a).clone()))
                    .collect();
                let kept = kept.clone();
                move |window: &mut Window, cx: &mut App| {
                    for (it, a) in &given {
                        undo(it, a, window, cx);
                    }
                    kept.update(cx, |kept, _| {
                        kept.answers.clear();
                        kept.answered_here = false;
                    });
                    window.refresh();
                }
            });
            let line = match (given.as_slice(), items.len()) {
                ([(it, a)], 1) => AskAnswered::new(
                    named(&id, "answered"),
                    SharedString::from(option_words(&t, a.decision, true)),
                )
                .denied(refuses(a.decision))
                .child(said(a, it, &project, &t)),
                _ => AskAnswered::new(
                    named(&id, "answered"),
                    SharedString::from(t.stack_done((given.len() - denied) as f64, denied as f64)),
                ),
            };
            let mut line = line.undo(t.undo).focus_on_mount(answered_here);
            if let Some(undo) = undo_all {
                line = line.on_undo(undo);
            }
            return El::new().element(line).into_any_element();
        };

        let pos = items.len() - waiting.len() + 1;
        let peeks = waiting.len().saturating_sub(1).min(2);
        let record = {
            let kept = kept.clone();
            let refused: Vec<(SharedString, usize)> = (items.iter())
                .map(|it| (it.id.clone(), it.refused))
                .collect();
            Rc::new(
                move |next: BTreeMap<SharedString, PermissionAnswer>,
                      front: SharedString,
                      denied: bool,
                      window: &mut Window,
                      cx: &mut App| {
                    let at = heard(cx);
                    kept.update(cx, |kept, _| {
                        kept.front = (refused.iter())
                            .find(|(id, _)| !next.contains_key(id))
                            .map(|(id, _)| id.clone());
                        kept.answers = (refused.iter())
                            .filter_map(|(id, times)| {
                                Some((id.clone(), (next.get(id)?.clone(), *times)))
                            })
                            .collect();
                        kept.answered_here = true;
                        kept.leaving = Some((front, denied, at));
                    });
                    window.refresh();
                },
            )
        };
        let on_one: OnAnswer = {
            let (record, answers, on_answer, current) = (
                record.clone(),
                answers.clone(),
                on_answer.clone(),
                current.clone(),
            );
            Rc::new(
                move |a: &PermissionAnswer, window: &mut Window, cx: &mut App| {
                    if let Some(on) = &on_answer {
                        on(&current, a, window, cx);
                    }
                    let mut next = answers.clone();
                    next.insert(current.id.clone(), a.clone());
                    record(next, current.id.clone(), refuses(a.decision), window, cx);
                },
            )
        };
        let on_all: Then = {
            let waiting: Vec<PermissionRequest> = waiting.iter().map(|it| (*it).clone()).collect();
            let (answers, front) = (answers.clone(), current.id.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let mut next = answers.clone();
                for it in &waiting {
                    let a = PermissionAnswer::once(it.cmd.clone());
                    next.insert(it.id.clone(), a.clone());
                    if let Some(on) = &on_answer {
                        on(it, &a, window, cx);
                    }
                }
                record(next, front.clone(), false, window, cx);
            })
        };
        let card = Card {
            id: named(&id, format!("card-{}", current.id)),
            request: current,
            project: project.clone(),
            default_decision: None,
            default_scope: PermissionScope::Exact,
            pos,
            total: items.len(),
            phase: if leaving_id.as_ref() == Some(&current.id) {
                phase
            } else {
                None
            },
            focus_on_mount: if answered_here {
                Some(FocusOnMount::idle())
            } else {
                focus_on_mount
            },
            waited: waited.and_then(|waited| waited(current)),
            held: held.and_then(|held| held(current)),
            words: PermissionWords::default(),
            on_answer: on_one,
            on_all: Some(on_all),
            t,
        }
        .render(window, cx);
        // The card over the first peek, over the second, by `z-index`.
        let mut stack = el(&STYLES, "stack")
            .id(named(&id, "stack-box"))
            .style("padding-bottom", format!("{}px", peeks * 7))
            .element(card);
        for k in 0..2 {
            let gone = k >= peeks;
            stack = stack.child(
                el(&STYLES, if gone { "peek gone" } else { "peek" })
                    .tag("i")
                    .id(named(&id, format!("peek-{k}")))
                    .attr("aria-hidden", "true")
                    .style("bottom", format!("{}px", peeks.saturating_sub(k + 1) * 7))
                    .style("left", format!("{}px", 10 * (k + 1)))
                    .style("right", format!("{}px", 10 * (k + 1)))
                    .style("z-index", (2 - k).to_string()),
            );
        }
        stack.into_any_element().part("stack").into_any_element()
    }
}

/// Something allowed without the person: by a rule, or by the lead and why.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowedItem {
    pub id: SharedString,
    /// The step it came from, where there are steps to tell apart.
    #[serde(default)]
    pub step: Option<SharedString>,
    pub cmd: SharedString,
    pub by: AllowedBy,
    #[serde(default)]
    pub rule: Option<SharedString>,
    #[serde(default)]
    pub lead: Option<ModelInfo>,
    #[serde(default)]
    pub why: Option<SharedString>,
}

/// What a story's JSON gives Allowed.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AllowedProps {
    pub items: Vec<AllowedItem>,
    pub project: SharedString,
    pub open: Option<bool>,
    pub default_open: bool,
}

/// What was allowed without the person: one quiet line, which opens to each request and who said yes.
#[derive(IntoElement)]
pub struct Allowed {
    id: ElementId,
    props: AllowedProps,
    text: PermissionText,
    says: Option<(SharedString, SharedString)>,
}

impl Allowed {
    pub fn new(id: impl Into<ElementId>, props: AllowedProps) -> Allowed {
        Allowed {
            id: id.into(),
            props,
            text: words().kit.thread.permission,
            says: None,
        }
    }

    /// How many were allowed, and by whom, in its host's own words.
    pub fn says(mut self, count: impl Into<SharedString>, who: impl Into<SharedString>) -> Allowed {
        self.says = Some((count.into(), who.into()));
        self
    }

    /// What its line says: how many were allowed, and by whom.
    fn line(&self) -> (SharedString, SharedString) {
        self.says.clone().unwrap_or_else(|| {
            let items = &self.props.items;
            let total = items.len();
            let rules = items.iter().filter(|it| it.by == AllowedBy::Rule).count();
            let who =
                self.text
                    .allowed_who(rules as f64, (total - rules) as f64, &self.props.project);
            (self.text.allowed_count(total as f64).into(), who.into())
        })
    }
}

impl IntoEl for Allowed {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        El::new()
            .attr("data-rhythm", Rhythm::Allowed.name())
            .element(self.render(window, cx))
    }
}

impl RenderOnce for Allowed {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (count, who) = self.line();
        let Allowed {
            id, props, text: t, ..
        } = self;
        let press = named(&id, "row");
        let row = el(&STYLES, "allowedRow")
            .tag("button")
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Lock).size(11.)),
            )
            .child(el(&STYLES, "said").tag("span").text(count.clone()))
            .child(el(&STYLES, "saidNote").tag("span").text(format!("· {who}")))
            .child(el(&STYLES, "rule").tag("span").attr("aria-hidden", "true"))
            .element(Caret::new());
        let name = format!("{count} · {who}");
        let trigger = OpenWith(Box::new(move |opening| {
            let mut host = div()
                .id(press.clone())
                .role(Role::Button)
                .aria_label(SharedString::from(name))
                .track_focus(&opening.focus);
            if let Some(expanded) = opening.expanded {
                host = host.aria_expanded(expanded);
            }
            (row.id(press).on(host).observed().into_any_element(), true)
        }));
        let list_id = named(&id, "list");
        let mut list = el(&STYLES, "allowedList")
            .tag("ul")
            .id(list_id.clone())
            .on(div().id(list_id).role(Role::List))
            .observed();
        for it in &props.items {
            let li_id = named(&id, format!("item-{}", it.id));
            let mut li = El::new()
                .tag("li")
                .id(li_id.clone())
                .on(div().id(li_id).role(Role::ListItem))
                .observed();
            if it.step.is_none() {
                li = li.class(&STYLES, "noStep");
            }
            if let Some(step) = &it.step {
                li = li.child(el(&STYLES, "allowedStep").tag("span").text(step.clone()));
            }
            let by = match (it.by, &it.lead) {
                (AllowedBy::Lead, Some(lead)) => t
                    .allowed_by_lead(
                        Model::new(named(&id, format!("lead-{}", it.id)), lead.clone())
                            .short(true)
                            .into_any_element(),
                        it.why.clone().unwrap_or_default().into_any_element(),
                    )
                    .into_iter()
                    .fold(
                        el(&STYLES, "allowedBy").tag("span"),
                        |by, part| match part {
                            Part::Words(words) => by.text(words.into_owned()),
                            // the lead's model and why, in the line with the words around them
                            Part::Item(item) => by.inline(item),
                        },
                    ),
                _ => el(&STYLES, "allowedBy")
                    .tag("span")
                    .text(it.rule.clone().unwrap_or_default()),
            };
            let cmd = el(&STYLES, "allowedCmd").tag("code").text(it.cmd.clone());
            li = li.child(cmd).child(by);
            list = list.child(li);
        }
        let mut disclosure =
            Disclosure::new(named(&id, "disclosure")).default_open(props.default_open);
        if let Some(open) = props.open {
            disclosure = disclosure.open(open);
        }
        disclosure
            .child(DisclosureTrigger::new(trigger))
            .child(Fold::new().child(list))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(json: &str) -> PermissionRequest {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn an_always_with_no_scope_is_not_offered() {
        let plain = request(r#"{ "id": "a", "what": "?", "cmd": "ls" }"#);
        assert_eq!(offers_for(&plain), OFFERS.to_vec());
        let held = request(
            r#"{ "id": "a", "what": "?", "cmd": "ls", "offers": ["allow_once", "allow_always", "deny", "deny_always"],
                 "scopes": { "allow_always": [], "deny_always": ["exact"] } }"#,
        );
        assert_eq!(
            offers_for(&held),
            vec![Decision::AllowOnce, Decision::Deny, Decision::DenyAlways]
        );
    }

    #[test]
    fn the_scopes_go_narrowest_first_as_far_as_the_request_carries_them() {
        let staging = request(
            r#"{ "id": "a", "what": "?", "cmd": "pnpm replay x", "prefix": "pnpm replay", "kind": "staging" }"#,
        );
        assert_eq!(
            scopes_for(&staging, Decision::AllowAlways),
            vec![
                PermissionScope::Exact,
                PermissionScope::Prefix,
                PermissionScope::Kind
            ]
        );
        let only = request(
            r#"{ "id": "a", "what": "?", "cmd": "x", "prefix": "p", "scopes": { "allow_always": ["prefix"] } }"#,
        );
        assert_eq!(
            scopes_for(&only, Decision::AllowAlways),
            vec![PermissionScope::Prefix]
        );
    }

    #[test]
    fn a_yes_beats_then_lifts_and_a_no_steps_aside() {
        assert_eq!(phase_at(false, Duration::ZERO), Some(Phase::Beat));
        assert_eq!(phase_at(false, BEAT), Some(Phase::Out));
        assert_eq!(phase_at(false, BEAT + OUT), None);
        assert_eq!(phase_at(true, Duration::ZERO), Some(Phase::OutNo));
        assert_eq!(phase_at(true, OUT), None);
        assert!(refuses(Decision::DenyAlways) && !refuses(Decision::AllowAlways));
    }

    #[test]
    fn what_was_allowed_is_said_in_its_hosts_words_where_it_gives_them() {
        let allowed = || {
            let props = serde_json::from_str(
                r#"{ "project": "Kestrel", "items": [{ "id": "a", "cmd": "ls", "by": "rule" }] }"#,
            )
            .unwrap();
            Allowed::new("allowed", props)
        };
        let t = words().kit.thread.permission;
        assert_eq!(
            allowed().line(),
            (
                t.allowed_count(1.).into(),
                t.allowed_who(1., 0., "Kestrel").into()
            )
        );
        assert_eq!(
            allowed().says("Allowed 1 request", "by us").line(),
            ("Allowed 1 request".into(), "by us".into())
        );
    }

    #[test]
    fn an_answer_goes_out_as_the_web_writes_it() {
        let once = PermissionAnswer::once("ls".into());
        assert_eq!(
            serde_json::to_string(&once).unwrap(),
            r#"{"decision":"allow_once","cmd":"ls"}"#
        );
        let through: IrreversibleThrough =
            serde_json::from_str(r#"{ "command": "git push --force" }"#).unwrap();
        assert!(matches!(through, IrreversibleThrough::Command { .. }));
    }

    /// The web's cases, pressed and typed as a person does, in GPUI's test window.
    mod window {
        use std::cell::{Cell, RefCell};

        use althar_kit::primitives::Layer;
        use gpui_kit::{Styled as _, TestAppContext, VisualTestContext, px};

        use super::*;
        use crate::harness::{
            after, all, app, content, find, frame, held_key, key, open, press, type_words,
            with_role,
        };

        const CMD: &str = "pnpm replay --env staging --from 2026-09-25 refunds";
        const KIND: &str = "anything that reaches staging";
        const PROJECT: &str = "Kestrel";
        const EVERY: &str = r#""offers": ["allow_once", "allow_always", "deny", "deny_always"]"#;

        type Log = Rc<RefCell<Vec<PermissionAnswer>>>;
        type Each = Rc<RefCell<Vec<(SharedString, PermissionAnswer)>>>;

        fn t() -> PermissionText {
            words().kit.thread.permission
        }

        /// The fixture's request (`STAGING`), which reaches staging, with `more` of its own.
        fn staging(more: &str) -> PermissionRequest {
            let mut request: PermissionRequest =
                serde_json::from_str(&format!("{{ {more} }}")).unwrap();
            request.id = "replay-staging".into();
            request.step = Some("Verify on staging".into());
            request.what = "Run a command that reaches staging".into();
            request.cmd = CMD.into();
            request.prefix = Some("pnpm replay".into());
            request.why =
                Some("Passed to you by the lead: staging is on Kestrel’s always-ask list.".into());
            request.kind = Some(KIND.into());
            request
        }

        /// The fixture's three requests (`REQUESTS`), from three steps.
        fn requests() -> Vec<PermissionRequest> {
            vec![
                staging(""),
                request(
                    r#"{ "id": "curl-staging", "step": "Verify on staging", "what": "Fetch a page on staging",
                         "cmd": "curl https://staging.kestrel.dev/health", "prefix": "curl https://staging.kestrel.dev",
                         "why": "Staging is on Kestrel’s always-ask list.", "kind": "anything that reaches staging" }"#,
                ),
                request(
                    r#"{ "id": "docs-publish", "step": "Docs", "what": "Publish a preview of the docs",
                         "cmd": "pnpm docs:publish --preview", "why": "Publishing is on Kestrel’s always-ask list." }"#,
                ),
            ]
        }

        /// A permission's props: `request`, in Kestrel, and the rest as the web's JSON says it.
        fn props(request: PermissionRequest, rest: &str) -> PermissionProps {
            let mut props: PermissionProps = serde_json::from_str(rest).unwrap();
            props.request = request;
            props.project = PROJECT.into();
            props
        }

        const FOCUSED: &str = r#"{ "focusOnMount": true }"#;

        fn answer(json: &str) -> PermissionAnswer {
            serde_json::from_str(json).unwrap()
        }

        fn once() -> PermissionAnswer {
            PermissionAnswer::once(CMD.into())
        }

        /// The permission of `props` 700 px wide, shown, and the frame after it; its answers are written in
        /// `answers`, and what Undo takes back in `undone`, where it is given one.
        fn asked<'a>(
            app: &'a mut TestAppContext,
            props: PermissionProps,
            answers: &Log,
            undone: Option<&Log>,
        ) -> &'a mut VisualTestContext {
            let (answers, undone) = (answers.clone(), undone.cloned());
            let cx = open(app, move |_, _| {
                let answers = answers.clone();
                let mut permission = Permission::new("permission", props.clone())
                    .on_answer(move |answer, _, _| answers.borrow_mut().push(answer.clone()));
                if let Some(undone) = undone.clone() {
                    permission = permission
                        .on_undo(move |answer, _, _| undone.borrow_mut().push(answer.clone()));
                }
                div().w(px(700.)).child(permission).into_any_element()
            });
            frame(cx);
            cx
        }

        /// A stack of `items` 700 px wide, each answer written in `answers` with its request's id, and what Undo
        /// takes back in `undone`, where it is given one.
        fn stacked<'a>(
            app: &'a mut TestAppContext,
            items: Vec<PermissionRequest>,
            answers: &Each,
            undone: Option<&Each>,
        ) -> &'a mut VisualTestContext {
            let (answers, undone) = (answers.clone(), undone.cloned());
            let cx = open(app, move |_, _| {
                let answers = answers.clone();
                let mut stack = Permissions::new("permissions", items.clone(), PROJECT).on_answer(
                    move |request, answer, _, _| {
                        answers
                            .borrow_mut()
                            .push((request.id.clone(), answer.clone()))
                    },
                );
                if let Some(undone) = undone.clone() {
                    stack = stack.on_undo(move |request, answer, _, _| {
                        undone
                            .borrow_mut()
                            .push((request.id.clone(), answer.clone()))
                    });
                }
                div().w(px(700.)).child(stack).into_any_element()
            });
            frame(cx);
            cx
        }

        /// Past the yes beat and the fold.
        fn settle(cx: &mut VisualTestContext) {
            after(Duration::from_secs(1), cx);
            frame(cx);
        }

        /// A press on the card's button, named with its key as a screen reader says it.
        fn submit(verb: &str, cx: &mut VisualTestContext) {
            press(Role::Button, &format!("{verb} ↵"), cx);
        }

        fn radio(decision: Decision) -> &'static str {
            option_words(&t(), decision, false)
        }

        fn checked(decision: Decision, cx: &mut VisualTestContext) -> bool {
            find(Role::RadioButton, radio(decision), cx)
                .is_some_and(|radio| radio.node.toggled() == Some(accesskit::Toggled::True))
        }

        fn form(cx: &mut VisualTestContext) -> bool {
            with_role(Role::Form, cx).iter().any(|form| {
                form.node
                    .label()
                    .is_some_and(|name| name.starts_with(t().kicker))
            })
        }

        /// A digit picks the answer at its place, and Enter gives it, folding the card to what was said.
        #[test]
        fn answers_with_the_number_keys_and_enter() {
            let answers = Log::default();
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), FOCUSED), &answers, None);
            key("2", cx);
            key("enter", cx);
            settle(cx);
            assert_eq!(
                *answers.borrow(),
                [answer(&format!(
                    r#"{{ "decision": "allow_always", "cmd": "{CMD}", "scope": "exact" }}"#
                ))]
            );
            assert!(content(cx).contains(t().decided.allow_always));
        }

        /// Enter repeating as it is held gives no answer; pressed afresh, one.
        #[test]
        fn ignores_enter_held_down_only_a_fresh_press_answers() {
            let answers = Log::default();
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), FOCUSED), &answers, None);
            held_key("enter", cx);
            assert!(answers.borrow().is_empty());
            key("enter", cx);
            assert_eq!(answers.borrow().len(), 1);
        }

        /// Enter on a choice gives it, as the button says; with Shift it gives nothing.
        #[test]
        fn answers_with_enter_on_a_choice_as_the_button_says() {
            let answers = Log::default();
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), FOCUSED), &answers, None);
            key("shift-enter", cx);
            assert!(answers.borrow().is_empty());
            key("enter", cx);
            assert_eq!(*answers.borrow(), [once()]);
        }

        /// A window with something else that takes focus, and the permission of `props` once `shown` names it: what
        /// else takes focus is the second of what it gives back.
        fn beside<'a>(
            app: &'a mut TestAppContext,
            props: PermissionProps,
            shown: &Rc<Cell<Option<&'static str>>>,
        ) -> (&'a mut VisualTestContext, FocusHandle) {
            let elsewhere = Rc::new(RefCell::new(None));
            let (shown, kept) = (shown.clone(), elsewhere.clone());
            let cx = open(app, move |window, cx| {
                let focus = focus_handle(&"elsewhere".into(), window, cx);
                *kept.borrow_mut() = Some(focus.clone());
                div()
                    .w(px(700.))
                    .child(div().id("elsewhere").track_focus(&focus))
                    .children(shown.get().map(|id| Permission::new(id, props.clone())))
                    .into_any_element()
            });
            let elsewhere = elsewhere.borrow().clone().unwrap();
            (cx, elsewhere)
        }

        /// Told `idle`, it takes no focus while something is open over the page, though nothing has focus.
        #[test]
        fn does_not_take_focus_on_idle_while_a_dialog_is_open() {
            let shown = Rc::new(Cell::new(None));
            let mut app = app();
            let (cx, _) = beside(
                &mut app,
                props(staging(""), r#"{ "focusOnMount": "idle" }"#),
                &shown,
            );
            let _dialog =
                cx.update(|window, cx| Layer::open(None, Rc::new(|_, _, _| false), window, cx));
            shown.set(Some("permission"));
            frame(cx);
            assert!(checked(Decision::AllowOnce, cx));
            assert!(cx.update(|window, cx| window.focused(cx).is_none()));
        }

        /// Told `idle`, it leaves focus with what has it, and takes it where nothing has.
        #[test]
        fn takes_focus_only_while_idle_when_told_so_never_from_a_field_being_typed_in() {
            let shown = Rc::new(Cell::new(None));
            let mut app = app();
            let (cx, field) = beside(
                &mut app,
                props(staging(""), r#"{ "focusOnMount": "idle" }"#),
                &shown,
            );
            cx.update(|window, cx| field.focus(window, cx));
            shown.set(Some("permission"));
            frame(cx);
            assert!(checked(Decision::AllowOnce, cx));
            assert!(cx.update(|window, _| field.is_focused(window)));
            shown.set(None);
            frame(cx);
            cx.update(|window, cx| window.blur(cx));
            shown.set(Some("permission-again"));
            frame(cx);
            assert!(cx.update(|window, cx| window.focused(cx).is_some_and(|focus| focus != field)));
        }

        /// A digit past the answers picks none, and a digit typed into the note stays there.
        #[test]
        fn ignores_keys_that_pick_nothing_and_keys_typed_into_the_note() {
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), FOCUSED), &Log::default(), None);
            key("9", cx);
            assert!(checked(Decision::AllowOnce, cx));
            key("3", cx);
            assert!(checked(Decision::Deny, cx));
            key("1", cx);
            assert!(checked(Decision::Deny, cx));
        }

        /// Told to, it shows with focus on the answer picked: Enter answers with it.
        #[test]
        fn takes_focus_as_it_shows_when_told_on_the_answer_picked_so_enter_answers_at_once() {
            let answers = Log::default();
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), FOCUSED), &answers, None);
            assert!(cx.update(|window, cx| window.focused(cx).is_some()));
            assert!(checked(Decision::AllowOnce, cx));
            key("enter", cx);
            assert_eq!(*answers.borrow(), [once()]);
        }

        /// Not told to, it takes no focus.
        #[test]
        fn leaves_focus_where_it_is_unless_told() {
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), "{}"), &Log::default(), None);
            assert!(cx.update(|window, cx| window.focused(cx).is_none()));
        }

        /// A no goes with what to do instead, shows it, and Undo gives it back and asks again.
        #[test]
        fn denies_with_a_note_and_undo_brings_the_card_back() {
            let (answers, undone) = (Log::default(), Log::default());
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), "{}"), &answers, Some(&undone));
            press(Role::RadioButton, radio(Decision::Deny), cx);
            // the note has focus: what is typed goes to it
            type_words("Use the snapshot", cx);
            submit(t().deny, cx);
            settle(cx);
            let denied = answer(&format!(
                r#"{{ "decision": "deny", "cmd": "{CMD}", "note": "Use the snapshot" }}"#
            ));
            assert_eq!(*answers.borrow(), std::slice::from_ref(&denied));
            assert!(content(cx).contains("Use the snapshot"));
            press(Role::Button, t().undo, cx);
            assert_eq!(*undone.borrow(), [denied]);
            assert!(form(cx));
        }

        /// A no that didn't go through asks again with the words that went with it, which send as they are.
        #[test]
        fn a_note_that_did_not_go_through_is_there_again() {
            let answers = Log::default();
            let mut app = app();
            let again = PermissionRequest {
                unsent: Some("Use the snapshot".into()),
                ..staging("")
            };
            let cx = asked(&mut app, props(again, "{}"), &answers, None);
            submit(t().deny, cx);
            settle(cx);
            let denied = answer(&format!(
                r#"{{ "decision": "deny", "cmd": "{CMD}", "note": "Use the snapshot" }}"#
            ));
            assert_eq!(*answers.borrow(), [denied]);
        }

        /// An answer nobody can take back has no Undo.
        #[test]
        fn has_no_undo_when_the_consumer_cannot_take_an_answer_back() {
            let mut app = app();
            let given =
                format!(r#"{{ "defaultAnswer": {{ "decision": "allow_once", "cmd": "{CMD}" }} }}"#);
            let cx = asked(&mut app, props(staging(""), &given), &Log::default(), None);
            assert!(content(cx).contains(t().decided.allow_once));
            assert!(all(Role::Button, t().undo, cx).is_empty());
        }

        /// An always chooses among its scopes only where the request carries more than the command itself.
        #[test]
        fn offers_a_prefix_only_when_the_request_carries_one() {
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), "{}"), &Log::default(), None);
            press(Role::RadioButton, radio(Decision::AllowAlways), cx);
            assert!(!with_role(Role::ComboBox, cx).is_empty());
            let plain = PermissionRequest {
                prefix: None,
                kind: None,
                ..staging("")
            };
            let cx = asked(&mut app, props(plain, "{}"), &Log::default(), None);
            press(Role::RadioButton, radio(Decision::AllowAlways), cx);
            assert!(with_role(Role::ComboBox, cx).is_empty());
        }

        /// A no with nothing said instead shows the command it refused.
        #[test]
        fn shows_a_denial_without_a_note_as_its_command() {
            let mut app = app();
            let given = format!(
                r#"{{ "defaultAnswer": {{ "decision": "deny", "cmd": "{CMD}", "note": "" }} }}"#
            );
            let cx = asked(&mut app, props(staging(""), &given), &Log::default(), None);
            assert!(content(cx).contains(CMD));
        }

        /// An always says how far it reaches: the kind, the command, or what it starts with.
        #[test]
        fn says_each_scope_of_an_always() {
            let said = |request: PermissionRequest, scope: &str| {
                let mut app = app();
                let given = format!(
                    r#"{{ "defaultAnswer": {{ "decision": "allow_always", "cmd": "{CMD}", "scope": "{scope}" }} }}"#
                );
                let cx = asked(&mut app, props(request, &given), &Log::default(), None);
                content(cx)
            };
            let unkind = PermissionRequest {
                kind: None,
                ..staging("")
            };
            let starting: String = t()
                .prefix_said("pnpm replay".to_owned())
                .into_iter()
                .map(|part| match part {
                    Part::Words(words) => words.into_owned(),
                    Part::Item(prefix) => prefix,
                })
                .collect();
            assert!(said(staging(""), "kind").contains(KIND));
            assert!(said(unkind, "kind").contains(t().exact));
            assert!(said(staging(""), "exact").contains(t().exact));
            let prefix = said(staging(""), "prefix");
            assert!(prefix.contains(&starting), "{prefix}");
        }

        /// Only the agent's answers are offered, by their places, and a never goes out with how far it reaches.
        #[test]
        fn offers_what_the_agent_offers_and_a_never_answers_with_its_scope() {
            let answers = Log::default();
            let mut app = app();
            let request = staging(r#""offers": ["allow_once", "deny_always"]"#);
            let cx = asked(&mut app, props(request, FOCUSED), &answers, None);
            assert!(find(Role::RadioButton, radio(Decision::AllowAlways), cx).is_none());
            key("2", cx);
            submit(t().deny, cx);
            settle(cx);
            assert_eq!(
                *answers.borrow(),
                [answer(&format!(
                    r#"{{ "decision": "deny_always", "cmd": "{CMD}", "scope": "exact" }}"#
                ))]
            );
        }

        /// While it folds, another Enter and another pick change nothing: it was answered once.
        #[test]
        fn answers_once_even_when_enter_is_pressed_again_while_it_folds() {
            let answers = Log::default();
            let mut app = app();
            let cx = asked(&mut app, props(staging(""), FOCUSED), &answers, None);
            // each key without the wait `key` gives the card to fold in
            for pressed in ["enter", "enter", "2"] {
                cx.simulate_keystrokes(pressed);
                frame(cx);
            }
            settle(cx);
            assert_eq!(*answers.borrow(), [once()]);
        }

        /// A never offers the kind alone, and keeps it, whatever scope an always was to start on.
        #[test]
        fn offers_an_always_only_by_the_scopes_that_would_hold_and_each_answer_keeps_one_it_offers()
        {
            let answers = Log::default();
            let mut app = app();
            let request = staging(&format!(
                r#"{EVERY}, "scopes": {{ "allow_always": ["exact", "prefix"], "deny_always": ["kind"] }}"#
            ));
            let given = r#"{ "defaultScope": "prefix" }"#;
            let cx = asked(&mut app, props(request, given), &answers, None);
            // The kind is offered for never alone, and the prefix picked for always isn't one never can keep.
            press(Role::RadioButton, radio(Decision::DenyAlways), cx);
            assert!(content(cx).contains(KIND));
            submit(t().deny, cx);
            settle(cx);
            assert_eq!(
                *answers.borrow(),
                [answer(&format!(
                    r#"{{ "decision": "deny_always", "cmd": "{CMD}", "scope": "kind" }}"#
                ))]
            );
        }

        /// An always that offers the prefix it starts on answers with it.
        #[test]
        fn keeps_the_prefix_picked_where_that_answer_offers_it() {
            let answers = Log::default();
            let mut app = app();
            let given = r#"{ "defaultScope": "prefix" }"#;
            let cx = asked(&mut app, props(staging(EVERY), given), &answers, None);
            press(Role::RadioButton, radio(Decision::AllowAlways), cx);
            submit(t().allow, cx);
            settle(cx);
            assert_eq!(
                *answers.borrow(),
                [answer(&format!(
                    r#"{{ "decision": "allow_always", "cmd": "{CMD}", "scope": "prefix" }}"#
                ))]
            );
        }

        /// An always that could keep nothing isn't offered, even to start on: the first answer is picked.
        #[test]
        fn leaves_out_an_always_with_no_scope_to_keep_and_starts_on_the_first_answer_offered_instead()
         {
            let mut app = app();
            let request = staging(&format!(r#"{EVERY}, "scopes": {{ "allow_always": [] }}"#));
            let given = r#"{ "defaultDecision": "allow_always" }"#;
            let cx = asked(&mut app, props(request, given), &Log::default(), None);
            assert!(find(Role::RadioButton, radio(Decision::AllowAlways), cx).is_none());
            assert!(checked(Decision::AllowOnce, cx));
        }

        /// One scope to keep is said, not chosen; the command alone goes unsaid, with the project it is kept in.
        #[test]
        fn says_the_one_scope_it_would_keep_and_nothing_where_that_is_this_command_alone() {
            let mut app = app();
            let request = staging(r#""scopes": { "allow_always": ["kind"] }"#);
            let cx = asked(&mut app, props(request, "{}"), &Log::default(), None);
            assert!(content(cx).contains(KIND));
            assert!(with_role(Role::ComboBox, cx).is_empty());
            let request = staging(r#""scopes": { "allow_always": ["exact"] }"#);
            let cx = asked(&mut app, props(request, "{}"), &Log::default(), None);
            assert!(!content(cx).contains(&t().in_project(PROJECT)));
        }

        /// A stack of one has no place among others, folds to what was said, and Undo gives the answer back.
        #[test]
        fn folds_a_stack_of_one_as_one_card_with_undo() {
            let undone = Each::default();
            let mut app = app();
            let cx = stacked(&mut app, vec![staging("")], &Each::default(), Some(&undone));
            assert!(!content(cx).contains(&t().position(1., 1.)));
            submit(t().allow, cx);
            settle(cx);
            assert!(content(cx).contains(t().decided.allow_once));
            press(Role::Button, t().undo, cx);
            assert_eq!(*undone.borrow(), [("replay-staging".into(), once())]);
            assert!(form(cx));
        }

        /// Each card after one answered takes focus on its answer, so Enter alone goes through the stack.
        #[test]
        fn goes_through_a_stack_with_enter_alone_each_card_after_one_answered_takes_focus() {
            let answers = Each::default();
            let mut app = app();
            let cx = {
                let answers = answers.clone();
                open(&mut app, move |_, _| {
                    let answers = answers.clone();
                    let stack = Permissions::new("permissions", requests(), PROJECT)
                        .focus_on_mount(FocusOnMount::Always(true))
                        .on_answer(move |request, answer, _, _| {
                            answers
                                .borrow_mut()
                                .push((request.id.clone(), answer.clone()))
                        });
                    div().w(px(700.)).child(stack).into_any_element()
                })
            };
            frame(cx);
            let requests = requests();
            for (i, request) in requests.iter().enumerate() {
                assert!(content(cx).contains(&t().position((i + 1) as f64, requests.len() as f64)));
                assert!(cx.update(|window, cx| window.focused(cx).is_some()));
                key("enter", cx);
                let (id, answer) = answers.borrow().last().cloned().unwrap();
                assert_eq!((id, answer.cmd), (request.id.clone(), request.cmd.clone()));
                assert_eq!(answers.borrow().len(), i + 1);
                settle(cx);
            }
            assert_eq!(answers.borrow().len(), requests.len());
        }

        /// Allow all leaves the card in front for its beat, then folds to how many were allowed.
        #[test]
        fn beats_the_card_in_front_once_for_allow_all_then_folds() {
            let mut app = app();
            let cx = stacked(&mut app, requests(), &Each::default(), None);
            let all = cx.update(|_, _| t().allow_all(3.));
            let button = crate::harness::node(Role::Button, &all, cx);
            cx.simulate_click(button.bounds.center(), gpui_kit::Modifiers::none());
            frame(cx);
            // The front card stays for its beat.
            assert!(form(cx));
            settle(cx);
            assert!(content(cx).contains(&t().stack_done(3., 0.)));
        }

        /// The cards behind fade out together as all are allowed.
        #[test]
        fn fades_both_cards_behind_as_all_are_allowed() {
            let mut app = app();
            let cx = stacked(&mut app, requests(), &Each::default(), None);
            let behind = |cx: &mut gpui_kit::VisualTestContext| -> Vec<(&'static str, f32)> {
                (cx.update(|window, _| althar_kit::observe::parts(window))
                    .iter())
                .filter(|part| part.name.starts_with("peek"))
                .map(|part| (part.name, part.opacity))
                .collect()
            };
            assert_eq!(behind(cx), [("peek", 1.), ("peek", 0.7)]);
            let all = cx.update(|_, _| t().allow_all(3.));
            press(Role::Button, &all, cx);
            after(Duration::from_millis(90), cx);
            let going = behind(cx);
            assert_eq!(going.len(), 2);
            assert!(going.iter().all(|(_, at)| *at < 0.2), "{going:?}");
        }

        /// Each answer brings the next card, Allow all answers what is left, and Undo starts the stack again.
        #[test]
        fn goes_through_the_stack_and_allow_all_answers_the_rest() {
            let (answers, undone) = (Each::default(), Each::default());
            let mut app = app();
            let cx = stacked(&mut app, requests(), &answers, Some(&undone));
            assert!(content(cx).contains(&t().position(1., 3.)));
            press(Role::RadioButton, radio(Decision::Deny), cx);
            submit(t().deny, cx);
            settle(cx);
            assert!(content(cx).contains(&t().position(2., 3.)));
            press(Role::Button, &t().allow_all(2.), cx);
            settle(cx);
            assert_eq!(answers.borrow().len(), 3);
            assert!(content(cx).contains(&t().stack_done(2., 1.)));
            press(Role::Button, t().undo, cx);
            assert!(content(cx).contains(&t().position(1., 3.)));
        }

        /// One whose answer didn't go through waits again behind the card in front, whose note stays.
        #[test]
        fn has_one_that_didnt_go_through_wait_again_behind_the_card_in_front() {
            let answers = Each::default();
            let refused = Rc::new(std::cell::Cell::new(0));
            let mut app = app();
            let cx = {
                let (answers, refused) = (answers.clone(), refused.clone());
                open(&mut app, move |_, _| {
                    let answers = answers.clone();
                    let mut two = requests();
                    two.truncate(2);
                    if refused.get() > 0 {
                        two[0].refused = refused.get();
                        two[0].unsent = Some("Not there".into());
                    }
                    let stack = Permissions::new("permissions", two, PROJECT).on_answer(
                        move |request, answer, _, _| {
                            answers
                                .borrow_mut()
                                .push((request.id.clone(), answer.clone()))
                        },
                    );
                    div().w(px(700.)).child(stack).into_any_element()
                })
            };
            let denies = |words: &str, cx: &mut VisualTestContext| {
                press(Role::RadioButton, radio(Decision::Deny), cx);
                frame(cx);
                cx.simulate_input(words);
                frame(cx);
            };
            denies("Not there", cx);
            submit(t().deny, cx);
            settle(cx);
            denies("Use the ", cx);
            refused.set(1);
            cx.update(|window, _| window.refresh());
            frame(cx);
            // Still in it: typing goes on.
            cx.simulate_input("snapshot");
            submit(t().deny, cx);
            settle(cx);
            // Then the first again, with what was written with it.
            submit(t().deny, cx);
            settle(cx);
            let ids: Vec<SharedString> = requests().into_iter().map(|it| it.id).collect();
            let given: Vec<_> = (answers.borrow().iter())
                .map(|(id, answer)| (id.clone(), answer.note.clone().unwrap_or_default()))
                .collect();
            let said = |id: &SharedString, note: &str| (id.clone(), note.to_owned().into());
            assert_eq!(
                given,
                [
                    said(&ids[0], "Not there"),
                    said(&ids[1], "Use the snapshot"),
                    said(&ids[0], "Not there"),
                ]
            );
        }

        /// With nothing denied, the stack's line counts what was allowed alone.
        #[test]
        fn says_only_what_was_allowed_when_nothing_was_denied() {
            let mut app = app();
            let mut two = requests();
            two.truncate(2);
            let cx = stacked(&mut app, two, &Each::default(), None);
            press(Role::Button, &t().allow_all(2.), cx);
            settle(cx);
            assert!(content(cx).contains(&t().stack_done(2., 0.)));
        }
    }
}
