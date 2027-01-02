//! `screens/ProjectRules`' `ProjectRules`: a project's rules, read as its charter: a few plain sentences in the order a
//! request meets them (what no project can change, what is never allowed, what always asks, what goes ahead, and what
//! happens to the rest). Each kind of request Althar knows sits in one sentence, as an underlined word that moves it to
//! another; each command is code, taken out or added where its sentence ends. Over the sentences, one switch allows
//! everything. The sandbox and what went lately are sentences under them.
//!
//! The app's own rules screen is `renderer/features/rules`; this is the kit's.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use althar_kit::{
    control::focus_as_drawn,
    css::{El, Module, el},
    foundations::{CommandMatch, PermissionPolicy, RuleKind, RulePlace, device::device},
    primitives::{Form, Heading, HeadingLevel, LinkButton, Provide},
};
use althar_kit_setup::{
    SettingList, SettingSwitch,
    charter::{
        AddCommand, Charter, CharterKey, ChoiceWord, ChoiceWordOption, ChoiceWordProps, Clause,
        CommandToken, NewCommand, NewCommandHint, NewCommandHintProps, NewCommandProps,
        holds_words,
    },
    control_center::ControlPart,
};
use althar_words::{
    Part,
    types::{KindWords, ProjectRulesText},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};

static STYLES: Module = Module::new("screens/ProjectRules/ProjectRules.module.css");

const KINDS: [RuleKind; 7] = [
    RuleKind::DefaultBranch,
    RuleKind::ForcePush,
    RuleKind::ManyBranches,
    RuleKind::DeleteBranch,
    RuleKind::Deploy,
    RuleKind::Outside,
    RuleKind::Speak,
];
const PLACES: [RulePlace; 4] = [
    RulePlace::Never,
    RulePlace::Ask,
    RulePlace::Allow,
    RulePlace::Rest,
];
/// What the rest can be; allowing everything is the switch over every sentence.
const MODES: [PermissionPolicy; 3] = [
    PermissionPolicy::Rules,
    PermissionPolicy::Coordinator,
    PermissionPolicy::Ask,
];

/// A command the project names, in the sentence for its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleCommand {
    pub id: SharedString,
    pub pattern: SharedString,
    pub matches: CommandMatch,
    pub place: RulePlace,
}

/// What leads' sandboxes let through from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SandboxList {
    /// Commands run outside them.
    Commands,
    /// Hosts reached without asking.
    Hosts,
}

/// How one kind went lately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindTally {
    /// One of the kinds, or `unclear`, `command`, `credentials`, `code-host`, `reader`, `other`.
    pub kind: SharedString,
    pub asked: u32,
    pub allowed: u32,
    pub refused: u32,
    pub worked_around: u32,
}

/// The kinds of what can't be undone, as What asks lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AskKind {
    History,
    Publish,
    Speak,
}

/// Where a kind of what can't be undone sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AskPlace {
    #[default]
    Asks,
    Never,
}

impl AskPlace {
    pub fn as_str(self) -> &'static str {
        match self {
            AskPlace::Asks => "asks",
            AskPlace::Never => "never",
        }
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnMode = Rc<dyn Fn(PermissionPolicy, &mut Window, &mut App)>;
type OnFlag = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnKind = Rc<dyn Fn(RuleKind, RulePlace, &mut Window, &mut App)>;
type OnWords = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
/// Adds a command; returns why it can't be.
type OnAdd = Rc<
    dyn Fn(RulePlace, &SharedString, CommandMatch, &mut Window, &mut App) -> Option<SharedString>,
>;
type OnListAdd =
    Rc<dyn Fn(SandboxList, &SharedString, &mut Window, &mut App) -> Option<SharedString>>;
type OnListRemove = Rc<dyn Fn(SandboxList, &SharedString, &mut Window, &mut App)>;
type OnAsk = Rc<dyn Fn(AskKind, AskPlace, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct Sandbox {
    pub commands: Vec<SharedString>,
    pub hosts: Vec<SharedString>,
    pub on_add: OnListAdd,
    pub on_remove: OnListRemove,
}

/// What asks, while everything else is allowed, in place of the sentences from Always to the rest.
#[derive(Clone)]
pub struct WhatAsks {
    pub places: HashMap<AskKind, AskPlace>,
    pub on_change: OnAsk,
    pub on_ask_more: Then,
}

/// A project's rules as a few sentences, each changed in place.
#[derive(IntoElement)]
pub struct ProjectRules {
    id: ElementId,
    project: SharedString,
    heading_level: u8,
    titled: bool,
    mode: PermissionPolicy,
    allow_all: bool,
    kinds: HashMap<RuleKind, RulePlace>,
    commands: Vec<RuleCommand>,
    sandbox: Option<Sandbox>,
    tally: Option<Vec<KindTally>>,
    what_asks: Option<WhatAsks>,
    on_mode: Option<OnMode>,
    on_allow_all: Option<OnFlag>,
    on_kind: Option<OnKind>,
    on_remove_command: Option<OnWords>,
    on_add_command: Option<OnAdd>,
}

impl ProjectRules {
    pub fn new(
        id: impl Into<ElementId>,
        project: impl Into<SharedString>,
        mode: PermissionPolicy,
        kinds: HashMap<RuleKind, RulePlace>,
    ) -> ProjectRules {
        ProjectRules {
            id: id.into(),
            project: project.into(),
            heading_level: 1,
            titled: true,
            mode,
            allow_all: false,
            kinds,
            commands: Vec::new(),
            sandbox: None,
            tally: None,
            what_asks: None,
            on_mode: None,
            on_allow_all: None,
            on_kind: None,
            on_remove_command: None,
            on_add_command: None,
        }
    }

    /// The title's rank; each sentence's margin word is one below.
    pub fn heading_level(mut self, rank: u8) -> ProjectRules {
        self.heading_level = rank;
        self
    }

    /// Whether it heads itself with its title and lede.
    pub fn titled(mut self, titled: bool) -> ProjectRules {
        self.titled = titled;
        self
    }

    pub fn allow_all(mut self, on: bool) -> ProjectRules {
        self.allow_all = on;
        self
    }

    pub fn commands(mut self, commands: Vec<RuleCommand>) -> ProjectRules {
        self.commands = commands;
        self
    }

    pub fn sandbox(mut self, sandbox: Option<Sandbox>) -> ProjectRules {
        self.sandbox = sandbox;
        self
    }

    pub fn tally(mut self, tally: Option<Vec<KindTally>>) -> ProjectRules {
        self.tally = tally;
        self
    }

    pub fn what_asks(mut self, what_asks: Option<WhatAsks>) -> ProjectRules {
        self.what_asks = what_asks;
        self
    }

    pub fn on_mode_change(
        mut self,
        on: impl Fn(PermissionPolicy, &mut Window, &mut App) + 'static,
    ) -> ProjectRules {
        self.on_mode = Some(Rc::new(on));
        self
    }

    pub fn on_allow_all_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> ProjectRules {
        self.on_allow_all = Some(Rc::new(on));
        self
    }

    pub fn on_kind_change(
        mut self,
        on: impl Fn(RuleKind, RulePlace, &mut Window, &mut App) + 'static,
    ) -> ProjectRules {
        self.on_kind = Some(Rc::new(on));
        self
    }

    pub fn on_remove_command(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectRules {
        self.on_remove_command = Some(Rc::new(on));
        self
    }

    pub fn on_add_command(
        mut self,
        on: impl Fn(
            RulePlace,
            &SharedString,
            CommandMatch,
            &mut Window,
            &mut App,
        ) -> Option<SharedString>
        + 'static,
    ) -> ProjectRules {
        self.on_add_command = Some(Rc::new(on));
        self
    }
}

/// Where something is being added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Command(RulePlace),
    List(SandboxList),
}

impl Spot {
    fn key(self) -> &'static str {
        match self {
            Spot::Command(place) => place.as_str(),
            Spot::List(SandboxList::Commands) => "outside",
            Spot::List(SandboxList::Hosts) => "hosts",
        }
    }
}

#[derive(Clone)]
struct Draft {
    spot: Spot,
    matches: CommandMatch,
    error: Option<SharedString>,
}

/// Where focus goes once the page has what changed: back to a sentence's +, or to the next command's ×.
#[derive(Clone)]
struct Refocus {
    spot: Spot,
    index: Option<usize>,
    /// The × pressed: focus moves once it is gone.
    pressed: Option<ElementId>,
}

#[derive(Default)]
struct Kept {
    draft: Option<Draft>,
    typed: SharedString,
    refocus: Option<Refocus>,
    /// A kind just moved to another sentence: its word there takes the focus.
    moved: Option<RuleKind>,
    /// Asks the field being added for the focus.
    field: Rc<Cell<bool>>,
}

fn part(id: &ElementId, name: impl Into<SharedString>) -> ElementId {
    (id.clone(), name.into()).into()
}

fn update(kept: &Entity<Kept>, window: &mut Window, cx: &mut App, change: impl FnOnce(&mut Kept)) {
    kept.update(cx, |kept, _| change(kept));
    window.refresh();
}

/// Leaves what is being added.
fn leave(kept: &Entity<Kept>, window: &mut Window, cx: &mut App) {
    update(kept, window, cx, |kept| {
        if let Some(draft) = kept.draft.take() {
            kept.refocus = Some(Refocus {
                spot: draft.spot,
                index: None,
                pressed: None,
            });
        }
    });
}

/// Things in a sentence's list, or its parts.
enum Item {
    Words(SharedString),
    Drawn(AnyElement),
}

/// Things in a list, as a sentence has them: a, b and c; with how the sentence ends kept on the line of the last.
fn join(
    mut clause: Clause,
    items: Vec<AnyElement>,
    t: &ProjectRulesText,
    last: &str,
    end: Option<Vec<Item>>,
) -> Clause {
    let count = items.len();
    let mut end = end;
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            clause = clause.words(if index == count - 1 {
                t.spaced(last)
            } else {
                t.comma.clone()
            });
        }
        clause = match end.take_if(|_| index == count - 1) {
            Some(end) => {
                let mut keep = el(&STYLES, "keep").tag("span").inline(item);
                for piece in end {
                    keep = match piece {
                        Item::Words(words) => keep.text(words),
                        Item::Drawn(drawn) => keep.inline(drawn),
                    };
                }
                clause.span(keep)
            }
            None => clause.inline(item),
        };
    }
    clause
}

/// How a command is run through a package manager or runner: npx vite is vite.
const RUNNERS: [&str; 6] = [
    "npx ",
    "bunx ",
    "bun x ",
    "pnpm exec ",
    "pnpm dlx ",
    "yarn exec ",
];

fn run_of(command: &str) -> &str {
    let runner = RUNNERS.iter().chain([&"yarn dlx "]);
    for prefix in runner {
        if let Some(rest) = command.strip_prefix(prefix) {
            return rest;
        }
    }
    command
}

/// A package's script, by whichever manager: npm run dev, pnpm dev, yarn dev.
fn script_of(command: &str) -> Option<&str> {
    let rest = ["npm", "pnpm", "yarn", "bun"]
        .iter()
        .find_map(|manager| command.strip_prefix(manager)?.strip_prefix(' '))?;
    let name = rest.strip_prefix("run ").unwrap_or(rest);
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
}

/// The commands leads run outside their sandbox, one per tool however it is run, so the sentence names each once, in the
/// order they first come: each as its label and every way it is run.
pub fn sandbox_groups(commands: &[SharedString]) -> Vec<(SharedString, Vec<SharedString>)> {
    let bare: Vec<&str> = commands.iter().map(|command| run_of(command)).collect();
    let key_of = |command: &str| -> String {
        let run = run_of(command);
        if run != command {
            return run.to_owned();
        }
        // yarn vite runs the vite a package has, as npx does; yarn dev runs its script.
        if let Some(yarn) = command.strip_prefix("yarn ")
            && bare.contains(&yarn)
            && script_of(yarn).is_none()
        {
            return yarn.to_owned();
        }
        match script_of(command) {
            Some(script) => format!("npm run {script}"),
            None => command.to_owned(),
        }
    };
    let mut groups: Vec<(String, Vec<SharedString>)> = Vec::new();
    for command in commands {
        let key = key_of(command);
        match groups.iter_mut().find(|(known, _)| *known == key) {
            Some((_, members)) => members.push(command.clone()),
            None => groups.push((key, vec![command.clone()])),
        }
    }
    (groups.into_iter())
        .map(|(key, members)| match members.as_slice() {
            [one] => (one.clone(), members),
            _ => (key.into(), members),
        })
        .collect()
}

fn kind_words(t: &ProjectRulesText, kind: RuleKind) -> &KindWords {
    match kind {
        RuleKind::DefaultBranch => &t.kinds.default_branch,
        RuleKind::ForcePush => &t.kinds.force_push,
        RuleKind::ManyBranches => &t.kinds.many_branches,
        RuleKind::DeleteBranch => &t.kinds.delete_branch,
        RuleKind::Deploy => &t.kinds.deploy,
        RuleKind::Outside => &t.kinds.outside,
        RuleKind::Speak => &t.kinds.speak,
    }
}

/// Adds what is typed, given what the screen keeps.
type Submit = Rc<dyn Fn(&Entity<Kept>, &mut Window, &mut App)>;

/// What a sentence is made with: the screen as it is drawn now.
struct Page {
    id: ElementId,
    t: ProjectRulesText,
    mode: PermissionPolicy,
    kinds: HashMap<RuleKind, RulePlace>,
    commands: Vec<RuleCommand>,
    sandbox: Option<Sandbox>,
    on_kind: Option<OnKind>,
    on_remove_command: Option<OnWords>,
    on_add_command: Option<OnAdd>,
    kept: Entity<Kept>,
    draft: Option<Draft>,
    typed: SharedString,
    field: Rc<Cell<bool>>,
    /// The focus handles of the parts the screen moves focus to, by their ids.
    handles: HashMap<ElementId, FocusHandle>,
}

impl Page {
    fn mode_words(&self) -> (&str, &str, &str, &str) {
        let of = match self.mode {
            PermissionPolicy::Rules => &self.t.rest.mode.rules,
            PermissionPolicy::Coordinator => &self.t.rest.mode.coordinator,
            PermissionPolicy::Ask | PermissionPolicy::AllowAll => &self.t.rest.mode.ask,
        };
        (&of.word, &of.title, &of.note, &of.after)
    }

    fn kind_id(&self, kind: RuleKind) -> ElementId {
        part(&self.id, format!("kind-{}", kind.as_str()))
    }

    fn add_id(&self, spot: Spot) -> ElementId {
        part(&self.id, format!("add-{}", spot.key()))
    }

    fn remove_id(&self, spot: Spot, name: &str) -> ElementId {
        part(&self.id, format!("command-{}-{name}", spot.key()))
    }

    /// Every part the screen may move focus to.
    fn focused_parts(&self) -> Vec<ElementId> {
        let places = [RulePlace::Never, RulePlace::Ask, RulePlace::Allow].map(Spot::Command);
        let lists = [SandboxList::Commands, SandboxList::Hosts].map(Spot::List);
        let spots = places.into_iter().chain(lists);
        (KINDS.into_iter().map(|kind| self.kind_id(kind)))
            .chain(spots.flat_map(|spot| {
                let tokens = self.names(spot);
                tokens
                    .into_iter()
                    .map(move |name| self.remove_id(spot, &name))
                    .chain([self.add_id(spot)])
                    .collect::<Vec<_>>()
            }))
            .collect()
    }

    /// The tokens of a sentence or a list, by the names their parts are told apart by.
    fn names(&self, spot: Spot) -> Vec<String> {
        match spot {
            Spot::Command(place) => (self.commands.iter())
                .filter(|command| command.place == place)
                .map(|command| command.id.to_string())
                .collect(),
            Spot::List(list) => (self.sandbox.as_ref())
                .map(|sandbox| match list {
                    SandboxList::Commands => (sandbox_groups(&sandbox.commands).into_iter())
                        .map(|(label, _)| label.to_string())
                        .collect(),
                    SandboxList::Hosts => sandbox.hosts.iter().map(ToString::to_string).collect(),
                })
                .unwrap_or_default(),
        }
    }

    fn handle(&self, id: &ElementId) -> Option<FocusHandle> {
        self.handles.get(id).cloned()
    }

    fn kind_word(&self, kind: RuleKind, doing: bool) -> AnyElement {
        let t = &self.t;
        let words = kind_words(t, kind);
        let now = self.kinds.get(&kind).copied().unwrap_or(RulePlace::Rest);
        let place_words = |place: RulePlace| match place {
            RulePlace::Never => &t.place.never,
            RulePlace::Ask => &t.place.ask,
            RulePlace::Allow => &t.place.allow,
            RulePlace::Rest => &t.place.rest,
        };
        let options = PLACES
            .into_iter()
            .map(|place| ChoiceWordOption {
                value: place.as_str().into(),
                title: place_words(place).title.clone().into(),
                note: Some(if place == RulePlace::Rest {
                    t.with_the_rest(self.mode_words().0).into()
                } else {
                    place_words(place).note.clone().into()
                }),
            })
            .collect();
        let mut note = vec![Part::Words(format!("{} ", t.catches).into())];
        let count = words.catches.len();
        for (index, each) in words.catches.iter().enumerate() {
            if index > 0 {
                let between = if index == count - 1 {
                    t.spaced(&t.and)
                } else {
                    t.comma.clone()
                };
                note.push(Part::Words(between.into()));
            }
            note.push(Part::Item(each.clone()));
        }
        if let Some(except) = &words.except {
            note.push(Part::Words(t.excepted(except).into()));
        }
        let on = self.on_kind.clone();
        let kept = self.kept.clone();
        let trigger = self.handle(&self.kind_id(kind));
        let choice = ChoiceWord::new(
            self.kind_id(kind),
            ChoiceWordProps {
                word: if doing { &words.doing } else { &words.does }
                    .clone()
                    .into(),
                label: words.name.clone().into(),
                value: now.as_str().into(),
                options,
                ..ChoiceWordProps::default()
            },
        )
        .note_parts(note)
        .on_change(move |value, window, cx| {
            let Some(place) = PLACES.into_iter().find(|one| one.as_str() == value) else {
                return;
            };
            if place != now {
                update(&kept, window, cx, |kept| kept.moved = Some(kind));
            }
            if let Some(on) = &on {
                on(kind, place, window, cx);
            }
        });
        match trigger {
            Some(trigger) => choice.track_focus(&trigger),
            None => choice,
        }
        .into_any_element()
    }

    fn kinds_at(&self, place: RulePlace, doing: bool) -> Vec<AnyElement> {
        KINDS
            .into_iter()
            .filter(|kind| self.kinds.get(kind) == Some(&place))
            .map(|kind| self.kind_word(kind, doing))
            .collect()
    }

    /// A token and what taking it out does, the `index`th of so many.
    fn token(
        &self,
        spot: Spot,
        (index, count): (usize, usize),
        name: &str,
        token: impl FnOnce(ElementId) -> CommandToken,
        remove: Then,
    ) -> AnyElement {
        let id = self.remove_id(spot, name);
        let kept = self.kept.clone();
        let pressed = id.clone();
        // It is this one in this place, as the web's is: one that moves up as another goes, or comes to hold how its
        // sentence ends ([`join`]), is drawn anew, and nothing of it eases from where it stood before.
        let adding = self.draft.as_ref().is_some_and(|draft| draft.spot == spot);
        let place = match index + 1 == count && !adding {
            true => format!("last-{index}"),
            false => index.to_string(),
        };
        let mut token = token(part(&id, place));
        if let Some(focus) = self.handle(&id) {
            token = token.track_focus(&focus);
        }
        token
            .on_remove(move |_, window, cx| {
                update(&kept, window, cx, |kept| {
                    kept.refocus = Some(Refocus {
                        spot,
                        index: Some(index),
                        pressed: Some(pressed.clone()),
                    });
                });
                remove(window, cx);
            })
            .into_any_element()
    }

    /// A sentence's commands, with the one being added at its end.
    fn commands_at(&self, place: RulePlace) -> Vec<AnyElement> {
        let spot = Spot::Command(place);
        let here = || (self.commands.iter()).filter(|command| command.place == place);
        let count = here().count();
        let mut tokens: Vec<AnyElement> = here()
            .enumerate()
            .map(|(index, command)| {
                let (on, id) = (self.on_remove_command.clone(), command.id.clone());
                let exact = command.matches == CommandMatch::Exact;
                let pattern = command.pattern.clone();
                self.token(
                    spot,
                    (index, count),
                    &command.id,
                    move |id| CommandToken::new(id, pattern).exact(exact),
                    Rc::new(move |window, cx| {
                        if let Some(on) = &on {
                            on(&id, window, cx);
                        }
                    }),
                )
            })
            .collect();
        self.with_draft(spot, &mut tokens);
        tokens
    }

    /// One of the sandbox's lists, with what is being added at its end: commands one per tool.
    fn listed(&self, list: SandboxList) -> Vec<AnyElement> {
        let spot = Spot::List(list);
        let Some(sandbox) = &self.sandbox else {
            return Vec::new();
        };
        let groups = match list {
            SandboxList::Commands => sandbox_groups(&sandbox.commands),
            SandboxList::Hosts => (sandbox.hosts.iter())
                .map(|host| (host.clone(), vec![host.clone()]))
                .collect(),
        };
        let count = groups.len();
        let mut tokens: Vec<AnyElement> = (groups.into_iter())
            .enumerate()
            .map(|(index, (label, members))| {
                let on = sandbox.on_remove.clone();
                let pattern = label.clone();
                self.token(
                    spot,
                    (index, count),
                    &label,
                    move |id| CommandToken::new(id, pattern),
                    Rc::new(move |window, cx| {
                        for value in &members {
                            on(list, value, window, cx);
                        }
                    }),
                )
            })
            .collect();
        self.with_draft(spot, &mut tokens);
        tokens
    }

    /// What it holds for, as it is typed: the kit's words for a command, the sandbox's for its lists.
    fn held(&self, draft: &Draft) -> (Option<Vec<Part<String>>>, CommandMatch) {
        match draft.spot {
            Spot::Command(_) => (None, draft.matches),
            Spot::List(list) => {
                let sandbox = &self.t.sandbox;
                let (matches, typed_words, empty) = match list {
                    SandboxList::Hosts => (
                        CommandMatch::Exact,
                        &sandbox.typed.hosts,
                        &sandbox.empty.hosts,
                    ),
                    SandboxList::Commands => (
                        CommandMatch::Prefix,
                        &sandbox.typed.commands,
                        &sandbox.empty.commands,
                    ),
                };
                let typed = self.typed.trim();
                let held = if typed.is_empty() {
                    vec![Part::Words(empty.clone().into())]
                } else if matches == CommandMatch::Exact {
                    vec![Part::Words(typed_words.clone().into())]
                } else {
                    sandbox.typed_before(typed_words, format!("{typed} …"))
                };
                (Some(held), matches)
            }
        }
    }

    /// What the field being added is described by, as a screen reader reads it.
    fn described(&self, draft: &Draft) -> SharedString {
        let (held, matches) = self.held(draft);
        let note = match held {
            None => holds_words(&self.typed, matches),
            Some(parts) => (parts.into_iter())
                .map(|part| match part {
                    Part::Words(words) => words.into_owned(),
                    Part::Item(code) => code,
                })
                .collect(),
        };
        match &draft.error {
            Some(error) => format!("{note} {error}").into(),
            None => note.into(),
        }
    }

    /// Tokens, with the field for what is being added at their end where it is added there.
    fn with_draft(&self, spot: Spot, tokens: &mut Vec<AnyElement>) {
        let Some(draft) = self.draft.as_ref().filter(|draft| draft.spot == spot) else {
            return;
        };
        let label = match spot {
            Spot::List(SandboxList::Hosts) => &self.t.sandbox.field.hosts,
            Spot::List(SandboxList::Commands) => &self.t.sandbox.field.commands,
            Spot::Command(_) => &self.t.field,
        };
        let (typed_kept, enter_kept) = (self.kept.clone(), self.kept.clone());
        let submit = self.submit();
        let field = NewCommand::new(
            part(&self.id, "new"),
            NewCommandProps {
                value: self.typed.clone(),
                invalid: draft.error.is_some(),
                aria_label: Some(label.clone().into()),
            },
        )
        .described_by(self.described(draft))
        .focus_when(self.field.clone())
        .on_change(move |value, window, cx| {
            // Typing again takes the reason back: it may no longer hold.
            update(&typed_kept, window, cx, |kept| {
                kept.typed = value.clone();
                if let Some(draft) = &mut kept.draft {
                    draft.error = None;
                }
            });
        });
        // Enter in the field adds it, as its form's `submit` does.
        let form = Form::new(Rc::new(move |window, cx| submit(&enter_kept, window, cx)));
        tokens.push(Provide::new(Rc::new(form), field).into_any_element());
    }

    /// Adds what is typed, or says why not.
    fn submit(&self) -> Submit {
        let (on_add, sandbox) = (self.on_add_command.clone(), self.sandbox.clone());
        let type_first: SharedString = self.t.type_first.clone().into();
        Rc::new(move |kept, window, cx| {
            let Some(draft) = kept.read(cx).draft.clone() else {
                return;
            };
            let pattern: SharedString = kept.read(cx).typed.trim().to_owned().into();
            let problem = if pattern.is_empty() {
                Some(type_first.clone())
            } else {
                match draft.spot {
                    Spot::List(list) => (sandbox.as_ref())
                        .and_then(|sandbox| (sandbox.on_add)(list, &pattern, window, cx)),
                    Spot::Command(place) => on_add
                        .as_ref()
                        .and_then(|on| on(place, &pattern, draft.matches, window, cx)),
                }
            };
            match problem {
                Some(problem) => update(kept, window, cx, |kept| {
                    if let Some(draft) = &mut kept.draft {
                        draft.error = Some(problem);
                    }
                }),
                None => leave(kept, window, cx),
            }
        })
    }

    /// The + at a sentence's end, unless one is being added there.
    fn adding(&self, spot: Spot) -> Option<AnyElement> {
        if self.draft.as_ref().is_some_and(|draft| draft.spot == spot) {
            return None;
        }
        let t = &self.t;
        let label = match spot {
            Spot::List(SandboxList::Hosts) => &t.sandbox.add.hosts,
            Spot::List(SandboxList::Commands) => &t.sandbox.add.commands,
            Spot::Command(RulePlace::Never) => &t.add.never,
            Spot::Command(RulePlace::Ask) => &t.add.ask,
            Spot::Command(_) => &t.add.allow,
        };
        let kept = self.kept.clone();
        Some(
            match self.handle(&self.add_id(spot)) {
                Some(focus) => {
                    AddCommand::new(self.add_id(spot), label.clone()).track_focus(&focus)
                }
                None => AddCommand::new(self.add_id(spot), label.clone()),
            }
            .on_click(move |_, window, cx| {
                update(&kept, window, cx, |kept| {
                    kept.typed = SharedString::default();
                    kept.draft = Some(Draft {
                        spot,
                        matches: CommandMatch::Prefix,
                        error: None,
                    });
                    kept.field.set(true);
                });
            })
            .into_any_element(),
        )
    }

    fn end(&self, before: Vec<Item>, spot: Spot) -> Vec<Item> {
        let mut end = before;
        end.extend(self.adding(spot).map(Item::Drawn));
        end
    }

    /// How a sentence of commands ends: its full stop, and its +.
    fn ending(&self, place: RulePlace) -> Vec<Item> {
        self.end(
            vec![Item::Words(self.t.stop.clone().into())],
            Spot::Command(place),
        )
    }

    fn hint(&self, spot: Spot) -> Option<AnyElement> {
        let draft = self.draft.as_ref().filter(|draft| draft.spot == spot)?;
        let (held, matches) = self.held(draft);
        let mut hint = NewCommandHint::new(
            part(&self.id, "hint"),
            NewCommandHintProps {
                pattern: self.typed.clone(),
                matches: Some(matches),
                error: draft.error.clone(),
                error_id: None,
                note_id: None,
            },
        );
        if let Some(held) = held {
            hint = hint.held(held);
        } else {
            let kept = self.kept.clone();
            hint = hint.on_match_change(move |matches, window, cx| {
                update(&kept, window, cx, |kept| {
                    if let Some(draft) = &mut kept.draft {
                        draft.matches = matches;
                        draft.error = None;
                    }
                    // Back to the field once the choice has closed, to go on typing.
                    kept.field.set(true);
                });
            });
        }
        Some(hint.into_any_element())
    }

    /// The sentence with the + alone, where it names nothing.
    fn with_add(&self, clause: Clause, words: &str, spot: Spot) -> Clause {
        let clause = clause.words(words.to_owned());
        match self.adding(spot) {
            Some(add) => clause.inline(add),
            None => clause,
        }
    }

    fn clause(&self, name: &str, label: &str, rank: u8) -> Clause {
        Clause::new(part(&self.id, format!("clause-{name}")), label.to_owned()).heading_level(rank)
    }

    fn hinted(&self, clause: Clause, spot: Spot) -> Clause {
        match self.hint(spot) {
            Some(hint) => clause.below(hint),
            None => clause,
        }
    }
}

impl RenderOnce for ProjectRules {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.screens.project_rules(device().this);
        let id = self.id.clone();
        let kept = window.use_keyed_state(part(&id, "kept"), cx, |_, _| Kept::default());
        let (draft, typed, field) = {
            let kept = kept.read(cx);
            (kept.draft.clone(), kept.typed.clone(), kept.field.clone())
        };
        let page = Page {
            id: id.clone(),
            t,
            mode: self.mode,
            kinds: self.kinds,
            commands: self.commands,
            sandbox: self.sandbox,
            on_kind: self.on_kind,
            on_remove_command: self.on_remove_command,
            on_add_command: self.on_add_command,
            kept: kept.clone(),
            draft,
            typed,
            field,
            handles: HashMap::new(),
        };
        let kept_handles = window.use_keyed_state(part(&id, "handles"), cx, |_, _| {
            HashMap::<ElementId, FocusHandle>::new()
        });
        let ids = page.focused_parts();
        kept_handles.update(cx, |kept, cx| {
            for id in &ids {
                kept.entry(id.clone()).or_insert_with(|| cx.focus_handle());
            }
        });
        let page = Page {
            handles: kept_handles.read(cx).clone(),
            ..page
        };
        refocus(&page, window, cx);
        let t = &page.t;
        let rank = self.heading_level;
        let sub = rank.min(5) + 1;
        let level = |rank: u8| match rank {
            1 => HeadingLevel::H1,
            2 => HeadingLevel::H2,
            3 => HeadingLevel::H3,
            4 => HeadingLevel::H4,
            5 => HeadingLevel::H5,
            _ => HeadingLevel::H6,
        };
        let titles = |titled: bool| {
            titled.then(|| {
                el(&STYLES, "headText")
                    .child(el(&STYLES, "title").styling(Heading::new(
                        part(&id, "title"),
                        level(rank),
                        t.title.clone(),
                    )))
                    .child(el(&STYLES, "lede").tag("p").text(t.lede(&self.project)))
            })
        };
        let off = self.allow_all.then(|| SharedString::from(t.off.clone()));
        let with_off = |clause: Clause| match &off {
            Some(off) => clause.off(off.clone()),
            None => clause,
        };

        let mut root = el(&STYLES, "rules");
        if let Some(model) = self.what_asks {
            let w = &words().kit.screens.what_asks;
            let yours = {
                let never = page.commands_at(RulePlace::Never);
                let ask = page.commands_at(RulePlace::Ask);
                let has_never = !never.is_empty();
                let spot = Spot::Command(RulePlace::Never);
                let clause = page.clause("never", &t.label.never, sub);
                let clause = if has_never {
                    join(
                        clause.words(t.never.runs(&t.agents)),
                        never,
                        t,
                        &t.or,
                        Some(page.ending(RulePlace::Never)),
                    )
                } else {
                    page.with_add(clause, &t.never.none, spot)
                };
                let never_clause = page.hinted(clause, spot);
                let spot = Spot::Command(RulePlace::Ask);
                let clause = page.clause("ask", &t.label.ask, sub);
                let clause = if ask.is_empty() {
                    page.with_add(clause, &t.ask.none, spot)
                } else {
                    let who = if has_never { &t.they } else { &t.agents };
                    join(
                        clause.words(t.ask.running(who)),
                        ask,
                        t,
                        &t.or,
                        Some(page.ending(RulePlace::Ask)),
                    )
                };
                Charter::new(part(&id, "yours"))
                    .clause(never_clause)
                    .clause(page.hinted(clause, spot))
            };
            let mut section = el(&STYLES, "whatAsks").tag("section");
            if let Some(titles) = titles(self.titled) {
                section = section.child(titles);
            }
            let asks_title = |name: &'static str, title: &str| {
                el(&STYLES, "asksTitle").styling(Heading::new(
                    part(&id, name),
                    level(sub),
                    title.to_owned(),
                ))
            };
            let catches = |each: &[&'static str]| {
                let mut line = el(&STYLES, "catches").tag("span");
                for (index, one) in each.iter().enumerate() {
                    if index > 0 {
                        line = line.text(t.comma.clone());
                    }
                    let code = ["git ", "npm ", "terraform ", "~"]
                        .iter()
                        .any(|start| one.starts_with(start));
                    line = if code {
                        line.child(El::new().tag("code").text(*one))
                    } else {
                        line.text(*one)
                    };
                }
                line
            };
            let text = |name: &'static str, catches_line: El| {
                el(&STYLES, "kindText")
                    .tag("span")
                    .child(el(&STYLES, "kindName").tag("span").text(name))
                    .child(catches_line)
            };
            let row = |name: &'static str| {
                el(&STYLES, "kind")
                    .tag("li")
                    .on(div().id(part(&id, name)).role(Role::ListItem))
                    .observed()
            };
            let kinds = [AskKind::History, AskKind::Publish, AskKind::Speak].map(|kind| {
                let said = match kind {
                    AskKind::History => &w.kinds.history,
                    AskKind::Publish => &w.kinds.publish,
                    AskKind::Speak => &w.kinds.speak,
                };
                let now = model.places.get(&kind).copied().unwrap_or_default();
                let on = model.on_change.clone();
                let place = |place: AskPlace| match place {
                    AskPlace::Asks => &w.place.asks,
                    AskPlace::Never => &w.place.never,
                };
                let word = ChoiceWord::new(
                    part(&id, format!("asks-{}", said.name)),
                    ChoiceWordProps {
                        word: place(now).title.into(),
                        label: said.name.into(),
                        value: now.as_str().into(),
                        options: [AskPlace::Asks, AskPlace::Never]
                            .map(|one| ChoiceWordOption {
                                value: one.as_str().into(),
                                title: place(one).title.into(),
                                note: Some(place(one).note.into()),
                            })
                            .into(),
                        ..ChoiceWordProps::default()
                    },
                )
                .on_change(move |value, window, cx| {
                    let next = [AskPlace::Asks, AskPlace::Never]
                        .into_iter()
                        .find(|one| one.as_str() == value);
                    if let Some(next) = next {
                        on(kind, next, window, cx);
                    }
                });
                row(said.name)
                    .child(text(said.name, catches(said.catches)))
                    .element(word)
            });
            let secrets = row(w.kinds.secrets.name)
                .child(text(w.kinds.secrets.name, catches(w.kinds.secrets.catches)))
                .child(el(&STYLES, "fixedWord").tag("span").text(w.secrets));
            let more = model.on_ask_more.clone();
            section = section
                .child(asks_title("what-asks", w.title))
                .child(el(&STYLES, "asksLede").tag("p").text(w.lede))
                .child(
                    el(&STYLES, "kinds")
                        .tag("ul")
                        .on(div().id(part(&id, "kinds")).role(Role::List))
                        .observed()
                        .children(kinds)
                        .child(secrets),
                )
                .child(asks_title("your-own", w.yours))
                .element(yours)
                .child(
                    el(&STYLES, "askMore").tag("p").inline(
                        LinkButton::new(part(&id, "ask-more"), w.ask_more)
                            .on_click(move |_, window, cx| more(window, cx)),
                    ),
                );
            root = root.child(section);
        } else {
            let mut head = el(&STYLES, if self.titled { "head" } else { "head keyOnly" })
                .tag("header")
                .on(div().id(part(&id, "head")).role(Role::Banner))
                .observed();
            if let Some(titles) = titles(self.titled) {
                head = head.child(titles);
            }
            let head = head.child(el(&STYLES, "key").element(CharterKey::new()));
            let on_all = self.on_allow_all.clone();
            let switch = SettingSwitch::new(
                part(&id, "allow-all"),
                t.allow_all.title.clone(),
                self.allow_all,
                move |on, window, cx| {
                    if let Some(on_all) = &on_all {
                        on_all(on, window, cx);
                    }
                },
            )
            .note(t.allow_all.note(&self.project));
            let allow_all = el(&STYLES, "allowAll")
                .element(ControlPart::sheet().child(SettingList::new().rows(switch)));

            let always = page
                .clause("always", &t.label.always, sub)
                .fixed(true)
                .words(t.fixed.clone());

            let spot = Spot::Command(RulePlace::Never);
            let never_kinds = page.kinds_at(RulePlace::Never, false);
            let never_commands = page.commands_at(RulePlace::Never);
            let never_names = !never_kinds.is_empty() || !never_commands.is_empty();
            let clause = page.clause("never", &t.label.never, sub);
            let never = match (never_kinds.is_empty(), never_commands.is_empty()) {
                (false, false) => {
                    let clause = join(
                        clause.words(t.never.does(&t.agents)),
                        never_kinds,
                        t,
                        &t.or,
                        None,
                    )
                    .words(t.never.and_runs.clone());
                    join(
                        clause,
                        never_commands,
                        t,
                        &t.or,
                        Some(page.ending(RulePlace::Never)),
                    )
                }
                (false, true) => join(
                    clause.words(t.never.does(&t.agents)),
                    never_kinds,
                    t,
                    &t.or,
                    Some(page.ending(RulePlace::Never)),
                ),
                (true, false) => join(
                    clause.words(t.never.runs(&t.agents)),
                    never_commands,
                    t,
                    &t.or,
                    Some(page.ending(RulePlace::Never)),
                ),
                (true, true) => page.with_add(clause, &t.never.none, spot),
            };
            let never = page.hinted(never, spot);

            let spot = Spot::Command(RulePlace::Ask);
            let ask_kinds = page.kinds_at(RulePlace::Ask, true);
            let ask_commands = page.commands_at(RulePlace::Ask);
            let ask_names = !ask_kinds.is_empty() || !ask_commands.is_empty();
            let who = if never_names { &t.they } else { &t.agents };
            let clause = page.clause("ask", &t.label.ask, sub);
            let ask = match (ask_kinds.is_empty(), ask_commands.is_empty()) {
                (false, false) => {
                    let clause = join(clause.words(t.ask.before(who)), ask_kinds, t, &t.or, None)
                        .words(t.ask.and_running.clone());
                    join(
                        clause,
                        ask_commands,
                        t,
                        &t.or,
                        Some(page.ending(RulePlace::Ask)),
                    )
                }
                (false, true) => join(
                    clause.words(t.ask.before(who)),
                    ask_kinds,
                    t,
                    &t.or,
                    Some(page.ending(RulePlace::Ask)),
                ),
                (true, false) => join(
                    clause.words(t.ask.running(who)),
                    ask_commands,
                    t,
                    &t.or,
                    Some(page.ending(RulePlace::Ask)),
                ),
                (true, true) => page.with_add(clause, &t.ask.none, spot),
            };
            let ask = with_off(page.hinted(ask, spot));

            let spot = Spot::Command(RulePlace::Allow);
            let mut go_ahead = page.kinds_at(RulePlace::Allow, true);
            go_ahead.extend(page.commands_at(RulePlace::Allow));
            let clause = page.clause("allow", &t.label.allow, sub);
            let allow = if go_ahead.is_empty() {
                page.with_add(clause, &t.allow.none, spot)
            } else {
                let who = if never_names || ask_names {
                    &t.they
                } else {
                    &t.agents
                };
                join(
                    clause.words(t.allow.with(who)),
                    go_ahead,
                    t,
                    &t.and,
                    Some(page.ending(RulePlace::Allow)),
                )
            };
            let allow = with_off(page.hinted(allow, spot));

            let rest_kinds = page.kinds_at(RulePlace::Rest, true);
            let clause = page.clause("rest", &t.label.rest, sub);
            let clause = if rest_kinds.is_empty() {
                clause.words(t.rest.alone.clone())
            } else {
                join(
                    clause.words(t.rest.like.clone()),
                    rest_kinds,
                    t,
                    &t.and,
                    None,
                )
            };
            let (word, _, _, after) = page.mode_words();
            let modes = |mode: PermissionPolicy| match mode {
                PermissionPolicy::Rules => &t.rest.mode.rules,
                PermissionPolicy::Coordinator => &t.rest.mode.coordinator,
                PermissionPolicy::Ask | PermissionPolicy::AllowAll => &t.rest.mode.ask,
            };
            let on_mode = self.on_mode.clone();
            let mode = ChoiceWord::new(
                part(&id, "mode"),
                ChoiceWordProps {
                    word: word.to_owned().into(),
                    label: t.rest.label.clone().into(),
                    value: page.mode.as_str().into(),
                    options: MODES
                        .map(|one| ChoiceWordOption {
                            value: one.as_str().into(),
                            title: modes(one).title.clone().into(),
                            note: Some(modes(one).note.clone().into()),
                        })
                        .into(),
                    ..ChoiceWordProps::default()
                },
            )
            .on_change(move |value, window, cx| {
                let next = MODES.into_iter().find(|one| one.as_str() == value);
                if let (Some(next), Some(on)) = (next, &on_mode) {
                    on(next, window, cx);
                }
            });
            let rest = with_off(
                clause
                    .words(t.rest.colon.clone())
                    .inline(mode)
                    .words(format!("{} {after}", t.stop)),
            );

            let charter = Charter::new(part(&id, "charter"))
                .clause(always)
                .clause(never)
                .clause(ask)
                .clause(allow)
                .clause(rest);
            root = root.child(head).child(allow_all).element(charter);
        }

        // The sandbox and what went lately, under them.
        let mut under = Charter::new(part(&id, "under"));
        if let Some(sandbox) = &page.sandbox {
            let mut clause = page.clause("sandbox", &t.label.sandbox, sub);
            let outside = page.listed(SandboxList::Commands);
            let reached = page.listed(SandboxList::Hosts);
            // Hosts go in only while the rules let the rest through: with everything allowed, or allowed as the rest.
            let held = !self.allow_all && page.mode != PermissionPolicy::Rules;
            let spot = Spot::List(SandboxList::Commands);
            if outside.is_empty() {
                clause = page.with_add(clause, &t.sandbox.no_commands, spot);
            } else {
                let any_way = sandbox_groups(&sandbox.commands)
                    .iter()
                    .any(|(_, members)| members.len() > 1);
                let mut words = t.sandbox.outside.clone();
                if any_way {
                    words.push_str(&t.sandbox.any_way);
                }
                words.push_str(&t.stop);
                clause = join(
                    clause.words(t.sandbox.runs.clone()),
                    outside,
                    t,
                    &t.and,
                    Some(page.end(vec![Item::Words(words.into())], spot)),
                );
            }
            let spot = Spot::List(SandboxList::Hosts);
            if reached.is_empty() {
                clause = page.with_add(clause, &t.sandbox.no_hosts, spot);
            } else {
                let mut words = t.sandbox.without_asking.clone();
                if held {
                    words.push_str(&t.sandbox.once);
                }
                words.push_str(&t.stop);
                clause = join(
                    clause.words(t.sandbox.reach.clone()),
                    reached,
                    t,
                    &t.and,
                    Some(page.end(vec![Item::Words(words.into())], spot)),
                );
            }
            clause = clause.words(t.sandbox.holds.clone());
            let hints: Vec<AnyElement> = [SandboxList::Commands, SandboxList::Hosts]
                .into_iter()
                .filter_map(|list| page.hint(Spot::List(list)))
                .collect();
            if !hints.is_empty() {
                clause = clause.below(div().flex().flex_col().children(hints));
            }
            under = under.clause(clause);
        }
        if let Some(tally) = &self.tally {
            let mut clause = page.clause("tally", &t.label.tally, sub);
            if tally.is_empty() {
                clause = clause.words(t.tally.none.clone());
            }
            for each in tally {
                let kind = KINDS
                    .into_iter()
                    .find(|kind| kind.as_str() == each.kind.as_ref());
                let name = match kind {
                    Some(kind) => &kind_words(t, kind).name,
                    None => match each.kind.as_ref() {
                        "unclear" => &t.tally.names.unclear,
                        "command" => &t.tally.names.command,
                        "credentials" => &t.tally.names.credentials,
                        "code-host" => &t.tally.names.code_host,
                        "reader" => &t.tally.names.reader,
                        _ => &t.tally.names.other,
                    },
                };
                let mut said = Vec::new();
                if each.asked > 0 {
                    said.push(t.tally.asked(each.asked.into(), each.allowed.into()));
                }
                if each.refused > 0 {
                    said.push(
                        t.tally
                            .refused(each.refused.into(), each.worked_around.into()),
                    );
                }
                let said: Vec<&str> = said.iter().map(String::as_str).collect();
                clause = clause.inline(
                    el(&STYLES, "tallyLine")
                        .tag("span")
                        .text(t.tally.line(name, &said)),
                );
            }
            under = under.clause(clause);
        }

        let close = kept.clone();
        root.child(El::new().element(under))
            .on(div().id(id.clone()).on_key_down(move |event, window, cx| {
                if event.keystroke.key == "escape" && close.read(cx).draft.is_some() {
                    cx.stop_propagation();
                    leave(&close, window, cx);
                }
            }))
    }
}

/// Moves focus where a change asked, once the page has it.
fn refocus(page: &Page, window: &mut Window, cx: &mut App) {
    if let Some(kind) = page.kept.read(cx).moved {
        page.kept.update(cx, |kept, _| kept.moved = None);
        if let Some(focus) = page.handle(&page.kind_id(kind)) {
            focus_as_drawn(&focus, window, cx);
        }
    }
    let Some(to) = page.kept.read(cx).refocus.clone() else {
        return;
    };
    let ids: Vec<ElementId> = (page.names(to.spot).iter())
        .map(|name| page.remove_id(to.spot, name))
        .collect();
    // The one pressed is still there: the change isn't on the page yet.
    if to
        .pressed
        .as_ref()
        .is_some_and(|pressed| ids.contains(pressed))
    {
        return;
    }
    page.kept.update(cx, |kept, _| kept.refocus = None);
    let next = to
        .index
        .and_then(|index| ids.get(index.min(ids.len().saturating_sub(1))));
    let id = next.cloned().unwrap_or_else(|| page.add_id(to.spot));
    if let Some(focus) = page.handle(&id) {
        focus_as_drawn(&focus, window, cx);
    }
}
