//! `setup/Charter`: a project's rules read as a few sentences, in the order a request meets them, each with its word in
//! the margin. What Althar knows the meaning of is an underlined word, which opens what it can be; a command is code,
//! in its own small box, taken out with its × and added where its sentence ends. The parts are always used together,
//! by the rules screen.
//!
//! One approximation: a command too long for its box (`.code`'s `max-width`) shows whole on hover, and the web finds
//! that out from the laid-out box (`scrollWidth > clientWidth`); here it is judged from the pattern's length, at the
//! mono type's advance ([`CODE_ADVANCE`]), since an `El` cannot be measured after it is laid out.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    fonts::{Family, input_width},
    forced::{self, Forced, Kind},
    foundations::{CommandMatch, Icon, IconName},
    observe::Observe as _,
    primitives::{
        Field, FieldError, Heading, HeadingLevel, IconButton, IconButtonSize, Kbd, Menu,
        MenuRadioGroup, MenuRadioItem, Opener, Opening, Pressable, Select, SelectOption,
        SelectVariant, Tipped as _, Tooltip,
    },
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/Charter/Charter.module.css");

/// The mono type's advance at `.code`'s 15px (`font: 500 15px/1.35 var(--mono)`), by which a command is judged cut
/// short by its box.
const CODE_ADVANCE: f32 = 8.94;
/// `.code`'s `max-width`.
const CODE_MAX: f32 = 330.;

type Press = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// ---- Charter ----

/// A child of the charter: a sentence, made as an element so its neighbours are seen by the module's selectors
/// (`.clause:has(+ .apart)`), or anything else.
enum Part {
    Clause(Box<El>),
    Other(AnyElement),
}

/// The sentences, one under the other, between hairlines.
#[derive(IntoElement)]
pub struct Charter {
    id: ElementId,
    parts: Vec<Part>,
    style: StyleRefinement,
}

impl Charter {
    pub fn new(id: impl Into<ElementId>) -> Charter {
        Charter {
            id: id.into(),
            parts: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// A sentence.
    pub fn clause(mut self, clause: Clause) -> Charter {
        self.parts.push(Part::Clause(Box::new(clause.into_el())));
        self
    }

    /// Anything else.
    pub fn child(mut self, child: impl IntoElement) -> Charter {
        self.parts.push(Part::Other(child.into_any_element()));
        self
    }
}

impl Styled for Charter {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Charter {
    /// The sentences as an element, to be seen by the selectors of what holds them (`.finished li`).
    pub fn into_el(self) -> El {
        let mut charter = el(&STYLES, "charter")
            .tag("ol")
            .on(div().id(self.id).role(Role::List))
            .observed()
            .refine(&self.style);
        for part in self.parts {
            charter = match part {
                Part::Clause(clause) => charter.child(*clause),
                Part::Other(other) => charter.element(other),
            };
        }
        charter
    }
}

impl RenderOnce for Charter {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.into_el()
    }
}

// ---- Clause ----

/// What a story's JSON gives a sentence beside its words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClauseProps {
    /// The word in the margin: Never, Ask me, Go ahead. It names the sentence.
    pub label: SharedString,
    /// The margin word as a heading at this rank (1 to 6).
    pub heading_level: Option<u8>,
    /// What no project can change: smaller and quieter, behind a lock.
    pub fixed: bool,
    /// Why the sentence holds for nothing just now, said under it.
    pub off: Option<SharedString>,
    /// It starts a part of its own, after a gap.
    pub apart: bool,
}

/// A piece of the sentence: words, or something that sits among them.
enum Piece {
    Words(SharedString),
    Inline(AnyElement),
    Span(Box<El>),
}

/// One sentence of the rules, with its word in the margin.
pub struct Clause {
    id: ElementId,
    props: ClauseProps,
    below: Option<AnyElement>,
    pieces: Vec<Piece>,
}

fn level(rank: u8) -> HeadingLevel {
    match rank {
        1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

impl Clause {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Clause {
        Clause {
            id: id.into(),
            props: ClauseProps {
                label: label.into(),
                ..ClauseProps::default()
            },
            below: None,
            pieces: Vec::new(),
        }
    }

    pub fn props(mut self, props: ClauseProps) -> Clause {
        self.props = props;
        self
    }

    pub fn heading_level(mut self, rank: u8) -> Clause {
        self.props.heading_level = Some(rank);
        self
    }

    pub fn fixed(mut self, fixed: bool) -> Clause {
        self.props.fixed = fixed;
        self
    }

    pub fn off(mut self, why: impl Into<SharedString>) -> Clause {
        self.props.off = Some(why.into());
        self
    }

    pub fn apart(mut self, apart: bool) -> Clause {
        self.props.apart = apart;
        self
    }

    /// Under the sentence: how a command being added matches, and the keys.
    pub fn below(mut self, below: impl IntoElement) -> Clause {
        self.below = Some(below.into_any_element());
        self
    }

    /// Words of the sentence.
    pub fn words(mut self, words: impl Into<SharedString>) -> Clause {
        self.pieces.push(Piece::Words(words.into()));
        self
    }

    /// Something among the sentence's words: a word, a command, the +.
    pub fn inline(mut self, part: impl IntoElement) -> Clause {
        self.pieces.push(Piece::Inline(part.into_any_element()));
        self
    }

    /// A part of the sentence's words with things among them, broken into lines with the rest.
    pub fn span(mut self, span: El) -> Clause {
        self.pieces.push(Piece::Span(Box::new(span)));
        self
    }

    /// The sentence as an element, to stand among its neighbours.
    pub fn into_el(self) -> El {
        let ClauseProps {
            label,
            heading_level,
            fixed,
            off,
            apart,
        } = self.props;
        let id = self.id;
        let mut clause = el(&STYLES, "clause")
            .tag("li")
            .on(div()
                .id(id.clone())
                .role(Role::ListItem)
                .aria_label(label.clone()))
            .observed();
        if fixed {
            clause = clause.class(&STYLES, "fixed");
        }
        if off.is_some() {
            clause = clause.class(&STYLES, "off");
        }
        if apart {
            clause = clause.class(&STYLES, "apart");
        }
        clause = match heading_level {
            None => clause.child(el(&STYLES, "label").tag("span").text(label)),
            Some(rank) => clause.child(el(&STYLES, "label").styling(Heading::new(
                (id.clone(), "label"),
                level(rank),
                label,
            ))),
        };
        let mut text = el(&STYLES, "text").tag("p");
        if fixed {
            text = text.child(
                el(&STYLES, "lock")
                    .tag("svg")
                    .styling(Icon::new(IconName::Lock).size(13.)),
            );
        }
        for piece in self.pieces {
            text = match piece {
                Piece::Words(words) => text.text(words),
                Piece::Inline(part) => text.inline(part),
                Piece::Span(span) => text.child(*span),
            };
        }
        clause = clause.child(text);
        if let Some(off) = off {
            clause = clause.child(el(&STYLES, "offNote").tag("p").text(off));
        }
        if let Some(below) = self.below {
            clause = clause.child(el(&STYLES, "below").element(below));
        }
        clause
    }
}

// ---- CharterKey ----

/// The words a consumer says in place of the kit's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharterKeySaid {
    pub label: Option<SharedString>,
    pub word: Option<SharedString>,
    pub word_means: Option<SharedString>,
    pub code: Option<SharedString>,
    pub code_means: Option<SharedString>,
}

/// What a story's JSON gives the key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharterKeyProps {
    pub text: CharterKeySaid,
}

/// How to read the sentences: an underlined word is built in, code is a command.
#[derive(IntoElement)]
pub struct CharterKey {
    props: CharterKeyProps,
    style: StyleRefinement,
}

impl CharterKey {
    pub fn new() -> CharterKey {
        CharterKey {
            props: CharterKeyProps::default(),
            style: StyleRefinement::default(),
        }
    }

    pub fn props(mut self, props: CharterKeyProps) -> CharterKey {
        self.props = props;
        self
    }
}

impl Default for CharterKey {
    fn default() -> CharterKey {
        CharterKey::new()
    }
}

impl Styled for CharterKey {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CharterKey {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let kit = words().kit.setup.charter_key;
        let said = self.props.text;
        let pick = |own: Option<SharedString>, kit: &'static str| own.unwrap_or(kit.into());
        el(&STYLES, "key")
            .tag("dl")
            .refine(&self.style)
            .child(
                el(&STYLES, "keyRow")
                    .child(
                        el(&STYLES, "keyWord")
                            .tag("dt")
                            .text(pick(said.word, kit.word)),
                    )
                    .child(
                        El::new()
                            .tag("dd")
                            .text(pick(said.word_means, kit.word_means)),
                    ),
            )
            .child(
                el(&STYLES, "keyRow")
                    .child(
                        El::new().tag("dt").child(
                            el(&STYLES, "keyCode")
                                .tag("code")
                                .text(pick(said.code, kit.code)),
                        ),
                    )
                    .child(
                        El::new()
                            .tag("dd")
                            .text(pick(said.code_means, kit.code_means)),
                    ),
            )
    }
}

// ---- RuleWord ----

/// A built-in setting as the sentence has it: an underlined word that opens what it can be.
#[derive(IntoElement)]
pub struct RuleWord {
    id: ElementId,
    words: SharedString,
    mono: bool,
    on_click: Option<Press>,
    forced: Forced,
    opening: Option<Opening>,
    style: StyleRefinement,
}

impl RuleWord {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> RuleWord {
        RuleWord {
            id: id.into(),
            words: words.into(),
            mono: false,
            on_click: None,
            forced: forced::take(Kind::new("button")),
            opening: None,
            style: StyleRefinement::default(),
        }
    }

    /// A name as it is spelt, in the code's type: a branch, a title.
    pub fn mono(mut self, mono: bool) -> RuleWord {
        self.mono = mono;
        self
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> RuleWord {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl Styled for RuleWord {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl althar_kit::primitives::Presses for RuleWord {}

impl Opener for RuleWord {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.opening = Some(opening);
        (self.into_any_element(), true)
    }
}

impl RenderOnce for RuleWord {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let opening = self.opening;
        let popup = opening.as_ref().and_then(|opening| opening.popup);
        let expanded = opening.as_ref().and_then(|opening| opening.expanded);
        let slot = match opening {
            Some(opening) => Slotted {
                popup: opening.popup,
                expanded: opening.expanded,
                description: opening.description,
                focus: Some(opening.focus),
                ..Slotted::default()
            },
            None => Slotted::default(),
        };
        let (root, pointer) = Pressable {
            on_click: self.on_click,
            slot,
            ..Pressable::new(self.id.clone(), self.words.clone(), self.forced)
        }
        .build(window, cx);
        let word = el(&STYLES, "word")
            .tag("button")
            .attr("type", "button")
            .when(self.mono, |word| word.class(&STYLES, "mono"))
            .when_some(expanded, |word, open| {
                word.attr("data-state", if open { "open" } else { "closed" })
            })
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .refine(&self.style)
            .finish(move |host| {
                host.aria(Aria {
                    has_popup: popup,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            });
        word.text(self.words)
    }
}

// ---- ChoiceWord ----

/// One thing a word can be: its title in the menu, and what choosing it means.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChoiceWordOption {
    pub value: SharedString,
    pub title: SharedString,
    pub note: Option<SharedString>,
}

/// What a story's JSON gives a choice word beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChoiceWordProps {
    /// The word, as the sentence has it.
    pub word: SharedString,
    /// What is being chosen: the menu's name, and its heading.
    pub label: SharedString,
    pub options: Vec<ChoiceWordOption>,
    pub value: SharedString,
    /// A quiet line at the menu's foot.
    pub note: Option<SharedString>,
    pub mono: bool,
    pub width: Option<f32>,
    pub default_open: bool,
    pub open: Option<bool>,
}

type Chosen = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// A built-in setting with a few values: its word, and the menu it opens, with the current one checked.
#[derive(IntoElement)]
pub struct ChoiceWord {
    id: ElementId,
    props: ChoiceWordProps,
    on_change: Option<Chosen>,
    note_drawn: Option<AnyElement>,
    focus: Option<FocusHandle>,
}

impl ChoiceWord {
    pub fn new(id: impl Into<ElementId>, props: ChoiceWordProps) -> ChoiceWord {
        ChoiceWord {
            id: id.into(),
            props,
            on_change: None,
            note_drawn: None,
            focus: None,
        }
    }

    /// The word is focused through the consumer's handle, as `wordRef` lets the web focus it.
    pub fn track_focus(mut self, focus: &FocusHandle) -> ChoiceWord {
        self.focus = Some(focus.clone());
        self
    }

    /// A note that names commands, each drawn in the code's type; its words are what `note` says.
    pub fn note_parts(mut self, parts: Vec<althar_words::Part<String>>) -> ChoiceWord {
        let mut said = String::new();
        let drawn =
            parts
                .into_iter()
                .fold(el(&STYLES, "note").tag("span"), |drawn, part| match part {
                    althar_words::Part::Words(words) => {
                        said.push_str(&words);
                        drawn.text(words.into_owned())
                    }
                    althar_words::Part::Item(code) => {
                        said.push_str(&code);
                        drawn.child(El::new().tag("code").text(code))
                    }
                });
        self.props.note = Some(said.into());
        self.note_drawn = Some(drawn.into_any_element());
        self
    }

    /// A value was chosen.
    pub fn on_change(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> ChoiceWord {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ChoiceWord {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        let id = self.id;
        let word = RuleWord::new((id.clone(), "word"), props.word.clone()).mono(props.mono);
        let mut menu = Menu::new((id.clone(), "menu"), word, props.label.clone())
            .width(props.width.unwrap_or(330.))
            .default_open(props.default_open);
        if let Some(note) = props.note.clone() {
            menu = menu.note(note).note_drawn(self.note_drawn);
        }
        if let Some(open) = props.open {
            menu = menu.open(open);
        }
        if let Some(focus) = &self.focus {
            menu = menu.track_focus(focus);
        }
        let on_change = self.on_change;
        let options = props.options.clone();
        let mut group = MenuRadioGroup::new(props.label.clone(), props.value.clone()).on_change(
            move |picked, window, cx| {
                let found = options.iter().find(|option| option.value == picked);
                if let (Some(option), Some(on_change)) = (found, &on_change) {
                    on_change(&option.value, window, cx);
                }
            },
        );
        for option in &props.options {
            let mut item = MenuRadioItem::new(option.value.clone(), option.title.clone());
            if let Some(note) = &option.note {
                item = item.description(note.clone());
            }
            group = group.child(item);
        }
        menu.child(group)
    }
}

// ---- CommandToken ----

/// What a story's JSON gives a command beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommandTokenProps {
    /// The command as the rule keeps it: how it starts, or the whole line.
    pub pattern: SharedString,
    #[serde(rename = "match")]
    pub matches: Option<CommandMatch>,
}

/// Whether the box cuts a command short.
pub fn is_cut(pattern: &str) -> bool {
    pattern.chars().count() as f32 * CODE_ADVANCE > CODE_MAX
}

/// A command rule as the sentence has it: code in its own small box, with "exactly" before a rule for the whole line.
/// One too long for its box is cut short, and shows whole on hover; from the keyboard, its × is named by the whole
/// command. Its × shows on hover or when it has focus.
#[derive(IntoElement)]
pub struct CommandToken {
    id: ElementId,
    props: CommandTokenProps,
    on_remove: Option<Press>,
    focus: Option<FocusHandle>,
}

impl CommandToken {
    pub fn new(id: impl Into<ElementId>, pattern: impl Into<SharedString>) -> CommandToken {
        CommandToken {
            id: id.into(),
            props: CommandTokenProps {
                pattern: pattern.into(),
                matches: None,
            },
            on_remove: None,
            focus: None,
        }
    }

    pub fn props(mut self, props: CommandTokenProps) -> CommandToken {
        self.props = props;
        self
    }

    pub fn exact(mut self, exact: bool) -> CommandToken {
        self.props.matches = Some(if exact {
            CommandMatch::Exact
        } else {
            CommandMatch::Prefix
        });
        self
    }

    /// The × is focused through the consumer's handle.
    pub fn track_focus(mut self, focus: &FocusHandle) -> CommandToken {
        self.focus = Some(focus.clone());
        self
    }

    /// Takes the rule out. Without it, the command only reads.
    pub fn on_remove(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> CommandToken {
        self.on_remove = Some(Rc::new(on));
        self
    }
}

fn is_exact(matches: CommandMatch) -> bool {
    match matches {
        CommandMatch::Exact => true,
        CommandMatch::Prefix => false,
    }
}

impl RenderOnce for CommandToken {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.command_token;
        let id = self.id;
        let pattern = self.props.pattern;
        let exact = is_exact(self.props.matches.unwrap_or(CommandMatch::Prefix));
        let command = if exact {
            t.whole(t.exactly, &pattern)
        } else {
            pattern.to_string()
        };
        let code = el(&STYLES, "code").tag("code").text(pattern.clone());
        let code: AnyElement = if is_cut(&pattern) {
            Tooltip::new(
                (id.clone(), "cut"),
                code.into_any_element(),
                pattern.clone(),
            )
            .into_any_element()
        } else {
            code.into_any_element()
        };
        let focus = self.focus;
        let remove = self.on_remove.map(|remove| {
            // Its class twice: here for its place, and to show with the command; on the button for its own `:hover`.
            el(&STYLES, "remove").attr("data-remove", "").styling(
                {
                    let button = IconButton::new(
                        (id.clone(), "remove"),
                        IconName::Close,
                        t.remove(&command),
                    )
                    .dressed(|button| button.class(&STYLES, "remove"))
                    .size(IconButtonSize::Small)
                    .tipped((id.clone(), "remove-tip"), window, cx);
                    // After the tooltip's own, which it replaces.
                    match &focus {
                        Some(focus) => button.track_focus(focus),
                        None => button,
                    }
                }
                .on_click(move |event, window, cx| remove(event, window, cx)),
            )
        });
        el(&STYLES, "token")
            .tag("span")
            .id((id, "token"))
            .when(exact, |token| {
                token.child(el(&STYLES, "exact").tag("span").text(t.exactly))
            })
            .element(code)
            .when_some(remove, |token, remove| token.child(remove))
    }
}

// ---- AddCommand ----

/// The small + at a sentence's end, which adds a command to it.
#[derive(IntoElement)]
pub struct AddCommand {
    id: ElementId,
    label: SharedString,
    on_click: Option<Press>,
    focus: Option<FocusHandle>,
}

impl AddCommand {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> AddCommand {
        AddCommand {
            id: id.into(),
            label: label.into(),
            on_click: None,
            focus: None,
        }
    }

    /// Focused through the consumer's handle.
    pub fn track_focus(mut self, focus: &FocusHandle) -> AddCommand {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AddCommand {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for AddCommand {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut button = IconButton::new(self.id.clone(), IconName::Plus, self.label)
            .size(IconButtonSize::Small)
            .tipped((self.id, "tip"), window, cx);
        // After the tooltip's own, which it replaces.
        if let Some(focus) = &self.focus {
            button = button.track_focus(focus);
        }
        if let Some(on) = self.on_click {
            button = button.on_click(move |event, window, cx| on(event, window, cx));
        }
        el(&STYLES, "add").attr("data-add", "").styling(button)
    }
}

// ---- NewCommand ----

/// `size={Math.max(value.length + 1, 8)}`: how many characters wide the box is.
pub fn new_command_size(value: &str) -> usize {
    (value.chars().count() + 1).max(8)
}

/// How wide Chromium makes that box on a display of this scale ([`input_width`]): `size` letters of its 15px mono type,
/// and its padding.
fn new_command_width(value: &str, scale: f32) -> f32 {
    input_width(Family::Mono, new_command_size(value), 15., scale) + 12.
}

/// What a story's JSON gives the command being added.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewCommandProps {
    pub value: SharedString,
    /// What is typed won't do.
    pub invalid: bool,
    #[serde(rename = "aria-label")]
    pub aria_label: Option<SharedString>,
}

type Typed = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The command being added, typed where it will sit in its sentence: a box like a command's that grows with what is
/// typed. It needs a name.
#[derive(IntoElement)]
pub struct NewCommand {
    id: ElementId,
    props: NewCommandProps,
    described: Option<SharedString>,
    on_change: Option<Typed>,
    focus: Option<Rc<Cell<bool>>>,
}

impl NewCommand {
    pub fn new(id: impl Into<ElementId>, props: NewCommandProps) -> NewCommand {
        NewCommand {
            id: id.into(),
            props,
            described: None,
            on_change: None,
            focus: None,
        }
    }

    /// The words `aria-describedby` points at.
    pub fn described_by(mut self, words: impl Into<SharedString>) -> NewCommand {
        self.described = Some(words.into());
        self
    }

    /// Focus goes into it as it is next drawn after `asked` is set ([`Field::focus_when`]).
    pub fn focus_when(mut self, asked: Rc<Cell<bool>>) -> NewCommand {
        self.focus = Some(asked);
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> NewCommand {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for NewCommand {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        let width_of = props.value.clone();
        let mut field = Field::new(self.id.clone())
            .spell_check(false)
            .invalid(props.invalid)
            .default_value(props.value.to_string());
        if let Some(label) = props.aria_label {
            field = field.aria_label(label.to_string());
        }
        if let Some(described) = self.described {
            field = field.description(described);
        }
        if let Some(on) = self.on_change {
            field = field.on_change(move |value, window, cx| on(value, window, cx));
        }
        if let Some(asked) = self.focus {
            field = field.focus_when(asked);
        }
        el(&STYLES, "newCommand")
            .tag("input")
            .attr("type", "text")
            .attr("size", new_command_size(&width_of).to_string())
            .style(
                "width",
                format!("{}px", new_command_width(&width_of, window.scale_factor())),
            )
            .style("height", "auto")
            .when(props.invalid, |input| input.class(&STYLES, "invalid"))
            .styling(field)
    }
}

// ---- NewCommandHint ----

/// What a rule by how it starts, or for the whole line, holds for, as a screen reader reads it.
pub fn holds_words(pattern: &str, matches: CommandMatch) -> String {
    let t = &words().kit.setup.new_command_hint;
    let typed = pattern.trim();
    if typed.is_empty() {
        return match matches {
            CommandMatch::Prefix => t.empty.prefix,
            CommandMatch::Exact => t.empty.exact,
        }
        .to_owned();
    }
    if is_exact(matches) {
        return t.holds_line.to_owned();
    }
    t.holds(format!("{typed} …"))
        .into_iter()
        .map(|part| match part {
            althar_words::Part::Words(words) => words.into_owned(),
            althar_words::Part::Item(code) => code,
        })
        .collect()
}

/// What a story's JSON gives the hint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewCommandHintProps {
    /// What is typed so far.
    pub pattern: SharedString,
    #[serde(rename = "match")]
    pub matches: Option<CommandMatch>,
    /// Why it wasn't added, under the rest.
    pub error: Option<SharedString>,
    /// The id the field points `aria-describedby` at for the error.
    pub error_id: Option<SharedString>,
    /// The id the field points `aria-describedby` at for what it holds for.
    pub note_id: Option<SharedString>,
}

type Matched = Rc<dyn Fn(CommandMatch, &mut Window, &mut App)>;

/// Under a command being added: how it matches, where it can be chosen, what it holds for, the keys, and why it
/// wasn't added.
#[derive(IntoElement)]
pub struct NewCommandHint {
    id: ElementId,
    props: NewCommandHintProps,
    on_match_change: Option<Matched>,
    held: Option<Vec<althar_words::Part<String>>>,
}

impl NewCommandHint {
    pub fn new(id: impl Into<ElementId>, props: NewCommandHintProps) -> NewCommandHint {
        NewCommandHint {
            id: id.into(),
            props,
            on_match_change: None,
            held: None,
        }
    }

    /// What it holds for, said by the consumer in place of the kit's words for how it matches.
    pub fn held(mut self, parts: Vec<althar_words::Part<String>>) -> NewCommandHint {
        self.held = Some(parts);
        self
    }

    /// A match was chosen. Without it, there is no choice.
    pub fn on_match_change(
        mut self,
        on: impl Fn(CommandMatch, &mut Window, &mut App) + 'static,
    ) -> NewCommandHint {
        self.on_match_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for NewCommandHint {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.new_command_hint;
        let id = self.id;
        let props = self.props;
        let matches = props.matches.unwrap_or(CommandMatch::Prefix);
        let typed = props.pattern.trim().to_owned();
        // Once a match is chosen, focus goes back where the consumer puts it; closed without one, to the choice.
        let chosen =
            window.use_keyed_state((id.clone(), "chosen"), cx, |_, _| Rc::new(Cell::new(false)));
        let chosen = chosen.read(cx).clone();
        let select = self.on_match_change.map(|on| {
            let picked = chosen.clone();
            let back = chosen.clone();
            Select::new(
                (id.clone(), "match"),
                CommandMatch::ALL
                    .into_iter()
                    .map(|each| SelectOption {
                        value: each.as_str().into(),
                        label: match each {
                            CommandMatch::Prefix => t.matches.prefix,
                            CommandMatch::Exact => t.matches.exact,
                        }
                        .into(),
                        disabled: false,
                    })
                    .collect(),
                Some(matches.as_str().into()),
            )
            .label(t.r#match)
            .variant(SelectVariant::Quiet)
            .on_change(move |value, window, cx| {
                picked.set(true);
                let next = CommandMatch::ALL
                    .into_iter()
                    .find(|each| each.as_str() == value.as_ref());
                if let Some(next) = next {
                    on(next, window, cx);
                }
            })
            .return_focus(move |_| {
                let back_to = !back.get();
                back.set(false);
                back_to
            })
        });
        let mut holds = el(&STYLES, "holds").tag("span");
        if let Some(note_id) = &props.note_id {
            holds = holds.attr("id", note_id.clone());
        }
        let said = |holds: El, parts: Vec<althar_words::Part<String>>| {
            parts.into_iter().fold(holds, |holds, part| match part {
                althar_words::Part::Words(words) => holds.text(words.into_owned()),
                althar_words::Part::Item(code) => holds.child(El::new().tag("code").text(code)),
            })
        };
        holds = if let Some(held) = self.held {
            said(holds, held)
        } else if typed.is_empty() {
            holds.text(match matches {
                CommandMatch::Prefix => t.empty.prefix,
                CommandMatch::Exact => t.empty.exact,
            })
        } else if is_exact(matches) {
            holds.text(t.holds_line)
        } else {
            said(holds, t.holds(format!("{typed} …")))
        };
        let error_id = props
            .error_id
            .clone()
            .map(ElementId::from)
            .unwrap_or_else(|| (id.clone(), "error").into());
        el(&STYLES, "hint")
            .when_some(select, |hint, select| hint.element(select))
            .child(holds)
            .child(
                el(&STYLES, "keys")
                    .tag("span")
                    .element(Kbd::new(t.enter))
                    .text(format!(" {} ", t.adds))
                    .element(Kbd::new(t.esc))
                    .text(format!(" {}", t.leaves)),
            )
            .when_some(props.error, |hint, error| {
                hint.child(
                    el(&STYLES, "error")
                        .tag("span")
                        .element(FieldError::new(error_id, error)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandMatch, holds_words, is_cut, new_command_size};

    #[test]
    fn the_box_grows_with_what_is_typed() {
        assert_eq!(new_command_size(""), 8);
        assert_eq!(new_command_size("npx playwright test"), 20);
        assert_eq!(new_command_size("bun test"), 9);
    }

    #[test]
    fn a_long_command_is_cut_and_a_short_one_is_not() {
        assert!(!is_cut("git status --short"));
        assert!(is_cut(
            "pnpm replay --env staging --from 2026-09-25 refunds"
        ));
    }

    #[test]
    fn what_a_rule_holds_for_follows_how_it_matches() {
        assert_eq!(
            holds_words("npx playwright test", CommandMatch::Prefix),
            "Holds for npx playwright test …"
        );
        assert_eq!(
            holds_words("", CommandMatch::Prefix),
            "How the command starts, * for anything"
        );
    }

    use gpui_kit::{IntoElement as _, ParentElement as _, Role, Styled as _, div, px};

    use crate::harness::{after, app, named, of_role, open, painted};

    #[test]
    fn a_command_its_box_cuts_short_can_be_read_whole() {
        const PATTERN: &str = "pnpm replay --env staging --from 2026-09-25 refunds";
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(600.))
                .child(super::CommandToken::new("command", PATTERN))
                .into_any_element()
        });
        assert!(of_role(cx, Role::Tooltip).is_empty());
        let token = cx
            .update(|window, _| althar_kit::observe::dom(window))
            .into_iter()
            .find(|element| element.tag == "code")
            .expect("the command");
        cx.simulate_mouse_move(token.bounds.center(), None, gpui_kit::Modifiers::none());
        after(std::time::Duration::from_secs(1), cx);
        after(std::time::Duration::from_secs(1), cx);
        assert!(named(cx, Role::Tooltip, PATTERN).is_some());
    }

    /// What takes a command off fills under the pointer, as its class's `:hover` says, over the fill it rests on.
    #[test]
    fn what_takes_a_command_off_fills_under_the_pointer() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .p(px(40.))
                .child(super::CommandToken::new("command", "bun test").on_remove(|_, _, _| {}))
                .into_any_element()
        });
        let button = of_role(cx, Role::Button).remove(0).bounds;
        let fill = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| {
                let scale = window.scale_factor();
                (window.painted_quads().into_iter())
                    .find(|quad| {
                        let left = quad.bounds.origin.x.as_f32() / scale;
                        let wide = quad.bounds.size.width.as_f32() / scale;
                        (left - f32::from(button.origin.x)).abs() < 1.5 && (wide - 16.).abs() < 1.5
                    })
                    .map(|quad| format!("{:?}", quad.background))
            })
        };
        let over = |cx: &mut gpui_kit::VisualTestContext, at: gpui_kit::Point<gpui_kit::Pixels>| {
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
            after(std::time::Duration::from_secs(1), cx);
            after(std::time::Duration::from_secs(1), cx);
            fill(cx).expect("its fill")
        };
        // From the command itself, which shows it, to it.
        let command = (cx
            .update(|window, _| althar_kit::observe::dom(window))
            .into_iter())
        .find(|element| element.tag == "code")
        .expect("the command");
        let rest = over(cx, command.bounds.center());
        assert_ne!(rest, over(cx, button.center()));
    }

    #[test]
    fn says_why_a_command_wasnt_added() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let props = super::NewCommandHintProps {
                pattern: "rm".into(),
                matches: Some(CommandMatch::Prefix),
                error: Some("Never already has it.".into()),
                ..super::NewCommandHintProps::default()
            };
            div()
                .w(px(520.))
                .child(super::NewCommandHint::new("hint", props).on_match_change(|_, _, _| {}))
                .into_any_element()
        });
        assert!(painted(cx).contains("Never already has it."));
    }
}
