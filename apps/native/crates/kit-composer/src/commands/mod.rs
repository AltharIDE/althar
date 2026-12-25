//! `composer/Commands`: the composer's commands and what is picked into its words (`commands.ts`, `picks.ts`), and the
//! panel that lists them on the composer's top edge (`CommandPanel.tsx`).
//!
//! A command is the whole message, starting with its slash; a slash inside ordinary words means nothing. The screen
//! decides which there are and what each does; the composer lists them, says where each stands, and does the one
//! picked. A pick goes anywhere in the words, after a sign at the start of a word (`/` for the agent's skills and
//! commands), and the person goes on writing around it.
//!
//! Offsets into what is written are byte offsets of its UTF-8, as the field's caret is.

use std::rc::Rc;

use althar_kit::primitives::{Reveal, Revealed};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    foundations::{Icon, IconName},
    observe::Observe as _,
};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, MouseButton, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/Commands/CommandPanel.module.css");

type Run = Rc<dyn Fn(&str, &mut Window, &mut App)>;
/// What Enter does with a command's words, in a few words.
pub type Action = Rc<dyn Fn(&str) -> Option<SharedString>>;
/// Rows in a run under one heading, or none, each with its place in the list.
type Runs = Vec<(Option<SharedString>, Vec<(usize, CommandRow)>)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// One of what a command takes, listed to pick from: /goal's pause, a model.
#[derive(Clone, Default)]
pub struct CommandOption {
    /// What is typed for it, one word: pause, opus-5.5.
    pub name: SharedString,
    /// What it is called, where that isn't its typed name: Opus 5.5. Typing finds it by this too.
    pub label: Option<SharedString>,
    /// What it does or is, quieter after it.
    pub does: Option<SharedString>,
    pub icon: Option<IconName>,
    /// Where it stands now, at its row's end: Current.
    pub now: Option<SharedString>,
    /// Done as it is picked.
    pub run: Option<Then>,
    /// Or its words go in the field after the command's name, to go on from.
    pub fill: Option<SharedString>,
}

/// What a command acts on, as it stands, at the head of its panel once it is picked: the goal itself.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CommandDetail {
    pub title: SharedString,
    pub now: Option<SharedString>,
    pub body: Option<SharedString>,
    pub note: Option<SharedString>,
}

/// A command of the composer's.
#[derive(Clone)]
pub struct ComposerCommand {
    /// What is typed after the slash, one word: goal.
    pub name: SharedString,
    /// What it does, in a few words.
    pub does: SharedString,
    pub icon: IconName,
    /// Where it stands now, at its row's end.
    pub now: Option<SharedString>,
    /// Why it can't be done here, said where its state would be; it is listed, and nothing is done.
    pub unavailable: Option<SharedString>,
    /// What it takes after its name, written ahead of the caret once it is picked.
    pub takes: Option<SharedString>,
    /// What it takes, to pick from: narrowed by what is typed after its name.
    pub options: Vec<CommandOption>,
    pub detail: Option<CommandDetail>,
    /// What Enter does with the words after its name, in a few words; none while they make nothing to do.
    pub action: Option<Action>,
    /// Does it, with the words after its name, trimmed.
    pub run: Run,
}

impl ComposerCommand {
    pub fn new(
        name: impl Into<SharedString>,
        does: impl Into<SharedString>,
        icon: IconName,
        run: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> ComposerCommand {
        ComposerCommand {
            name: name.into(),
            does: does.into(),
            icon,
            now: None,
            unavailable: None,
            takes: None,
            options: Vec::new(),
            detail: None,
            action: None,
            run: Rc::new(run),
        }
    }
}

/// Whether a command is done the moment it is picked: it takes nothing.
pub fn done_as_picked(command: &ComposerCommand) -> bool {
    command.takes.is_none() && command.options.is_empty()
}

/// What the words in the composer say of its commands.
#[derive(Clone)]
pub enum CommandState {
    None,
    /// A slash and the start of a name: the commands it could be, those it starts first.
    Finding {
        query: String,
        matches: Vec<ComposerCommand>,
    },
    /// A name none of them has: what is written goes as words.
    Unknown,
    Picked(Box<Picked>),
}

/// A command picked, and what its words make of it.
#[derive(Clone)]
pub struct Picked {
    pub command: ComposerCommand,
    /// The words after its name, as typed.
    pub words: String,
    /// What it takes that the words could still be.
    pub options: Vec<CommandOption>,
    /// The option the words are, whole.
    pub exact: Option<CommandOption>,
    /// What Enter does with the words, where they make something to do.
    pub action: Option<SharedString>,
}

impl CommandState {
    pub fn kind(&self) -> &'static str {
        match self {
            CommandState::None => "none",
            CommandState::Finding { .. } => "finding",
            CommandState::Unknown => "unknown",
            CommandState::Picked(_) => "picked",
        }
    }
}

/// What the words in the composer say of its commands (`/^\/(\S*)(\s?)([\s\S]*)$/`).
pub fn command_state(value: &str, commands: &[ComposerCommand]) -> CommandState {
    let Some(rest) = value.strip_prefix('/') else {
        return CommandState::None;
    };
    if commands.is_empty() {
        return CommandState::None;
    }
    let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = rest[..name_end].to_lowercase();
    let after = &rest[name_end..];
    let Some(space) = after.chars().next() else {
        let starts: Vec<_> = commands
            .iter()
            .filter(|one| one.name.starts_with(name.as_str()))
            .cloned()
            .collect();
        let within: Vec<_> = commands
            .iter()
            .filter(|one| {
                !one.name.starts_with(name.as_str())
                    && !name.is_empty()
                    && (one.name.contains(name.as_str()) || one.does.to_lowercase().contains(&name))
            })
            .cloned()
            .collect();
        let matches: Vec<_> = starts.into_iter().chain(within).collect();
        return match matches.is_empty() {
            true => CommandState::Unknown,
            false => CommandState::Finding {
                query: name,
                matches,
            },
        };
    };
    let words = after[space.len_utf8()..].to_string();
    let Some(command) = commands.iter().find(|one| one.name.as_ref() == name) else {
        return CommandState::Unknown;
    };
    let asked = words.trim().to_lowercase();
    let options: Vec<_> = command
        .options
        .iter()
        .filter(|one| {
            asked.is_empty()
                || one.name.starts_with(asked.as_str())
                || one
                    .label
                    .as_ref()
                    .is_some_and(|label| label.to_lowercase().contains(&asked))
        })
        .cloned()
        .collect();
    let exact = command
        .options
        .iter()
        .find(|one| one.name.as_ref() == asked)
        .cloned();
    // One that takes nothing does what it says; one that takes something, what its words make of it.
    let action = match &command.action {
        Some(action) => action(words.trim()),
        None => done_as_picked(command).then(|| command.does.clone()),
    };
    CommandState::Picked(Box::new(Picked {
        command: command.clone(),
        words,
        options,
        exact,
        action: command.unavailable.is_none().then_some(action).flatten(),
    }))
}

/// Something that can be picked into the words.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ComposerPick {
    /// What is written for it after its sign, one word: review, docs:search.
    pub name: SharedString,
    /// What it does or is, in a line, quieter after it.
    pub does: Option<SharedString>,
    /// The list it is under, as its heading says.
    pub group: SharedString,
    pub icon: Option<IconName>,
}

/// What a sign picks from: `/` the agent's skills and commands.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PickSource {
    pub sign: SharedString,
    pub picks: Vec<ComposerPick>,
    /// A line under the lists, where what they hold needs saying.
    pub note: Option<SharedString>,
}

/// The word the caret is in, as a pick being typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Picking {
    pub source: PickSource,
    /// What is typed after the sign, to the caret.
    pub query: String,
    /// Where the word starts, at its sign, and ends.
    pub start: usize,
    pub end: usize,
    /// The picks it could be, by name, those whose names start with it first.
    pub matches: Vec<ComposerPick>,
}

/// What the word the caret is in says of what can be picked: nothing where the caret is elsewhere, a selection is made
/// (`caret` none), or nothing could be it.
pub fn pick_state(value: &str, caret: Option<usize>, sources: &[PickSource]) -> Option<Picking> {
    let caret = caret?.min(value.len());
    if sources.is_empty() || !value.is_char_boundary(caret) {
        return None;
    }
    let start = value[..caret].rfind(char::is_whitespace).map_or(0, |at| {
        at + value[at..].chars().next().map_or(1, char::len_utf8)
    });
    let end = value[caret..]
        .find(char::is_whitespace)
        .map_or(value.len(), |at| caret + at);
    let source = sources
        .iter()
        .find(|one| value[start..].starts_with(one.sign.as_ref()))?;
    let from = (start + source.sign.len()).min(caret);
    let query = value[from..caret].to_lowercase();
    let matches = matching(&source.picks, &query);
    // A word none of them could be, as a path, is only words; and with nothing to pick, the sign is a letter.
    (!matches.is_empty()).then(|| Picking {
        source: source.clone(),
        query,
        start,
        end,
        matches,
    })
}

/// The picks a query could be, by their names alone: those whose names start with it first, then those with a word in
/// the name that does; grouped as given, so each list stays under its one heading.
fn matching(picks: &[ComposerPick], query: &str) -> Vec<ComposerPick> {
    let starts: Vec<&ComposerPick> = picks.iter().filter(|one| named_by(one, query)).collect();
    let within: Vec<&ComposerPick> = picks
        .iter()
        .filter(|one| {
            !named_by(one, query) && words_of(one).iter().any(|word| word.starts_with(query))
        })
        .collect();
    let mut groups: Vec<&SharedString> = Vec::new();
    for one in picks {
        if !groups.contains(&&one.group) {
            groups.push(&one.group);
        }
    }
    groups
        .into_iter()
        .flat_map(|group| {
            starts
                .iter()
                .chain(within.iter())
                .filter(move |one| &one.group == group)
                .map(|one| (*one).clone())
        })
        .collect()
}

/// Whether a pick's name starts with what is typed: what Enter takes without the keys having moved onto it.
pub fn named_by(pick: &ComposerPick, query: &str) -> bool {
    pick.name.to_lowercase().starts_with(&query.to_lowercase())
}

/// The words of a pick's name, after its first: `search` of `docs:search`, `notes` of `release-notes`.
fn words_of(pick: &ComposerPick) -> Vec<String> {
    pick.name
        .to_lowercase()
        .split([':', '-', '_', '.', '/'])
        .skip(1)
        .map(String::from)
        .collect()
}

/// The words with a pick taken in place of the word being typed, and a space after it to go on from, with where the
/// caret goes.
pub fn take_pick(value: &str, state: &Picking, pick: &ComposerPick) -> (String, usize) {
    let before = &value[..state.start];
    let after = &value[state.end..];
    let put = format!("{}{}", state.source.sign, pick.name);
    let spaced = if after.starts_with(' ') {
        after.to_string()
    } else {
        format!(" {after}")
    };
    (
        format!("{before}{put}{spaced}"),
        before.len() + put.len() + 1,
    )
}

/// Where picks stand in the words: each word that is a sign and the whole name of one of its source's picks.
pub fn picked_in(value: &str, sources: &[PickSource]) -> Vec<std::ops::Range<usize>> {
    if sources.is_empty() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut at = 0;
    for word in value.split(char::is_whitespace) {
        let start = at;
        at += word.len()
            + value[at + word.len()..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        if word.is_empty() {
            continue;
        }
        let Some(source) = sources
            .iter()
            .find(|one| word.starts_with(one.sign.as_ref()))
        else {
            continue;
        };
        let name = &word[source.sign.len()..];
        if source.picks.iter().any(|one| one.name.as_ref() == name) {
            ranges.push(start..start + word.len());
        }
    }
    ranges
}

/// A row of the panel: a command to pick, one of what it takes, what Enter does with what is written, or a pick.
#[derive(Clone)]
pub enum CommandRow {
    Command(ComposerCommand),
    Option(CommandOption),
    Action(SharedString),
    Pick {
        pick: ComposerPick,
        sign: SharedString,
    },
}

impl CommandRow {
    /// What tells one list of rows from another, so a new list starts on its first row.
    pub fn key(&self) -> String {
        match self {
            CommandRow::Command(command) => command.name.to_string(),
            CommandRow::Option(option) => option.name.to_string(),
            CommandRow::Action(_) => "enter".into(),
            CommandRow::Pick { pick, sign } => format!("{sign}{}", pick.name),
        }
    }
}

/// The rows for what is written: the commands it could be, or of the one picked what it takes, or else what Enter
/// does; then, where the word at the caret starts with a sign, the picks it could be.
pub fn command_rows(state: &CommandState, picking: Option<&Picking>) -> Vec<CommandRow> {
    let picks: Vec<CommandRow> = picking
        .map(|picking| {
            picking
                .matches
                .iter()
                .map(|pick| CommandRow::Pick {
                    pick: pick.clone(),
                    sign: picking.source.sign.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    match state {
        CommandState::Finding { matches, .. } => matches
            .iter()
            .cloned()
            .map(CommandRow::Command)
            .chain(picks)
            .collect(),
        CommandState::Picked(picked) => {
            if picked.command.unavailable.is_some() {
                Vec::new()
            } else if !picked.options.is_empty() {
                picked
                    .options
                    .iter()
                    .cloned()
                    .map(CommandRow::Option)
                    .collect()
            } else {
                picked
                    .action
                    .clone()
                    .map(CommandRow::Action)
                    .into_iter()
                    .collect()
            }
        }
        _ => picks,
    }
}

type OnRow = Rc<dyn Fn(CommandRow, &mut Window, &mut App)>;
type OnActive = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The composer's commands, on its top edge as dictation's tray is, while a slash starts what is written ([module
/// docs](self)). The field keeps the focus and the keys (a combobox over this list): the rows only answer the pointer.
#[derive(IntoElement)]
pub struct CommandPanel {
    id: ElementId,
    state: CommandState,
    rows: Vec<CommandRow>,
    note: Option<SharedString>,
    active: usize,
    label: SharedString,
    on_pick: Option<OnRow>,
    on_active: Option<OnActive>,
}

impl CommandPanel {
    pub fn new(
        id: impl Into<ElementId>,
        state: CommandState,
        rows: Vec<CommandRow>,
        label: impl Into<SharedString>,
    ) -> CommandPanel {
        CommandPanel {
            id: id.into(),
            state,
            rows,
            note: None,
            active: 0,
            label: label.into(),
            on_pick: None,
            on_active: None,
        }
    }

    /// A line at its foot, about the picks listed.
    pub fn note(mut self, note: Option<SharedString>) -> CommandPanel {
        self.note = note;
        self
    }

    /// The row the keys are on.
    pub fn active(mut self, active: usize) -> CommandPanel {
        self.active = active;
        self
    }

    pub fn on_pick(
        mut self,
        on: impl Fn(CommandRow, &mut Window, &mut App) + 'static,
    ) -> CommandPanel {
        self.on_pick = Some(Rc::new(on));
        self
    }

    pub fn on_active(
        mut self,
        on: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> CommandPanel {
        self.on_active = Some(Rc::new(on));
        self
    }
}

/// The rows in runs, each under the heading its picks share, or none, each row with its place in the list.
fn runs_of(rows: &[CommandRow]) -> Runs {
    let mut runs: Runs = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let heading = match row {
            CommandRow::Pick { pick, .. } => Some(pick.group.clone()),
            _ => None,
        };
        match runs.last_mut() {
            Some((last, run)) if *last == heading => run.push((index, row.clone())),
            _ => runs.push((heading, vec![(index, row.clone())])),
        }
    }
    runs
}

fn tile(icon: IconName) -> El {
    el(&STYLES, "tile")
        .tag("span")
        .child(El::new().tag("svg").styling(Icon::new(icon).size(13.)))
}

fn now(words: Option<SharedString>) -> Option<El> {
    words.map(|words| el(&STYLES, "now").tag("span").text(words))
}

/// A row's name, as a browser reads it from what it holds: its words, spaced.
fn row_name(row: &CommandRow) -> SharedString {
    let words: Vec<String> = match row {
        CommandRow::Pick { pick, sign } => vec![
            format!("{sign}{}", pick.name),
            pick.does.clone().unwrap_or_default().to_string(),
        ],
        CommandRow::Action(label) => vec![label.to_string()],
        CommandRow::Option(option) => vec![
            option
                .label
                .clone()
                .unwrap_or(option.name.clone())
                .to_string(),
            option.does.clone().unwrap_or_default().to_string(),
            option.now.clone().unwrap_or_default().to_string(),
        ],
        CommandRow::Command(command) => vec![
            format!("/{}", command.name),
            command.does.to_string(),
            command
                .unavailable
                .clone()
                .or(command.now.clone())
                .unwrap_or_default()
                .to_string(),
        ],
    };
    words
        .into_iter()
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .into()
}

/// What a row is known by from frame to frame (the web's `keyOf`): a pick by its name, so one that takes another's place
/// under a press isn't picked by it.
fn known_by(row: &CommandRow, index: usize) -> String {
    match row {
        CommandRow::Command(command) => format!("/{}:{index}", command.name),
        CommandRow::Option(option) => format!("option:{}", option.name),
        CommandRow::Pick { pick, .. } => format!("pick:{}:{}", pick.group, pick.name),
        CommandRow::Action(_) => "action".to_owned(),
    }
}

/// A row's insides, as `Row` draws them.
fn row_parts(row: &CommandRow) -> Vec<El> {
    match row {
        CommandRow::Pick { pick, sign } => vec![
            tile(pick.icon.unwrap_or(IconName::Tool)),
            el(&STYLES, "name pickName")
                .tag("span")
                .attr("title", format!("{sign}{}", pick.name))
                .text(format!("{sign}{}", pick.name)),
            el(&STYLES, "does")
                .tag("span")
                .when_some(pick.does.clone(), |does, words| does.attr("title", words))
                .text(pick.does.clone().unwrap_or_default()),
        ],
        CommandRow::Action(label) => vec![
            tile(IconName::Up),
            el(&STYLES, "act").tag("span").text(label.clone()),
        ],
        CommandRow::Option(option) => {
            // Without a mark of its own, its place is kept, so its name lines up with the others'.
            let mark = match option.icon {
                None => El::new().tag("span"),
                Some(icon) => tile(icon),
            };
            let name = match &option.label {
                None => el(&STYLES, "name").tag("span").text(option.name.clone()),
                Some(label) => el(&STYLES, "label").tag("span").text(label.clone()),
            };
            let mut parts = vec![
                mark,
                name,
                el(&STYLES, "does")
                    .tag("span")
                    .text(option.does.clone().unwrap_or_default()),
            ];
            parts.extend(now(option.now.clone()));
            parts
        }
        CommandRow::Command(command) => {
            let mut parts = vec![
                tile(command.icon),
                el(&STYLES, "name")
                    .tag("span")
                    .text(format!("/{}", command.name)),
                el(&STYLES, "does").tag("span").text(command.does.clone()),
            ];
            parts.extend(now(command.unavailable.clone().or(command.now.clone())));
            parts
        }
    }
}

impl RenderOnce for CommandPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let reveal = window
            .use_keyed_state((id.clone(), "reveal"), cx, |_, _| Reveal::default())
            .read(cx)
            .clone();
        reveal.follow(self.active);
        let picked = match &self.state {
            CommandState::Picked(picked) => Some(picked.command.clone()),
            _ => None,
        };
        let head = picked.as_ref().map(|command| match &command.detail {
            Some(detail) => el(&STYLES, "detail")
                .child(
                    el(&STYLES, "top")
                        .child(
                            el(&STYLES, "title")
                                .tag("span")
                                .child(
                                    El::new()
                                        .tag("svg")
                                        .styling(Icon::new(command.icon).size(13.)),
                                )
                                .text(detail.title.clone()),
                        )
                        .when_some(
                            command.unavailable.clone().or(detail.now.clone()),
                            |top, now| top.child(el(&STYLES, "now").tag("span").text(now)),
                        ),
                )
                .when_some(detail.body.clone(), |detail, body| {
                    detail.child(el(&STYLES, "body").tag("p").text(body))
                })
                .when_some(detail.note.clone(), |detail, note| {
                    detail.child(el(&STYLES, "note").tag("p").text(note))
                }),
            None => el(&STYLES, "head")
                .child(
                    el(&STYLES, "title")
                        .tag("span")
                        .child(
                            El::new()
                                .tag("svg")
                                .styling(Icon::new(command.icon).size(13.)),
                        )
                        .text(format!("/{}", command.name)),
                )
                .child(el(&STYLES, "does").tag("span").text(command.does.clone()))
                .when_some(
                    command.unavailable.clone().or(command.now.clone()),
                    |head, now| head.child(el(&STYLES, "now").tag("span").text(now)),
                ),
        });
        let has_picks = self
            .rows
            .iter()
            .any(|row| matches!(row, CommandRow::Pick { .. }));
        let list = (!self.rows.is_empty()).then(|| {
            let (on_pick, on_active, active) =
                (self.on_pick.clone(), self.on_active.clone(), self.active);
            let make_row = |index: usize, row: CommandRow| {
                let disabled =
                    matches!(&row, CommandRow::Command(command) if command.unavailable.is_some());
                let reveal = reveal.clone();
                let (pick, move_to, taken) = (on_pick.clone(), on_active.clone(), row.clone());
                el(&STYLES, "row")
                    .attr(
                        "aria-selected",
                        if index == active { "true" } else { "false" },
                    )
                    .when(disabled, |row| row.attr("aria-disabled", "true"))
                    .on(div()
                        .id((id.clone(), known_by(&row, index)))
                        .role(Role::ListBoxOption)
                        .aria_label(row_name(&row))
                        .aria_selected(index == active)
                        // A press picks it; the field keeps the focus and the keys.
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_mouse_move(move |_, window, cx| {
                            if index != active
                                && let Some(on) = &move_to
                            {
                                on(index, window, cx);
                            }
                        })
                        .on_click(move |_, window, cx| {
                            if let Some(on) = &pick {
                                on(taken.clone(), window, cx);
                            }
                        }))
                    .finish(move |row| {
                        let row = row
                            .aria(Aria {
                                disabled,
                                active: index == active,
                                ..Aria::default()
                            })
                            .observe();
                        Revealed::new(row, index == active, &reveal).into_any_element()
                    })
                    .children(row_parts(&row))
            };
            let mut list = el(&STYLES, "list")
                .when(picked.is_some(), |list| list.class(&STYLES, "under"))
                .on(div()
                    .id((id.clone(), "list"))
                    .role(Role::ListBox)
                    .aria_label(self.label.clone()))
                .observed();
            for (heading, run) in runs_of(&self.rows) {
                let first = run.first().map_or(0, |(index, _)| *index);
                let rows: Vec<El> = run
                    .into_iter()
                    .map(|(index, row)| make_row(index, row))
                    .collect();
                list = match heading {
                    None => list.children(rows),
                    Some(heading) => list.child(
                        el(&STYLES, "group")
                            .when(first > 0, |group| group.class(&STYLES, "later"))
                            .on(div()
                                .id((id.clone(), format!("group-{heading}")))
                                .role(Role::Group)
                                .aria_label(heading.clone()))
                            .observed()
                            .child(
                                el(&STYLES, "heading")
                                    .attr("role", "presentation")
                                    .text(heading),
                            )
                            .children(rows),
                    ),
                };
            }
            list
        });
        el(&STYLES, "panel")
            .attr("data-commands", "")
            .on(div()
                .id(id.clone())
                .overflow_y_scroll()
                .track_scroll(reveal.scroll()))
            .when_some(head, |panel, head| panel.child(head))
            .when_some(list, |panel, list| panel.child(list))
            .when_some(self.note.filter(|_| has_picks), |panel, note| {
                panel.child(el(&STYLES, "foot").tag("p").text(note))
            })
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/Commands/picks.test.tsx`, what a sign at the start of a word picks; and what the
    //! words say of the commands.

    use super::*;

    fn pick(name: &str, group: &str) -> ComposerPick {
        ComposerPick {
            name: name.to_string().into(),
            group: group.to_string().into(),
            ..ComposerPick::default()
        }
    }

    fn source() -> PickSource {
        PickSource {
            sign: "/".into(),
            picks: vec![
                pick("review", "Skills"),
                pick("release-notes", "Skills"),
                ComposerPick {
                    does: Some("Search the docs".into()),
                    ..pick("docs:search", "Skills")
                },
                pick("init", "Agent’s commands"),
            ],
            note: None,
        }
    }

    /// Picks come as the agent says what it has: a press that began on one picks it or nothing, never the one that took its
    /// place meanwhile.
    #[test]
    fn a_press_picks_the_row_it_began_on_or_none() {
        use crate::harness::{app, click, frame, open, with_role};
        use gpui_kit::{Modifiers, accesskit};
        use std::cell::RefCell;

        let rows: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(vec!["review", "init"]));
        let picked: Rc<RefCell<Vec<String>>> = Rc::default();
        let (drawn, hears) = (rows.clone(), picked.clone());
        let app = Box::leak(Box::new(app()));
        let cx = open(app, move |_, _| {
            let hears = hears.clone();
            let rows = (drawn.borrow().iter())
                .map(|name| CommandRow::Pick {
                    pick: pick(name, "Skills"),
                    sign: "/".into(),
                })
                .collect();
            CommandPanel::new("panel", CommandState::None, rows, "Skills")
                .on_pick(move |row, _, _| hears.borrow_mut().push(row.key()))
                .into_any_element()
        });
        let second = with_role(accesskit::Role::ListBoxOption, cx)[1]
            .bounds
            .center();
        cx.simulate_mouse_down(second, MouseButton::Left, Modifiers::none());
        rows.borrow_mut().insert(0, "release-notes");
        frame(cx);
        cx.simulate_mouse_up(second, MouseButton::Left, Modifiers::none());
        assert!(picked.borrow().is_empty(), "{:?}", picked.borrow());
        click(second, cx);
        assert_eq!(*picked.borrow(), ["/review"]);
    }

    fn names(state: Option<Picking>) -> Vec<String> {
        state
            .map(|state| {
                state
                    .matches
                    .iter()
                    .map(|one| one.name.to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn it_is_found_from_the_word_the_caret_is_in_names_that_start_with_it_first() {
        let value = "Before you push, run /re and go";
        let state = pick_state(value, value.find(" and"), &[source()]).unwrap();
        assert_eq!(names(Some(state.clone())), ["review", "release-notes"]);
        assert_eq!(
            (state.start, state.end),
            (value.find("/re").unwrap(), value.find(" and").unwrap())
        );
    }

    #[test]
    fn each_list_stays_together_under_its_one_heading() {
        let sources = [PickSource {
            sign: "/".into(),
            picks: vec![
                pick("init", "Agent’s commands"),
                pick("review", "Skills"),
                pick("rename", "Agent’s commands"),
            ],
            note: None,
        }];
        assert_eq!(
            names(pick_state("/", Some(1), &sources)),
            ["init", "rename", "review"]
        );
    }

    #[test]
    fn it_is_found_by_a_word_of_its_name_never_by_what_it_does() {
        assert_eq!(
            names(pick_state("/docs", Some(5), &[source()])),
            ["docs:search"]
        );
        assert_eq!(
            names(pick_state("/search", Some(7), &[source()])),
            ["docs:search"]
        );
        assert!(pick_state("/notes", Some(6), &[source()]).is_some());
        assert!(pick_state("/the", Some(4), &[source()]).is_none());
    }

    #[test]
    fn it_is_nothing_inside_a_word_after_it_with_a_selection_or_where_nothing_could_be_it() {
        assert!(pick_state("and/or", Some(6), &[source()]).is_none());
        assert!(pick_state("/review ", Some(8), &[source()]).is_none());
        assert!(pick_state("/review", None, &[source()]).is_none());
        assert!(pick_state("/usr/local", Some(10), &[source()]).is_none());
        let empty = PickSource {
            sign: "/".into(),
            ..PickSource::default()
        };
        assert!(pick_state("/", Some(1), &[empty]).is_none());
    }

    #[test]
    fn it_is_taken_in_place_of_the_word_with_one_space_after_it() {
        let value = "run /revi and go";
        let state = pick_state(value, Some(7), &[source()]).unwrap();
        assert_eq!(
            take_pick(value, &state, &pick("review", "Skills")),
            ("run /review and go".into(), 12)
        );
        let at_end = pick_state("run /re", Some(7), &[source()]).unwrap();
        assert_eq!(
            take_pick("run /re", &at_end, &pick("review", "Skills")),
            ("run /review ".into(), 12)
        );
    }

    #[test]
    fn it_is_a_chip_only_where_the_word_is_a_sign_and_a_whole_name() {
        let value = "/review it, then /reviewer and /init\nand/or /docs:search";
        let found: Vec<&str> = picked_in(value, &[source()])
            .into_iter()
            .map(|range| &value[range])
            .collect();
        assert_eq!(found, ["/review", "/init", "/docs:search"]);
    }

    fn goal() -> ComposerCommand {
        ComposerCommand {
            takes: Some("an objective".into()),
            action: Some(Rc::new(|words: &str| {
                (!words.is_empty()).then(|| "Set the goal".into())
            })),
            ..ComposerCommand::new(
                "goal",
                "Keep the lead working",
                IconName::Goal,
                |_, _, _| {},
            )
        }
    }

    #[test]
    fn a_slash_finds_the_commands_and_a_name_picks_one() {
        let commands = [
            goal(),
            ComposerCommand::new(
                "compact",
                "Compact the conversation",
                IconName::Compress,
                |_, _, _| {},
            ),
        ];
        assert_eq!(command_state("hello", &commands).kind(), "none");
        assert_eq!(command_state("/", &commands).kind(), "finding");
        assert_eq!(command_state("/zz", &commands).kind(), "unknown");
        let CommandState::Finding { matches, .. } = command_state("/co", &commands) else {
            panic!()
        };
        assert_eq!(matches[0].name.as_ref(), "compact");
        let CommandState::Picked(picked) = command_state("/goal ", &commands) else {
            panic!()
        };
        assert_eq!(picked.action, None);
        let CommandState::Picked(picked) = command_state("/goal ship it", &commands) else {
            panic!()
        };
        assert_eq!(picked.words, "ship it");
        assert_eq!(picked.action.as_deref(), Some("Set the goal"));
        // One that takes nothing does what it says.
        let CommandState::Picked(picked) = command_state("/compact ", &commands) else {
            panic!()
        };
        assert_eq!(picked.action.as_deref(), Some("Compact the conversation"));
        assert_eq!(
            command_rows(&command_state("/compact ", &commands), None).len(),
            1
        );
    }

    /// The web test's commands (`ComposerCommands.test.tsx`' `commandsOf`), as far as the words read them.
    fn commands_of() -> Vec<ComposerCommand> {
        let option = |name: &str| CommandOption {
            name: name.to_string().into(),
            ..CommandOption::default()
        };
        vec![
            ComposerCommand {
                takes: Some("a new objective".into()),
                options: vec![option("pause"), option("edit")],
                action: Some(Rc::new(|words: &str| {
                    (!words.is_empty()).then(|| "Replace the goal".into())
                })),
                ..ComposerCommand::new(
                    "goal",
                    "Keep the lead working toward an objective",
                    IconName::Goal,
                    |_, _, _| {},
                )
            },
            ComposerCommand::new(
                "compact",
                "Compact the conversation",
                IconName::Compress,
                |_, _, _| {},
            ),
            ComposerCommand {
                unavailable: Some("Not in a task".into()),
                ..ComposerCommand::new("aside", "Ask on the side", IconName::Comment, |_, _, _| {})
            },
        ]
    }

    fn model(option: CommandOption) -> ComposerCommand {
        ComposerCommand {
            options: vec![option],
            ..ComposerCommand::new("model", "Change the model", IconName::Agents, |_, _, _| {})
        }
    }

    #[test]
    fn the_words_read_nothing_without_a_slash_at_the_start_or_with_no_commands() {
        assert_eq!(command_state("ship /goal", &commands_of()).kind(), "none");
        assert_eq!(command_state("/goal", &[]).kind(), "none");
    }

    #[test]
    fn the_words_read_one_picked_whole_by_its_exact_option_and_by_a_label() {
        let CommandState::Picked(picked) = command_state("/goal  pause", &commands_of()) else {
            panic!("picked")
        };
        assert_eq!(
            picked.exact.map(|exact| exact.name.to_string()).as_deref(),
            Some("pause")
        );
        let labelled = [model(CommandOption {
            name: "opus-5.5".into(),
            label: Some("Opus 5.5".into()),
            ..CommandOption::default()
        })];
        let CommandState::Picked(picked) = command_state("/model opus", &labelled) else {
            panic!("picked")
        };
        let names: Vec<_> = picked.options.iter().map(|one| one.name.as_ref()).collect();
        assert_eq!(names, ["opus-5.5"]);
        let by_label = [model(CommandOption {
            name: "opus".into(),
            label: Some("Opus 5.5".into()),
            ..CommandOption::default()
        })];
        let CommandState::Picked(picked) = command_state("/model 5.5", &by_label) else {
            panic!("picked")
        };
        assert_eq!(picked.options.len(), 1);
    }

    #[test]
    fn the_words_say_nothing_enter_does_for_one_that_cant_be_done_here() {
        let CommandState::Picked(picked) = command_state("/aside hi", &commands_of()) else {
            panic!("picked")
        };
        assert_eq!(picked.action, None);
    }
}
