//! A command with a rule of its own, being added (the renderer's `CommandComposer.tsx`): how it starts (or the whole line),
//! and what happens when an agent runs it, three choices to see side by side. Under them, as it's typed, what the rule
//! will do and how it sits with the rules already there: one it changes, one that wins over it (Never before Ask me before
//! Go ahead), or that it's there already. A rule that would change nothing can't be added. It adds on Enter; Escape leaves
//! it.

use std::cell::Cell;
use std::rc::Rc;

use althar_contract::{CommandRule, CommandRuleDecision, ProjectRulesView};
use althar_kit::aria::{Aria, AriaExt as _, Live};
use althar_kit::control::{Pointer, focus_handle};
use althar_kit::css::{El, Module, el};
use althar_kit::forced::{self, Kind};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::observe::Observe as _;
use althar_kit::primitives::roving::{Orientation, Roving};
use althar_kit::primitives::{
    Button, ButtonVariant, Field, Form, Provide, Segmented, SegmentedOption,
};
use althar_words::{Part, words};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, KeyUpEvent,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, accesskit, div,
};

use super::lists::{Added, is_exact, pattern_of, with_command};

static STYLES: Module = Module::new("renderer/features/rules/CommandComposer.module.css");

/// What the person adds: the words as typed, how they match, and where the rule puts them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandAdded {
    pub decision: CommandRuleDecision,
    pub typed: String,
    pub exact: bool,
}

type OnAdd = Rc<dyn Fn(CommandAdded, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

const CHOICES: [(CommandRuleDecision, IconName); 3] = [
    (CommandRuleDecision::Ask, IconName::Hand),
    (CommandRuleDecision::Allow, IconName::Check),
    (CommandRuleDecision::Never, IconName::Stop),
];

/// Which wins where two rules catch a command: Never, then Ask me, then Go ahead.
fn rank(decision: CommandRuleDecision) -> u8 {
    match decision {
        CommandRuleDecision::Never => 3,
        CommandRuleDecision::Ask => 2,
        CommandRuleDecision::Allow => 1,
    }
}

fn name_of(decision: CommandRuleDecision) -> &'static str {
    let name = &words().app.settings.command_composer.name;
    match decision {
        CommandRuleDecision::Never => name.never,
        CommandRuleDecision::Ask => name.ask,
        CommandRuleDecision::Allow => name.allow,
    }
}

/// A line of several commands, joined or piped, or one run inside another: a rule by how a command starts reads each
/// alone.
fn joined(pattern: &str) -> bool {
    pattern.contains([';', '|', '&', '\n', '`']) || pattern.contains("$(")
}

/// The strongest of the broader rules there that also catch it.
pub fn broader_of<'a>(rules: &'a [CommandRule], pattern: &str) -> Option<&'a CommandRule> {
    let mut strongest: Option<&CommandRule> = None;
    for rule in rules {
        let catches = !is_exact(rule)
            && rule.pattern != pattern
            && format!("{pattern} ").starts_with(&format!("{} ", rule.pattern));
        if catches && strongest.is_none_or(|one| rank(rule.decision) > rank(one.decision)) {
            strongest = Some(rule);
        }
    }
    strongest
}

/// A sentence with the command in it, as code.
fn said(parts: Vec<Part<SharedString>>) -> El {
    parts
        .into_iter()
        .fold(El::new().tag("span"), |line, part| match part {
            Part::Words(words) => line.text(words.into_owned()),
            Part::Item(command) => line.child(el(&STYLES, "inline").tag("code").text(command)),
        })
}

/// What the rule being added comes to, said under it.
fn says(rules: &ProjectRulesView, one: &CommandAdded, added: &Added) -> Vec<El> {
    let t = &words().app.settings.command_composer;
    let pattern = pattern_of(&one.typed, one.exact);
    if pattern.is_empty() {
        return Vec::new();
    }
    let command = SharedString::from(pattern.clone());
    match added {
        Added::Problem(problem) => {
            return vec![
                El::new()
                    .tag("span")
                    .attr("data-tone", "problem")
                    .text(problem.clone()),
            ];
        }
        Added::There => {
            return vec![said(t.already(command, name_of(one.decision))).attr("data-tone", "warn")];
        }
        Added::Commands(_) => {}
    }
    let doing = &t.doing;
    let mut lines = vec![said(match (one.decision, one.exact) {
        (CommandRuleDecision::Ask, true) => doing.ask.exact(command),
        (CommandRuleDecision::Ask, false) => doing.ask.prefix(command),
        (CommandRuleDecision::Allow, true) => doing.allow.exact(command),
        (CommandRuleDecision::Allow, false) => doing.allow.prefix(command),
        (CommandRuleDecision::Never, true) => doing.never.exact(command),
        (CommandRuleDecision::Never, false) => doing.never.prefix(command),
    })];
    let changes = rules.commands.iter().find(|rule| {
        rule.pattern == pattern && is_exact(rule) == one.exact && rule.decision != one.decision
    });
    if let Some(changes) = changes {
        lines.push(
            El::new()
                .tag("span")
                .text(t.changes(name_of(changes.decision))),
        );
    }
    // A broader rule beside it, said as a hint and never a refusal: the runtime reads a rule by how a command starts one
    // command of a line at a time, so where the line joins several, the broader rule decides only its first and says
    // nothing.
    if !joined(&pattern)
        && let Some(strongest) = broader_of(&rules.commands, &pattern)
    {
        let command = SharedString::from(strongest.pattern.clone());
        let name = name_of(strongest.decision);
        lines.push(match rank(strongest.decision).cmp(&rank(one.decision)) {
            std::cmp::Ordering::Greater => {
                said(t.loses_to(command, name)).attr("data-tone", "warn")
            }
            std::cmp::Ordering::Equal => said(t.same_as(command, name)).attr("data-tone", "warn"),
            std::cmp::Ordering::Less => said(t.wins_over(command, name)),
        });
    }
    lines
}

/// The composer, over the rules it adds to.
#[derive(IntoElement)]
pub struct CommandComposer {
    rules: Rc<ProjectRulesView>,
    starts: Option<CommandAdded>,
    on_add: OnAdd,
    on_cancel: Then,
}

impl CommandComposer {
    pub fn new(
        rules: Rc<ProjectRulesView>,
        on_add: impl Fn(CommandAdded, &mut Window, &mut App) + 'static,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CommandComposer {
        CommandComposer {
            rules,
            starts: None,
            on_add: Rc::new(on_add),
            on_cancel: Rc::new(on_cancel),
        }
    }

    /// Opens on one written before, which wasn't kept.
    pub fn starts(mut self, starts: Option<CommandAdded>) -> CommandComposer {
        self.starts = starts;
        self
    }
}

/// What is being composed, and whether its field is still to take the focus.
struct Draft {
    one: CommandAdded,
    focus: Rc<Cell<bool>>,
}

impl RenderOnce for CommandComposer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().app.settings.command_composer;
        let draft = window.use_keyed_state("command-composer", cx, |_, _| Draft {
            one: self.starts.clone().unwrap_or(CommandAdded {
                decision: CommandRuleDecision::Ask,
                typed: String::new(),
                exact: false,
            }),
            focus: Rc::new(Cell::new(true)),
        });
        let (one, focus) = {
            let draft = draft.read(cx);
            (draft.one.clone(), draft.focus.clone())
        };
        let added = with_command(&self.rules, one.decision, &one.typed, one.exact);
        let ready =
            !pattern_of(&one.typed, one.exact).is_empty() && matches!(added, Added::Commands(_));
        let changes = |change: fn(&mut CommandAdded, SharedString)| {
            let draft = draft.clone();
            move |value: SharedString, _: &mut Window, cx: &mut App| {
                draft.update(cx, |draft, cx| {
                    change(&mut draft.one, value);
                    cx.notify();
                });
            }
        };
        let add: Then = {
            let (on_add, one) = (self.on_add.clone(), one.clone());
            Rc::new(move |window, cx| {
                if ready {
                    on_add(one.clone(), window, cx);
                }
            })
        };
        let typed = changes(|one, value| one.typed = value.to_string());
        let field = Field::new("command-typed")
            .spell_check(false)
            .placeholder(t.placeholder)
            .default_value(one.typed.clone())
            .aria_label(t.field)
            .invalid(matches!(added, Added::Problem(_)))
            .focus_when(focus)
            .on_change(move |value, window, cx| typed(value.clone(), window, cx));
        let matches = Segmented::new(
            "command-matches",
            vec![
                SegmentedOption::new("prefix", t.prefix),
                SegmentedOption::new("exact", t.exact),
            ],
            Some(if one.exact { "exact" } else { "prefix" }.into()),
        )
        .label(t.matches)
        .on_change(changes(|one, value| one.exact = value.as_ref() == "exact"));
        let row = |name: &'static str| {
            el(&STYLES, "row").child(el(&STYLES, "rowName").tag("span").text(name))
        };
        let panel = el(&STYLES, "panel")
            .child(
                el(&STYLES, "line")
                    .child(
                        el(&STYLES, "prompt")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .glyph(Icon::new(IconName::Terminal).size(14.)),
                    )
                    .element(Provide::new(
                        Rc::new(Form::new(add.clone())),
                        el(&STYLES, "field").styling(field),
                    )),
            )
            .child(row(t.matches).element(matches))
            .child(row(t.runs).element(outcomes(
                one.decision,
                {
                    let draft = draft.clone();
                    Rc::new(move |at: usize, _: &mut Window, cx: &mut App| {
                        draft.update(cx, |draft, cx| {
                            draft.one.decision = CHOICES[at].0;
                            cx.notify();
                        });
                    })
                },
                window,
                cx,
            )));
        // Escape leaves it, from wherever in it the focus is.
        let leave = self.on_cancel.clone();
        let host = div()
            .id("command-composer")
            .role(Role::Form)
            .aria_label(t.add)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    leave(window, cx);
                }
            });
        let cancel = self.on_cancel;
        el(&STYLES, "composer")
            .tag("form")
            .on(host)
            .observed()
            .child(panel)
            .child(
                el(&STYLES, "says")
                    .id("command-says")
                    .finish(|host| {
                        host.aria(Aria {
                            live: Some(Live::Polite),
                            ..Aria::default()
                        })
                        .observe()
                        .into_any_element()
                    })
                    .children(says(&self.rules, &one, &added)),
            )
            .child(
                el(&STYLES, "foot")
                    .element(
                        Button::new("command-add", t.add)
                            .variant(ButtonVariant::Ink)
                            .disabled(!ready)
                            .kbd("↵")
                            .on_click(move |_, window, cx| add(window, cx)),
                    )
                    .element(
                        Button::new("command-cancel", t.cancel)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, window, cx| cancel(window, cx)),
                    ),
            )
    }
}

/// The three outcomes, side by side, as radios: one tab stop, arrows move and choose.
fn outcomes(value: CommandRuleDecision, choose: Choose, window: &mut Window, cx: &mut App) -> El {
    let t = &words().app.settings.command_composer;
    let id_of = |decision: CommandRuleDecision| -> ElementId {
        SharedString::from(format!("command-{decision}")).into()
    };
    let focuses: Vec<FocusHandle> = CHOICES
        .iter()
        .map(|(decision, _)| focus_handle(&id_of(*decision), window, cx))
        .collect();
    let roving = Roving {
        focuses: focuses.clone(),
        enabled: (0..CHOICES.len()).collect(),
        choose,
        orientation: Orientation::Horizontal,
    };
    let mut group = el(&STYLES, "choices")
        .on(div()
            .id("command-outcomes")
            .role(Role::RadioGroup)
            .aria_label(t.runs))
        .observed();
    for (at, (decision, icon)) in CHOICES.into_iter().enumerate() {
        let id = id_of(decision);
        let checked = decision == value;
        let line = match decision {
            CommandRuleDecision::Never => t.line.never,
            CommandRuleDecision::Ask => t.line.ask,
            CommandRuleDecision::Allow => t.line.allow,
        };
        let forced = forced::take(Kind::new("label"));
        let pointer = Pointer::read(&id, &focuses[at], forced, window, cx);
        let (press, keys, space) = (roving.clone(), roving.clone(), roving.clone());
        // The radio itself, for the keyboard and a screen reader; the card is what shows, and presses it.
        let radio = div()
            .id(id.clone())
            .role(Role::RadioButton)
            .aria_label(format!("{} {line}", name_of(decision)))
            .aria_toggled(if checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            })
            .track_focus(&focuses[at].clone().tab_stop(checked))
            .on_key_down(move |event: &KeyDownEvent, window, cx| keys.key(at, event, window, cx))
            .on_key_up(move |event: &KeyUpEvent, window, cx| {
                if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                    (space.choose)(at, window, cx);
                }
            });
        let card: ElementId = (id.clone(), "card").into();
        let part = div().id(card.clone()).on_click({
            let focus = focuses[at].clone();
            move |event, window, cx| {
                if !event.is_keyboard() {
                    window.focus(&focus, cx);
                    (press.choose)(at, window, cx);
                }
            }
        });
        let part = Pointer::track(&id, part, window, cx);
        group = group.child(
            el(&STYLES, "choice")
                .tag("label")
                .attr("data-decision", decision.as_str())
                .when(checked, |choice| choice.attr("data-checked", "true"))
                // `.choice:has(.radio:focus-visible)`.
                .when(pointer.focus_visible, |choice| {
                    choice
                        .style("outline", "2px solid var(--t-1)")
                        .style("outline-offset", "2px")
                })
                .id(card)
                .pointer(Pointer {
                    focus_visible: false,
                    ..pointer
                })
                .on(part)
                .child(
                    el(&STYLES, "radio")
                        .tag("input")
                        .attr("type", "radio")
                        .id(id)
                        .on(radio)
                        .finish(|radio| radio.observe().into_any_element()),
                )
                .child(
                    el(&STYLES, "choiceDisc")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .glyph(Icon::new(icon).size(13.)),
                )
                .child(
                    el(&STYLES, "choiceName")
                        .tag("span")
                        .text(name_of(decision)),
                )
                .child(el(&STYLES, "choiceLine").tag("span").text(line)),
        );
    }
    group
}
