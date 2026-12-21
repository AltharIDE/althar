//! `chrome/RunButton`: what a project runs, from the top of its screen or a task's bar (ADR-090).
//!
//! The button always says Run, and after it, short, how many failed, or how many run, or that one is on its way. A
//! press only opens the list: nothing runs until it is picked there, the most common included, which is first in the
//! person's order. Each line keeps its state in place: Run; starting or fetching; where it answers, with Stop; or what
//! went wrong, with its way out. What runs comes first, in an order fixed as the list opens, so nothing moves under the
//! pointer. A long list opens on a field to find in: the arrows move, Enter runs, opens or tries again. Adding
//! something to run and the whole list sit at its foot. With nothing known to run, it offers the ways to say what runs.
//!
//! The web shows a line's whole command, a status's whole words and an action's name on hover (`title`); GPUI has no
//! native tooltip of that kind, and none of them is a node of the accessibility tree. A line is a CSS grid on the web
//! (`16px auto minmax(0, 1fr) auto auto`, the reason a fetch failed spanning the second row): each line is its own
//! grid, so it is laid out here as the row of flex items it comes to, the reason under it. The `text` prop the web
//! takes to change its words is not taken: the words are `althar_words`' own. Its counts and times ask for tabular
//! figures (`font-variant-numeric: tabular-nums`), which the web kit's Inter files don't carry, so they are set in
//! Inter's own figures on both sides.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    fonts::Family,
    foundations::{Icon, IconName},
    primitives::{
        ActionButton, ActionSize, Align, Button, ButtonSize, Field, LinkButton, LiveDot, Menu,
        MenuItem, Placement, Popover, Spinner, SpinnerSize, VisuallyHidden,
    },
    text::Typed as _,
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

/// What adding a target is heard by: the way it was asked for.
type OnAdd = Rc<dyn Fn(AddWay, &mut Window, &mut App)>;

/// Who said how something runs: worked out from its repository, or kept by the person, the coordinator or another
/// agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunFrom {
    #[default]
    Repository,
    Person,
    Coordinator,
    Agent,
}

/// The ways to add something to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AddWay {
    Type,
    Scripts,
    Ask,
}

impl AddWay {
    pub fn as_str(self) -> &'static str {
        match self {
            AddWay::Type => "type",
            AddWay::Scripts => "scripts",
            AddWay::Ask => "ask",
        }
    }
}

/// Where its run stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunState {
    /// Althar fetches the branch or pull request it runs on.
    Fetching,
    /// It couldn't.
    Unfetched,
    /// Before it says where it answers, or that it runs.
    Starting,
    Running,
    /// By itself, or stopped.
    #[default]
    Ended,
}

/// Its run where the button runs, as it stands.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunTargetRun {
    pub state: RunState,
    /// Where it answers: localhost:5290.
    pub url: Option<SharedString>,
    /// Where it runs, on one of the workspace's workers: Linux worker 3f9a2c.
    pub on: Option<SharedString>,
    /// How long it has run, or when it ended or failed: 12m, 3m ago.
    pub since: Option<SharedString>,
    /// How it ended by itself: its exit code, `None` where unknown.
    pub code: Option<f64>,
    /// It was stopped, not ended by itself.
    pub stopped: bool,
    /// Starting, but no run exists yet: there is nothing to stop.
    pub pending: bool,
    /// Why it couldn't be fetched, in the runtime's words.
    pub why: Option<SharedString>,
}

/// One of what the project runs, as the button lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunTarget {
    pub id: SharedString,
    /// What it is, in a word or two, where someone named it: Storybook.
    pub name: Option<SharedString>,
    /// What it runs: `bun --filter @althar/ui storybook`.
    pub command: SharedString,
    pub from: RunFrom,
    /// Its run here; none where it hasn't run, or the run was cleared.
    pub run: Option<RunTargetRun>,
}

/// What a story's JSON gives the button, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunButtonProps {
    /// What the project runs from here, in its order: the first is the most common.
    pub targets: Vec<RunTarget>,
    pub open: Option<bool>,
    pub default_open: bool,
}

/// Cut for a line, which has room; the button's own text is short.
const LONGEST: usize = 80;

/// A list long enough to want finding in.
pub const LONG: usize = 8;

/// Setup a one-line command does on the way, not what it runs: export, unset, cd, NAME=value on its own.
fn setup(part: &str) -> bool {
    let word = part.split(char::is_whitespace).next().unwrap_or("");
    let spaced = part.len() > word.len();
    if spaced && matches!(word, "export" | "unset" | "cd" | "set" | "source" | ".") {
        return true;
    }
    // `^[A-Za-z_]\w*=\S*$`
    let Some((name, value)) = part.split_once('=') else {
        return false;
    };
    let mut letters = name.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && letters.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !value.chars().any(char::is_whitespace)
}

/// The parts of a one-liner, split on && ; and lines outside quotes; a || ends a part, since what follows it only
/// runs on failure.
fn parts(command: &str) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut found = Vec::new();
    let mut part = String::new();
    let mut quote: Option<char> = None;
    let mut fallback = false;
    let end = |part: &mut String, fallback: &mut bool, found: &mut Vec<String>| {
        if !part.trim().is_empty() {
            found.push(part.trim().to_owned());
        }
        part.clear();
        *fallback = false;
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '\\' && quote != Some('\'') {
            // An escaped character is just itself, a quote too.
            if !fallback {
                part.push(c);
                if let Some(next) = next {
                    part.push(next);
                }
            }
            i += 1;
        } else if let Some(open) = quote {
            if c == open {
                quote = None;
            }
            if !fallback {
                part.push(c);
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
            if !fallback {
                part.push(c);
            }
        } else if c == '&' && next == Some('&') {
            end(&mut part, &mut fallback, &mut found);
            i += 1;
        } else if c == '|' && next == Some('|') {
            fallback = true;
            i += 1;
        } else if c == ';' || c == '\n' {
            end(&mut part, &mut fallback, &mut found);
        } else if !fallback {
            part.push(c);
        }
        i += 1;
    }
    end(&mut part, &mut fallback, &mut found);
    found
}

/// A command in a few words: the last meaningful part of a chain, without its exec and whatever it does only on
/// failure, so `cd app && bun run dev` says `bun run dev`. Not cut to a word: that is often only the runner.
pub fn short_command(command: &str) -> String {
    let all: Vec<String> = parts(command)
        .into_iter()
        .map(|part| match part.strip_prefix("exec") {
            Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start().to_owned(),
            _ => part,
        })
        .collect();
    let last = all
        .iter()
        .rev()
        .find(|part| !setup(part))
        .or(all.last())
        .cloned()
        .unwrap_or_else(|| command.trim().to_owned());
    // JavaScript counts UTF-16 units; the commands here are what a shell takes, and a char is as near.
    match last.chars().count() > LONGEST {
        true => format!("{}…", last.chars().take(LONGEST - 1).collect::<String>()),
        false => last,
    }
}

/// What the list calls it: its name, else its command in a few words.
pub fn label_of(target: &RunTarget) -> SharedString {
    target
        .name
        .clone()
        .unwrap_or_else(|| short_command(&target.command).into())
}

/// It ended by itself, not well: a failure, until it runs again or is cleared.
fn crashed(run: &RunTargetRun) -> bool {
    run.state == RunState::Ended && !run.stopped && run.code != Some(0.)
}

/// Its run went wrong: it couldn't be fetched, or it ended by itself, not well.
pub fn failed_run(run: Option<&RunTargetRun>) -> bool {
    run.is_some_and(|run| run.state == RunState::Unfetched || crashed(run))
}

/// On its way: fetching or starting.
fn coming(run: Option<&RunTargetRun>) -> bool {
    run.is_some_and(|run| matches!(run.state, RunState::Fetching | RunState::Starting))
}

/// It runs, or is on its way: listed first.
fn busy(target: &RunTarget) -> bool {
    target
        .run
        .as_ref()
        .is_some_and(|run| run.state != RunState::Ended || crashed(run))
}

/// What the button says after Run, problems first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunStatus {
    /// How many failed.
    pub failed: usize,
    /// How many run.
    pub live: usize,
    /// One is on its way.
    pub coming: bool,
}

/// What the button says after Run: how many failed; how many run; or that one is on its way.
pub fn status_of(targets: &[RunTarget]) -> RunStatus {
    RunStatus {
        failed: targets
            .iter()
            .filter(|target| failed_run(target.run.as_ref()))
            .count(),
        live: targets
            .iter()
            .filter(|target| {
                target
                    .run
                    .as_ref()
                    .is_some_and(|run| run.state == RunState::Running)
            })
            .count(),
        coming: targets.iter().any(|target| coming(target.run.as_ref())),
    }
}

/// What Enter does to a line: runs it, or again; opens where it answers; or tries its fetch again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Primary {
    Run,
    Open,
}

/// What Enter does to a line; nothing while it is on its way.
fn primary(target: &RunTarget) -> Option<Primary> {
    match &target.run {
        None => Some(Primary::Run),
        Some(run) if matches!(run.state, RunState::Ended | RunState::Unfetched) => {
            Some(Primary::Run)
        }
        Some(run) if run.state == RunState::Running && run.url.is_some() => Some(Primary::Open),
        Some(_) => None,
    }
}

/// The button's name, as Chromium reads it from what it holds: Run, then the status's words for a screen reader.
pub fn button_name(status: RunStatus) -> SharedString {
    let t = &words().kit.chrome.run_button;
    let after = match status {
        RunStatus { failed, .. } if failed > 0 => Some(t.failed(failed as f64)),
        RunStatus { live, .. } if live > 0 => Some(t.live(live as f64)),
        RunStatus { coming: true, .. } => Some(t.coming.to_owned()),
        _ => None,
    };
    match after {
        Some(after) => format!("{} {after}", t.run).into(),
        None => t.run.into(),
    }
}

/// Called with what it acts on: a target's id.
type OnId = Rc<dyn Fn(&str, &mut Window, &mut App)>;
/// Called with nothing.
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// The Run button and its list: `RunButton::new("run", props).on_run(…)`.
#[derive(IntoElement)]
pub struct RunButton {
    id: ElementId,
    props: RunButtonProps,
    on_run: Option<OnId>,
    on_stop: Option<OnId>,
    on_open: Option<OnId>,
    on_clear: Option<OnId>,
    on_add: Option<OnAdd>,
    on_edit: Option<Then>,
    on_terminal: Option<Then>,
    on_open_change: Option<crate::OnBool>,
}

impl RunButton {
    pub fn new(id: impl Into<ElementId>, props: RunButtonProps) -> RunButton {
        RunButton {
            id: id.into(),
            props,
            on_run: None,
            on_stop: None,
            on_open: None,
            on_clear: None,
            on_add: None,
            on_edit: None,
            on_terminal: None,
            on_open_change: None,
        }
    }

    pub fn targets(mut self, targets: Vec<RunTarget>) -> RunButton {
        self.props.targets = targets;
        self
    }

    pub fn open(mut self, open: bool) -> RunButton {
        self.props.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> RunButton {
        self.props.default_open = open;
        self
    }

    /// Runs one here, or again, or tries its fetch again.
    pub fn on_run(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> RunButton {
        self.on_run = Some(Rc::new(on));
        self
    }

    /// Stops its run here.
    pub fn on_stop(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> RunButton {
        self.on_stop = Some(Rc::new(on));
        self
    }

    /// Opens where its run answers, in the person's browser.
    pub fn on_open(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> RunButton {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Clears what went wrong with its last run; without it, a failure stays until it runs again.
    pub fn on_clear(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> RunButton {
        self.on_clear = Some(Rc::new(on));
        self
    }

    /// Adds something to run, one of three ways.
    pub fn on_add(mut self, on: impl Fn(AddWay, &mut Window, &mut App) + 'static) -> RunButton {
        self.on_add = Some(Rc::new(on));
        self
    }

    /// Opens the whole list, to order, edit and remove.
    pub fn on_edit(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RunButton {
        self.on_edit = Some(Rc::new(on));
        self
    }

    /// Opens a terminal where Run runs; without it, the list offers none.
    pub fn on_terminal(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RunButton {
        self.on_terminal = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> RunButton {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

/// What the button keeps across frames: whether it is open where nothing outside holds it, and the open list's own
/// state, made afresh each time it opens (the web's list mounts as it opens).
#[derive(Default)]
struct Kept {
    own_open: bool,
    /// Open as last drawn, to know it has just opened.
    was_open: bool,
    /// How many times it has opened: the find field is made afresh each time.
    opened: usize,
    /// The order of the lines, fixed as it opened.
    order: Vec<SharedString>,
    /// What is typed in the find field.
    words: String,
    /// The line the arrows point at.
    at: usize,
}

/// Opens or shuts it, as `useControlled` does: its own state where nothing outside holds it, and the consumer told.
#[derive(Clone)]
struct Opener {
    kept: gpui_kit::Entity<Kept>,
    driven: bool,
    on_open_change: Option<crate::OnBool>,
}

impl Opener {
    fn set(&self, open: bool, window: &mut Window, cx: &mut App) {
        if let Some(on) = &self.on_open_change {
            on(open, window, cx);
        }
        if !self.driven {
            self.kept.update(cx, |kept, _| kept.own_open = open);
        }
        window.refresh();
    }
}

impl RenderOnce for RunButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.run_button;
        let id = self.id.clone();
        let default_open = self.props.default_open;
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, move |_, _| Kept {
            own_open: default_open,
            ..Kept::default()
        });
        let opener = Opener {
            kept: kept.clone(),
            driven: self.props.open.is_some(),
            on_open_change: self.on_open_change.clone(),
        };
        let opened = self.props.open.unwrap_or(kept.read(cx).own_open);
        let targets = self.props.targets;
        // The list's order is fixed as it opens: what runs first.
        if opened && !kept.read(cx).was_open {
            let order = targets
                .iter()
                .filter(|target| busy(target))
                .chain(targets.iter().filter(|target| !busy(target)))
                .map(|target| target.id.clone())
                .collect();
            kept.update(cx, |kept, _| {
                kept.order = order;
                kept.words.clear();
                kept.at = 0;
                kept.opened += 1;
            });
        }
        kept.update(cx, |kept, _| kept.was_open = opened);
        let set_open = {
            let opener = opener.clone();
            move |open: bool, window: &mut Window, cx: &mut App| opener.set(open, window, cx)
        };

        if targets.is_empty() {
            let add = |way: AddWay| {
                let on = self.on_add.clone();
                move |_, window: &mut Window, cx: &mut App| {
                    if let Some(on) = &on {
                        on(way, window, cx);
                    }
                }
            };
            return Menu::new(
                id.clone(),
                Button::new((id.clone(), "button"), t.run)
                    .size(ButtonSize::Small)
                    .icon(IconName::Play)
                    .trailing_icon(IconName::ChevronD)
                    .flex_none(),
                t.empty_label,
            )
            .align(Align::End)
            .width(320.)
            .open(opened)
            .on_open_change(set_open)
            .note(t.empty_note)
            .child(
                MenuItem::new(t.ask)
                    .icon(IconName::Agents)
                    .description(t.ask_about)
                    .on_select(add(AddWay::Ask)),
            )
            .child(
                MenuItem::new(t.scripts)
                    .icon(IconName::List)
                    .description(t.scripts_about)
                    .on_select(add(AddWay::Scripts)),
            )
            .child(
                MenuItem::new(t.r#type)
                    .icon(IconName::Terminal)
                    .on_select(add(AddWay::Type)),
            )
            .into_any_element();
        }

        let theme = cx.theme().tokens;
        let status = status_of(&targets);
        // After Run, short, a failure first; each says the whole of it to a screen reader.
        let status_span = |bad: bool| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .pl(px(8.))
                .border_l_1()
                .border_color(colour(theme.line))
                .text_size(px(11.5))
                .text_color(colour(if bad { theme.danger } else { theme.t_2 }))
        };
        let after = if status.failed > 0 {
            Some(
                status_span(true)
                    .child(Icon::new(IconName::Close).size(9.))
                    .child(div().child(status.failed.to_string()))
                    .child(VisuallyHidden::new(t.failed(status.failed as f64))),
            )
        } else if status.live > 0 {
            Some(
                status_span(false)
                    .child(LiveDot::new((id.clone(), "live")))
                    .child(div().child(status.live.to_string()))
                    .child(VisuallyHidden::new(t.live(status.live as f64)))
                    .when(status.coming, |status| {
                        status.child(Spinner::new((id.clone(), "coming")).size(SpinnerSize::Small))
                    }),
            )
        } else if status.coming {
            Some(
                status_span(false)
                    .child(Spinner::new((id.clone(), "coming")).size(SpinnerSize::Small))
                    .child(VisuallyHidden::new(t.coming)),
            )
        } else {
            None
        };
        let said = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .whitespace_nowrap()
            .child(t.run)
            .children(after);
        let button = Button::new((id.clone(), "button"), t.run)
            .size(ButtonSize::Small)
            .icon(IconName::Play)
            .trailing_icon(IconName::ChevronD)
            .aria_label(button_name(status))
            .content(said)
            .flex_none();

        let close_then = |then: Option<Then>| {
            let opener = opener.clone();
            move |window: &mut Window, cx: &mut App| {
                opener.set(false, window, cx);
                if let Some(then) = &then {
                    then(window, cx);
                }
            }
        };
        let on_add = self.on_add.clone();
        let list = RunList {
            id: (id.clone(), "list").into(),
            targets,
            kept: kept.clone(),
            on_run: self.on_run,
            on_stop: self.on_stop,
            on_open: self.on_open,
            on_clear: self.on_clear,
            on_add: Rc::new(close_then(Some(Rc::new(move |window, cx| {
                if let Some(on) = &on_add {
                    on(AddWay::Type, window, cx);
                }
            })))),
            on_edit: Rc::new(close_then(self.on_edit)),
            on_terminal: self
                .on_terminal
                .map(|then| Rc::new(close_then(Some(then))) as Then),
        };
        Popover::new(id, button, t.label)
            .placement(Placement::Below)
            .align(Align::End)
            .width(480.)
            .padded(false)
            .open(opened)
            .on_open_change(set_open)
            .child(list)
            .into_any_element()
    }
}

/// The open list.
#[derive(IntoElement)]
struct RunList {
    id: ElementId,
    targets: Vec<RunTarget>,
    kept: gpui_kit::Entity<Kept>,
    on_run: Option<OnId>,
    on_stop: Option<OnId>,
    on_open: Option<OnId>,
    on_clear: Option<OnId>,
    on_add: Then,
    on_edit: Then,
    on_terminal: Option<Then>,
}

impl RenderOnce for RunList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.run_button;
        let theme = cx.theme().tokens;
        let id = self.id.clone();
        let long = self.targets.len() > LONG;
        let (order, words_typed, at, opened) = {
            let kept = self.kept.read(cx);
            (kept.order.clone(), kept.words.clone(), kept.at, kept.opened)
        };
        let typed = words_typed.trim().to_lowercase();
        // One added while it is open goes last.
        let place = |target: &RunTarget| {
            order
                .iter()
                .position(|id| *id == target.id)
                .unwrap_or(order.len())
        };
        let mut shown: Vec<RunTarget> = self.targets.clone();
        shown.sort_by_key(|target| place(target));
        shown.retain(|target| {
            typed.is_empty()
                || format!(
                    "{} {}",
                    target.name.as_deref().unwrap_or(""),
                    target.command
                )
                .to_lowercase()
                .contains(&typed)
        });
        let point = at.min(shown.len().saturating_sub(1));
        // The viewport's height, for `min(600px, 72vh)` and the long list's `min(540px, 70vh)`.
        let vh = f32::from(window.viewport_size().height) / 100.;

        let call = |on: &Option<OnId>, target: &SharedString| {
            let (on, target) = (on.clone(), target.clone());
            move |window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(&target, window, cx);
                }
            }
        };

        let field = long.then(|| {
            let (keys, shown_keys) = (self.kept.clone(), shown.clone());
            let (on_run, on_open) = (self.on_run.clone(), self.on_open.clone());
            let typing = self.kept.clone();
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(9.))
                .h(px(42.))
                .pl(px(14.))
                .pr(px(12.))
                .border_b_1()
                .border_color(colour(theme.line))
                .capture_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.modified() {
                        return;
                    }
                    let last = shown_keys.len().saturating_sub(1);
                    let point = keys.read(cx).at.min(last);
                    match key.key.as_str() {
                        "down" => keys.update(cx, |kept, _| kept.at = (point + 1).min(last)),
                        "up" => keys.update(cx, |kept, _| kept.at = point.saturating_sub(1)),
                        "enter" => {
                            if let Some(target) = shown_keys.get(point) {
                                let on = match primary(target) {
                                    Some(Primary::Run) => &on_run,
                                    Some(Primary::Open) => &on_open,
                                    None => &None,
                                };
                                if let Some(on) = on {
                                    on(&target.id, window, cx);
                                }
                            }
                        }
                        _ => return,
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    window.refresh();
                })
                .child(
                    Icon::new(IconName::Search)
                        .size(13.)
                        .flex_none()
                        .text_color(colour(theme.t_3)),
                )
                .child(
                    // A long list opens on its field, the first the popover focuses: you arrive typing.
                    Field::new((id.clone(), format!("find-{opened}")))
                        .placeholder(t.find)
                        .aria_label(t.find)
                        .on_change(move |value, window, cx| {
                            let value = value.to_string();
                            typing.update(cx, |kept, _| {
                                kept.words = value;
                                kept.at = 0;
                            });
                            window.refresh();
                        })
                        // `.field input`: no box of its own, in the line's 13px.
                        .flex_1()
                        .min_w(px(0.))
                        .h(px(13. * althar_tokens::root::LINE_HEIGHT))
                        .px(px(0.))
                        .rounded(px(0.))
                        .bg(colour(althar_tokens::Rgba::TRANSPARENT))
                        .shadow(Vec::new())
                        .text_size(px(13.))
                        .line_height(px(13. * althar_tokens::root::LINE_HEIGHT)),
                )
        });

        let lines: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(n, target)| {
                let kept = self.kept.clone();
                Line {
                    id: (id.clone(), format!("line-{}", target.id)).into(),
                    target: target.clone(),
                    at: long && n == point,
                    on_point: long.then(|| {
                        Rc::new(move |window: &mut Window, cx: &mut App| {
                            if kept.read(cx).at != n {
                                kept.update(cx, |kept, _| kept.at = n);
                                window.refresh();
                            }
                        }) as Then
                    }),
                    on_run: Rc::new(call(&self.on_run, &target.id)),
                    on_stop: Rc::new(call(&self.on_stop, &target.id)),
                    on_open: Rc::new(call(&self.on_open, &target.id)),
                    on_clear: self
                        .on_clear
                        .as_ref()
                        .map(|_| Rc::new(call(&self.on_clear, &target.id)) as Then),
                }
                .into_any_element()
            })
            .collect();
        let none = shown.is_empty().then(|| {
            div()
                .py(px(12.))
                .px(px(10.))
                .text_size(px(12.5))
                .text_color(colour(theme.t_3))
                .child(t.none(words_typed.trim()))
        });

        let way = |key: &str, label: &'static str, icon: IconName, then: Then| {
            ActionButton::new((id.clone(), key.to_owned()), label)
                .size(ActionSize::Small)
                .icon(icon)
                .on_click(move |_, window, cx| then(window, cx))
        };
        let ways = div()
            .flex()
            .flex_none()
            .gap(px(4.))
            .py(px(6.))
            .px(px(8.))
            .border_t_1()
            .border_color(colour(theme.line))
            .child(way("add", t.add, IconName::Plus, self.on_add.clone()))
            .child(way("edit", t.edit, IconName::List, self.on_edit.clone()))
            .when_some(self.on_terminal.clone(), |ways, then| {
                ways.child(way("terminal", t.terminal, IconName::Terminal, then))
            });

        let scroll = div()
            .id((id.clone(), "scroll"))
            .flex()
            .flex_col()
            .min_h(px(0.))
            .overflow_y_scroll()
            .map(|scroll| match long {
                true => scroll.flex_1(),
                false => scroll.flex_grow(0.).flex_shrink(1.),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(px(6.))
                    .children(lines)
                    .children(none),
            );
        div()
            .flex()
            .flex_col()
            .max_h(px((72. * vh).min(600.)))
            .when(long, |list| list.h(px((70. * vh).min(540.))))
            .children(field)
            .child(scroll)
            .child(ways)
    }
}

/// One thing it runs: Run; on its way; where it answers, how long, and Stop; or what went wrong and its way out. Its
/// height is its state's, never the pointer's.
#[derive(IntoElement)]
struct Line {
    id: ElementId,
    target: RunTarget,
    /// The arrows point at it.
    at: bool,
    on_point: Option<Then>,
    on_run: Then,
    on_stop: Then,
    on_open: Then,
    on_clear: Option<Then>,
}

/// What a line shows, by its state.
#[derive(Default)]
struct Parts {
    glyph: Option<AnyElement>,
    state: Option<AnyElement>,
    since: Option<SharedString>,
    acts: Vec<AnyElement>,
    why: Option<SharedString>,
    rest: bool,
    failed: bool,
}

impl RenderOnce for Line {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.run_button;
        let theme = cx.theme().tokens;
        let id = self.id.clone();
        let target = &self.target;
        let name = label_of(target);
        let then = |then: &Then| {
            let then = then.clone();
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| then(window, cx)
        };
        let action = |key: &str, label: &'static str| {
            ActionButton::new((id.clone(), key.to_owned()), label).size(ActionSize::Small)
        };
        let clear = self.on_clear.as_ref().map(|on| {
            ActionButton::icon_only((id.clone(), "clear"), IconName::Close, t.clear_of(&name))
                .size(ActionSize::Small)
                .description(t.clear)
                .on_click(then(on))
                .into_any_element()
        });
        let quiet = |words: SharedString| {
            div()
                .text_color(colour(theme.t_3))
                .whitespace_nowrap()
                .child(words)
                .into_any_element()
        };
        let bad = |words: SharedString| {
            div()
                .text_color(colour(theme.danger))
                .whitespace_nowrap()
                .child(words)
                .into_any_element()
        };
        let command = |words: SharedString| {
            div()
                .min_w(px(0.))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .family(Family::Mono)
                .text_size(px(11.5))
                .text_color(colour(theme.t_3))
                .child(words)
                .into_any_element()
        };
        let run = target.run.as_ref();
        let parts = match run {
            Some(run) if run.state == RunState::Unfetched => Parts {
                failed: true,
                glyph: Some(
                    Icon::new(IconName::Offline)
                        .size(12.)
                        .text_color(colour(theme.danger))
                        .into_any_element(),
                ),
                state: Some(bad(t.unfetched.into())),
                since: run.since.clone(),
                acts: std::iter::once(
                    action("retry", t.retry)
                        .on_click(then(&self.on_run))
                        .into_any_element(),
                )
                .chain(clear)
                .collect(),
                why: run.why.clone(),
                ..Parts::default()
            },
            Some(run) if matches!(run.state, RunState::Fetching | RunState::Starting) => Parts {
                glyph: Some(
                    Spinner::new((id.clone(), "spinner"))
                        .size(SpinnerSize::Small)
                        .into_any_element(),
                ),
                state: Some(quiet(
                    match run.state {
                        RunState::Fetching => t.fetching,
                        _ => t.starting,
                    }
                    .into(),
                )),
                // A fetch can't be stopped; a start can, once there is one.
                acts: (run.state == RunState::Starting && !run.pending)
                    .then(|| {
                        action("stop", t.stop)
                            .aria_label(t.stop_of(&name))
                            .on_click(then(&self.on_stop))
                            .into_any_element()
                    })
                    .into_iter()
                    .collect(),
                ..Parts::default()
            },
            Some(run) if run.state == RunState::Running => Parts {
                glyph: Some(LiveDot::new((id.clone(), "live")).into_any_element()),
                state: Some(match &run.url {
                    None => quiet(match &run.on {
                        None => t.up.into(),
                        Some(on) => t.up_on(on).into(),
                    }),
                    Some(url) => div()
                        .flex()
                        .items_center()
                        .min_w(px(0.))
                        .child(
                            LinkButton::new((id.clone(), "url"), url.clone())
                                .trailing(Icon::new(IconName::External).size(10.))
                                .description(t.open(url))
                                .on_click(then(&self.on_open))
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .min_w(px(0.))
                                .overflow_hidden()
                                .text_size(px(12.5))
                                .whitespace_nowrap(),
                        )
                        .when_some(run.on.clone(), |state, on| {
                            // Where a run on a worker runs, after its preview's link: gives way first.
                            state.child(
                                div()
                                    .flex_grow(0.)
                                    .flex_shrink(1.)
                                    .min_w(px(0.))
                                    .ml(px(8.))
                                    .overflow_hidden()
                                    .text_size(px(12.))
                                    .text_color(colour(theme.t_3))
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(t.on(&on)),
                            )
                        })
                        .into_any_element(),
                }),
                since: run.since.clone(),
                acts: vec![
                    action("stop", t.stop)
                        .aria_label(t.stop_of(&name))
                        .on_click(then(&self.on_stop))
                        .into_any_element(),
                ],
                ..Parts::default()
            },
            Some(run) if crashed(run) => Parts {
                failed: true,
                glyph: Some(
                    Icon::new(IconName::Close)
                        .size(11.)
                        .text_color(colour(theme.danger))
                        .into_any_element(),
                ),
                state: Some(bad(t.exited(run.code).into())),
                since: run.since.clone(),
                acts: std::iter::once(
                    action("again", t.again)
                        .icon(IconName::Play)
                        .on_click(then(&self.on_run))
                        .into_any_element(),
                )
                .chain(clear)
                .collect(),
                ..Parts::default()
            },
            _ => Parts {
                rest: true,
                glyph: Some(
                    div()
                        .size(px(7.))
                        .rounded_full()
                        .border(px(1.5))
                        .border_color(colour(theme.line_3))
                        .into_any_element(),
                ),
                state: match run {
                    Some(run) if run.state == RunState::Ended => Some(quiet(
                        match run.stopped {
                            true => t.stopped(run.since.as_deref().unwrap_or("")),
                            false => t.finished(run.since.as_deref().unwrap_or("")),
                        }
                        .into(),
                    )),
                    _ if target.name.is_some() => {
                        Some(command(short_command(&target.command).into()))
                    }
                    // Unnamed, its name is its command, cut: the whole of it beside, so two that end the same read
                    // apart.
                    _ if name.as_ref() == target.command.trim() => None,
                    _ => Some(command(target.command.clone())),
                },
                acts: vec![
                    action("start", t.start)
                        .icon(IconName::Play)
                        .aria_label(t.start_of(&name))
                        .on_click(then(&self.on_run))
                        .into_any_element(),
                ],
                ..Parts::default()
            },
        };

        // `max-width: 24ch`, in the name's own font.
        let weight = if parts.rest {
            FontWeight::NORMAL
        } else {
            FontWeight::MEDIUM
        };
        let ch = {
            let mut font = window.text_style().font();
            font.family = Family::Sans.name();
            font.weight = weight;
            let font_id = window.text_system().resolve_font(&font);
            window
                .text_system()
                .ch_advance(font_id, px(13.))
                .map(f32::from)
                .unwrap_or(13. * 0.6)
        };
        let has_why = parts.why.is_some();
        let line = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .when(!has_why, |line| line.min_h(px(36.)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .w(px(16.))
                    .items_center()
                    .justify_center()
                    .children(parts.glyph),
            )
            .child(
                div()
                    .flex_grow(0.)
                    .flex_shrink(1.)
                    .min_w(px(0.))
                    .max_w(px(24. * ch))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(weight)
                    .text_color(colour(if parts.rest { theme.t_2 } else { theme.t_1 }))
                    .child(name.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .children(parts.state),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(colour(theme.t_3))
                    .whitespace_nowrap()
                    .children(parts.since),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .children(parts.acts),
            );
        let background = match (self.at, parts.failed) {
            (true, _) => Some(colour(theme.hover_paper)),
            _ => None,
        };
        div()
            .id(id.clone())
            .flex()
            .flex_col()
            .justify_center()
            .pl(px(10.))
            .pr(px(6.))
            .rounded(px(8.))
            .text_size(px(13.))
            .when(has_why, |row| row.pb(px(6.)))
            .when_some(background, |row, background| row.bg(background))
            .when(!self.at, |row| {
                row.hover(|style| style.bg(colour(theme.hover_faint)))
            })
            .when_some(self.on_point, |row, point| {
                row.on_mouse_move(move |_, window, cx| point(window, cx))
            })
            .child(line)
            .when_some(parts.why, |row, why| {
                // Under the line, from the name's column to the end.
                row.child(
                    div()
                        .mt(px(-6.))
                        .ml(px(16. + 10.))
                        .min_w(px(0.))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(12.))
                        .text_color(colour(theme.t_2))
                        .child(why),
                )
            })
    }
}

#[cfg(test)]
#[allow(
    dead_code,
    reason = "what the task bar's parts' tests draw in, as each is ported beside it"
)]
pub(crate) mod harness;
#[cfg(test)]
mod tests;
