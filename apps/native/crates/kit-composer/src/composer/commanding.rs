//! What the composer does with its commands and picks (`Composer.tsx`'s `commanding`, `picking`, `take`, `complete`,
//! `commandEnter`): what the words say of them each frame, the panel's rows and the one the keys are on, and what a
//! row taken, Tab, Enter and Escape do. The field keeps the focus and the keys; the panel only answers the pointer.

use std::rc::Rc;

use althar_kit::css::{El, el};
use gpui_kit::{App, Entity, Window, prelude::FluentBuilder as _};

use super::STYLES;

use crate::commands::{
    CommandRow, CommandState, ComposerCommand, ComposerPick, PickSource, Picked, Picking,
    command_rows, command_state, done_as_picked, named_by, pick_state, picked_in, take_pick,
};

/// Puts words in the field, with the caret at a byte offset, as a step of their own, and tells the consumer.
pub(super) type Put = Rc<dyn Fn(String, usize, &mut Window, &mut App)>;

/// What is kept across frames: the words the panel was shut on, the row the keys moved to (for the list it was moved
/// on), and a pick taken at the start of the words.
#[derive(Default)]
pub(super) struct Kept {
    dismissed: Option<String>,
    moved: (String, usize),
    picked_first: Option<String>,
}

/// What the words say of the commands and picks this frame, and what can be done with them.
#[derive(Clone)]
pub(super) struct Machine {
    kept: Entity<Kept>,
    put: Put,
    value: String,
    pub commanding: CommandState,
    pub picking: Option<Picking>,
    /// The picks already in the words, drawn as chips.
    pub picked: Vec<std::ops::Range<usize>>,
    pub rows: Vec<CommandRow>,
    /// The row the keys are on.
    pub on_row: usize,
    rows_key: String,
    pub panel_open: bool,
}

/// Whether the words start with a pick and go on, where a command of Althar's that takes nothing has its name.
fn pick_with_words(value: &str, picks: &[PickSource], commands: &[ComposerCommand]) -> bool {
    let Some(first) = picked_in(value, picks).into_iter().next() else {
        return false;
    };
    if first.start != 0 || value[first.end..].trim().is_empty() {
        return false;
    }
    let name = value[1..first.end].to_lowercase();
    value.starts_with('/')
        && commands
            .iter()
            .any(|one| one.name.as_ref() == name && done_as_picked(one))
}

impl Machine {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kept: Entity<Kept>,
        value: &str,
        caret: Option<usize>,
        quiet: bool,
        commands: &[ComposerCommand],
        picks: &[PickSource],
        put: Put,
        cx: &mut App,
    ) -> Machine {
        // A pick taken at the start stays one while the words start with it, whatever command shares its name.
        let first = kept.read(cx).picked_first.clone();
        let kept_pick = first.as_ref().is_some_and(|first| {
            value.starts_with(first.as_str())
                && !value[first.len()..].starts_with(|letter: char| !letter.is_whitespace())
        });
        if first.is_some() && !kept_pick {
            kept.update(cx, |kept, _| kept.picked_first = None);
        }
        let leads_with_pick = kept_pick || pick_with_words(value, picks, commands);
        let commanding = if quiet || leads_with_pick {
            CommandState::None
        } else {
            command_state(value, commands)
        };
        let picked_command = matches!(commanding, CommandState::Picked(_));
        let picking = if quiet || picked_command {
            None
        } else {
            pick_state(value, caret, picks)
        };
        let picked = if quiet || picked_command {
            Vec::new()
        } else {
            picked_in(value, picks)
        };
        let rows = command_rows(&commanding, picking.as_ref());
        let dismissed = kept.read(cx).dismissed.as_deref() == Some(value);
        let panel_open = (matches!(commanding, CommandState::Finding { .. })
            || picked_command
            || picking.is_some())
            && !dismissed;
        let rows_key = rows
            .iter()
            .map(CommandRow::key)
            .collect::<Vec<_>>()
            .join(" ");
        let (moved_list, moved_index) = kept.read(cx).moved.clone();
        let on_row = if moved_list == rows_key {
            moved_index.min(rows.len().saturating_sub(1))
        } else {
            0
        };
        Machine {
            kept,
            put,
            value: value.to_string(),
            commanding,
            picking,
            picked,
            rows,
            on_row,
            rows_key,
            panel_open,
        }
    }

    pub fn picked_command(&self) -> Option<&Picked> {
        match &self.commanding {
            CommandState::Picked(picked) => Some(picked),
            _ => None,
        }
    }

    /// Moves the keys to a row.
    pub fn set_active(&self, index: usize, window: &mut Window, cx: &mut App) {
        let key = self.rows_key.clone();
        self.kept.update(cx, |kept, _| kept.moved = (key, index));
        window.refresh();
    }

    /// Moves the keys one row along, round from the last to the first.
    pub fn step(&self, down: bool, window: &mut Window, cx: &mut App) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        let next = if down {
            (self.on_row + 1) % count
        } else {
            (self.on_row + count - 1) % count
        };
        self.set_active(next, window, cx);
    }

    /// Escape: the panel shuts until something else is written.
    pub fn dismiss(&self, window: &mut Window, cx: &mut App) {
        let value = self.value.clone();
        self.kept.update(cx, |kept, _| kept.dismissed = Some(value));
        window.refresh();
    }

    /// Puts words in the field, with the caret at `caret`, and tells the consumer.
    fn set_words(&self, text: String, caret: usize, window: &mut Window, cx: &mut App) {
        (self.put)(text, caret, window, cx);
        window.refresh();
    }

    fn fill(&self, words: String, window: &mut Window, cx: &mut App) {
        self.kept.update(cx, |kept, _| kept.dismissed = None);
        let end = words.len();
        self.set_words(words, end, window, cx);
    }

    /// What is done is not sent: the field empties as it is done.
    fn run(&self, does: impl FnOnce(&mut Window, &mut App), window: &mut Window, cx: &mut App) {
        self.kept.update(cx, |kept, _| kept.dismissed = None);
        self.set_words(String::new(), 0, window, cx);
        does(window, cx);
    }

    /// A pick taken in place of the word being typed, with a space after it and the caret there.
    fn pick(&self, pick: &ComposerPick, window: &mut Window, cx: &mut App) {
        let Some(picking) = &self.picking else { return };
        let (text, caret) = take_pick(&self.value, picking, pick);
        let first = (picking.start == 0).then(|| format!("{}{}", picking.source.sign, pick.name));
        self.kept.update(cx, |kept, _| {
            kept.dismissed = None;
            if first.is_some() {
                kept.picked_first = first;
            }
        });
        self.set_words(text, caret, window, cx);
    }

    /// A row taken, by Enter or a press: a command is picked, or done where it takes nothing; one of what it takes is
    /// done or goes in the field; a pick goes in the words.
    pub fn take(&self, row: &CommandRow, window: &mut Window, cx: &mut App) {
        if let CommandRow::Pick { pick, .. } = row {
            return self.pick(pick, window, cx);
        }
        match (row, &self.commanding) {
            (_, CommandState::None | CommandState::Unknown) => {}
            (CommandRow::Command(command), _) => {
                if command.unavailable.is_some() {
                    return;
                }
                if done_as_picked(command) {
                    let run = command.run.clone();
                    self.run(move |window, cx| run("", window, cx), window, cx);
                } else {
                    self.fill(format!("/{} ", command.name), window, cx);
                }
            }
            (CommandRow::Action(_), CommandState::Picked(picked)) => {
                let (run, words) = (picked.command.run.clone(), picked.words.trim().to_string());
                self.run(move |window, cx| run(&words, window, cx), window, cx);
            }
            (CommandRow::Option(option), CommandState::Picked(picked)) => match &option.run {
                Some(run) => {
                    let run = run.clone();
                    self.run(move |window, cx| run(window, cx), window, cx);
                }
                None => {
                    let words = option
                        .fill
                        .as_ref()
                        .map(|fill| fill.to_string())
                        .unwrap_or_else(|| format!("{} ", option.name));
                    self.fill(format!("/{} {words}", picked.command.name), window, cx);
                }
            },
            _ => {}
        }
    }

    /// Tab: a command, or one of what it takes, into the field, to go on from; a pick into the words.
    pub fn complete(&self, row: &CommandRow, window: &mut Window, cx: &mut App) {
        match (row, &self.commanding) {
            (CommandRow::Pick { pick, .. }, _) => self.pick(pick, window, cx),
            (_, CommandState::None | CommandState::Unknown) => {}
            (CommandRow::Command(command), _) => {
                self.fill(format!("/{} ", command.name), window, cx)
            }
            (CommandRow::Option(option), CommandState::Picked(picked)) => {
                let words = option.fill.clone().unwrap_or(option.name.clone());
                self.fill(format!("/{} {words}", picked.command.name), window, cx);
            }
            _ => {}
        }
    }

    /// Enter, or the send button, on a command: it is done, never sent as words. False where what is written isn't one.
    pub fn enter(&self, window: &mut Window, cx: &mut App) -> bool {
        let row = self.rows.get(self.on_row);
        // A pick being typed, its panel open: the one the keys are on goes in the words, and nothing is sent; but only
        // one whose name starts with what was typed, or that the keys moved onto, so a word like /api goes as it is.
        if let (true, Some(CommandRow::Pick { pick, .. })) = (self.panel_open, row) {
            let moved = self.kept.read(cx).moved.0 == self.rows_key;
            let meant = self
                .picking
                .as_ref()
                .is_some_and(|picking| named_by(pick, &picking.query) || moved);
            if !meant && !matches!(self.commanding, CommandState::Finding { .. }) {
                return false;
            }
            let row = row.cloned();
            if let Some(row) = row {
                self.take(&row, window, cx);
            }
            return true;
        }
        match &self.commanding {
            CommandState::Finding { .. } => {
                if !self.panel_open {
                    return false;
                }
                if let Some(row) = row.cloned() {
                    self.take(&row, window, cx);
                }
                true
            }
            CommandState::Picked(picked) => {
                if let (true, Some(row)) = (self.panel_open, row.cloned()) {
                    self.take(&row, window, cx);
                } else if picked.action.is_some() {
                    let (run, words) =
                        (picked.command.run.clone(), picked.words.trim().to_string());
                    self.run(move |window, cx| run(&words, window, cx), window, cx);
                }
                true
            }
            _ => false,
        }
    }
}

/// A command picked, read as one, in cobalt, and what it takes written ahead of the caret in grey.
pub(super) fn command_words(typed: &str, picked: &Picked) -> El {
    let value = typed;
    let head = value.len() - picked.words.len();
    // As it is written, which can be longer than its name: K, the Kelvin sign, is k in small letters.
    let said = (picked.exact.as_ref()).map_or(0, |_| picked.words.trim_end().len());
    let (command, rest) = value.split_at(head + said);
    let ahead = picked
        .words
        .trim()
        .is_empty()
        .then(|| picked.command.takes.clone())
        .flatten();
    el(&STYLES, "commandWords")
        .attr("dir", "auto")
        .attr("aria-hidden", "true")
        .child(
            el(&STYLES, "commandName")
                .tag("span")
                .text(command.to_string()),
        )
        .text(rest.to_string())
        .when_some(ahead, |words, ahead| {
            words.child(el(&STYLES, "ahead").tag("span").text(ahead))
        })
}
