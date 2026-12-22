//! The project's status line along the foot of its screen and its tasks' (`features/foot/Foot.tsx`; decisions:
//! folders-and-runs, Terminals): there while it is shown, with a way to start a terminal where nothing runs yet. A press
//! raises the drawer on a run's output, with its ways (open, stop, run again, help me fix it, a terminal where it ran),
//! or on a terminal. Ctrl+` opens a terminal, in the task's worktree on a task's screen, else the project's repository,
//! or raises the last one, or lowers it; Ctrl+Shift+` always opens a new one, as in an editor.
//!
//! A project's store and its terminals are one for every screen of it ([`Foot`]); each screen draws them in a [`FootView`]
//! of its own. A run's address opens in the browser: the page beside a conversation comes with its screens.

use std::collections::HashMap;
use std::rc::{Rc, Weak};

use althar_client::Workspace;
use althar_client::live::Hearing;
use althar_contract::{HeardEvent, HeardLiveLaneEvent, Launch, RunProjectPayload, calls};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{
    Align, Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, Path, Placement,
};
use althar_kit_chrome::status_line::{
    RunMark, RunPhase, RunWords, StatusDrawer, StatusItem, StatusLine, address_of,
};
use althar_kit_chrome::terminal_view::TerminalView;
use althar_kit_thread::run_card::{RunConsole, RunOutput as KitOutput};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, FocusHandle, Global, IntoElement,
    Keystroke, ParentElement as _, Render, Styled as _, Subscription, Task, Window, div,
};
use jiff::Timestamp;

use super::shown::FootShown;
use super::store::{Choice, ChoiceKind, FootState, FootStore, FootTerminal, terminal_names};
use super::terminal::{KeptTerminal, TerminalOn};
use crate::features::project::worker_placement::worker_name_of;
use crate::model::Scope;
use crate::shared::cards::run_of::{RunOutput, RunOutputModel};
use crate::shared::composer::help_me_fix::{Ended, Fix};
use crate::shared::ticks::{Pace, Ticks};
use crate::state::Saved;
use crate::views::host;

static STYLES: Module = Module::new("renderer/features/foot/Foot.module.css");

/// How long a run that answers nowhere (an app's window) is taken as starting, then as running, in milliseconds.
const STARTING_FOR: i64 = 10_000;
/// What of the window the drawer leaves over it: the tabs, the screen's header and the line.
const KEPT_OVER: f32 = 44. + 110.;
const LEAST_ROOM: f32 = 160.;

/// A project's line and its terminals, one for every screen of the project.
pub struct Foot {
    store: FootStore,
    workspace: Rc<Workspace>,
    scope: Scope,
    /// Each terminal's screen, and which of its sessions it is.
    terminals: HashMap<String, (u64, KeptTerminal)>,
    /// Each terminal's focus, while the line has it.
    focus: HashMap<String, FocusHandle>,
    shown: FootShown,
    _live: Hearing,
    _telling: Task<()>,
}

/// The feet of the projects open, by their workspace; and whether the line shows, this window's own.
#[derive(Default)]
struct Feet {
    each: Vec<(Weak<Workspace>, String, Entity<Foot>)>,
    shown: Option<FootShown>,
}

impl Global for Feet {}

/// Whether the line along the window's foot shows, on every screen alike.
pub fn foot_shown(saved: &Saved, cx: &mut App) -> FootShown {
    cx.default_global::<Feet>()
        .shown
        .get_or_insert_with(|| FootShown::new(saved))
        .clone()
}

impl Foot {
    /// A project's, made as it is first asked for.
    fn of(
        workspace: &Rc<Workspace>,
        project_id: &str,
        saved: &Saved,
        cx: &mut App,
    ) -> Entity<Foot> {
        let shown = foot_shown(saved, cx);
        let feet = cx.default_global::<Feet>();
        feet.each.retain(|(of, _, _)| of.strong_count() > 0);
        let here = Rc::downgrade(workspace);
        let there = feet
            .each
            .iter()
            .find(|(of, project, _)| Weak::ptr_eq(of, &here) && project == project_id)
            .map(|(_, _, foot)| foot.clone());
        if let Some(foot) = there {
            return foot;
        }
        let foot = cx.new(|cx| Foot::new(workspace.clone(), project_id, saved, shown, cx));
        cx.default_global::<Feet>()
            .each
            .push((here, project_id.to_owned(), foot.clone()));
        foot
    }

    fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        saved: &Saved,
        shown: FootShown,
        cx: &mut Context<Foot>,
    ) -> Foot {
        let (changed, heard) = async_channel::unbounded::<()>();
        let scope = Scope::new(workspace.runtime().clone(), move || {
            let _ = changed.try_send(());
        });
        let _telling = cx.spawn(async move |this, cx| {
            while heard.recv().await.is_ok() {
                while heard.try_recv().is_ok() {}
                let told = this.update(cx, |this, cx| {
                    this.flow(cx);
                    cx.notify();
                });
                if told.is_err() {
                    break;
                }
            }
        });
        let store = FootStore::through(&scope, workspace.calls().clone(), saved, project_id);
        let hears = store.clone();
        let _live = workspace.live().listen(move |event| match event {
            HeardLiveLaneEvent::Launches(said) => hears.heard(&HeardEvent::Launches(said.clone())),
            HeardLiveLaneEvent::Terminals(said) => {
                hears.heard(&HeardEvent::Terminals(said.clone()));
            }
            _ => {}
        });
        // Said on every screen, wherever it was changed.
        let told = scope.clone();
        shown.listen(move || told.changed());
        Foot {
            store,
            // The hold on the workspace is only its store's: it goes as the workspace does.
            workspace,
            scope,
            terminals: HashMap::new(),
            focus: HashMap::new(),
            shown,
            _live,
            _telling,
        }
    }

    /// Gives each terminal what its shell printed, and lets go of those closed.
    fn flow(&mut self, cx: &mut App) {
        self.terminals.retain(|id, _| self.store.has_session(id));
        if !self.focus.is_empty() {
            let there = self.store.get().terminals;
            self.focus
                .retain(|id, _| there.iter().any(|one| one.id == *id));
        }
        for (id, (_, terminal)) in &self.terminals {
            let printed = self.store.take_printed(id);
            if !printed.is_empty() {
                terminal
                    .pane
                    .update(cx, |pane, cx| pane.write(&printed, cx));
            }
        }
    }

    /// A terminal's screen, made as it is first shown, and anew where its shell was attached afresh.
    fn terminal(&mut self, id: &str, name: &str, cx: &mut App) -> &KeptTerminal {
        let session = self.store.session_of(id);
        if self
            .terminals
            .get(id)
            .is_none_or(|(was, _)| *was != session)
        {
            let host = host(cx);
            let platform = host.platform();
            let (types, sizes, sized) = (
                self.store.clone(),
                self.store.clone(),
                std::cell::Cell::new(None),
            );
            let (typed_in, sized_in) = (id.to_owned(), id.to_owned());
            let on = TerminalOn {
                typed: Rc::new(move |data| types.typed(&typed_in, data)),
                sized: Rc::new(move |size| {
                    let before = sized.replace(Some(size));
                    if before == Some(size) {
                        return;
                    }
                    let (cols, rows) = (size.cols as i64, size.rows as i64);
                    // First drawn, its shell starts at the size it was drawn at.
                    if before.is_none() {
                        sizes.drawn(&sized_in, cols, rows);
                    }
                    sizes.resized(&sized_in, cols, rows);
                }),
                link: Rc::new(move |url, _| host.open_page(url)),
            };
            // The keys are the terminal's however often its shell is attached afresh.
            let focus = self
                .focus
                .entry(id.to_owned())
                .or_insert_with(|| cx.focus_handle())
                .clone();
            let kept = KeptTerminal::new(name.to_owned().into(), on, platform, focus, cx);
            self.terminals.insert(id.to_owned(), (session, kept));
            self.flow(cx);
        }
        &self.terminals[id].1
    }
}

/// Where a new terminal opens: the task's worktree, or the project's repository; and in words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FootAt {
    pub task_id: Option<String>,
    pub place: String,
}

/// Puts a prompt about a failed run in the screen's composer, unsent.
pub type OnHelp = Rc<dyn Fn(Fix, String, &mut App)>;
/// Runs it again where the screen keeps its card: whether it did.
pub type OnRunAgain = Rc<dyn Fn(&Launch, &mut App) -> bool>;

/// The line and its drawer, on one screen.
pub struct FootView {
    foot: Entity<Foot>,
    at: FootAt,
    project_id: String,
    on_help: Option<OnHelp>,
    on_run_again: OnRunAgain,
    /// What the run on show printed.
    output: Option<(String, RunOutputModel)>,
    /// A run that answers nowhere is taken as running after a while: the time is read again each second meanwhile.
    ticks: Ticks,
    _hearing: Subscription,
}

fn phase_of(launch: &Launch, now: i64) -> RunPhase {
    match &launch.ended {
        Some(ended) if ended.code.is_some_and(|code| code.get() == 0.) => RunPhase::Finished,
        Some(_) => RunPhase::Failed,
        None => {
            let started = launch
                .started_at
                .parse::<Timestamp>()
                .map_or(now, |at| at.as_millisecond());
            if launch.url.is_some() || now - started > STARTING_FOR {
                RunPhase::Up
            } else {
                RunPhase::Starting
            }
        }
    }
}

fn name_of(launch: &Launch) -> String {
    launch
        .label
        .clone()
        .unwrap_or_else(|| launch.command.clone())
}

fn code_of(launch: &Launch) -> Option<i32> {
    Some(launch.ended.as_ref()?.code?.get() as i32)
}

fn run_item(launch: &Launch, now: i64) -> StatusItem {
    let phase = phase_of(launch, now);
    StatusItem::Run {
        id: launch.id.clone(),
        name: name_of(launch),
        phase,
        url: launch.url.clone(),
        on: launch
            .worker_id
            .as_deref()
            .map(|id| worker_name_of(id, None)),
        code: code_of(launch).filter(|_| phase == RunPhase::Failed),
    }
}

/// The line's items: every run, then every terminal, numbered where two are in the same place.
fn items_of(state: &FootState, now: i64) -> Vec<StatusItem> {
    let names = names_of(state);
    let terminal = |one: &FootTerminal| StatusItem::Terminal {
        id: one.id.clone(),
        name: names.get(&one.id).cloned().unwrap_or_default(),
        busy: one.busy.then(|| one.title.clone()),
        code: one.exited.as_ref().map(|exited| exited.code.get() as i32),
    };
    state
        .launches
        .iter()
        .map(|launch| run_item(launch, now))
        .chain(state.terminals.iter().map(terminal))
        .collect()
}

fn names_of(state: &FootState) -> indexmap::IndexMap<String, String> {
    terminal_names(
        state
            .terminals
            .iter()
            .map(|one| (one.id.as_str(), one.r#where.as_str())),
    )
}

fn choice_of(state: &FootState, id: &str) -> Choice {
    if state.launches.iter().any(|one| one.id == id) {
        Choice::run(id)
    } else {
        Choice::terminal(id)
    }
}

impl FootView {
    pub fn new(
        workspace: &Rc<Workspace>,
        project_id: &str,
        at: FootAt,
        saved: &Saved,
        on_help: Option<OnHelp>,
        on_run_again: OnRunAgain,
        cx: &mut Context<FootView>,
    ) -> FootView {
        let foot = Foot::of(workspace, project_id, saved, cx);
        let ticks = Ticks::new(&foot.read(cx).scope);
        FootView {
            _hearing: cx.observe(&foot, |_, _, cx| cx.notify()),
            foot,
            at,
            project_id: project_id.to_owned(),
            on_help,
            on_run_again,
            output: None,
            ticks,
        }
    }

    /// Where a new terminal opens, as the screen learns it.
    pub fn set_at(&mut self, at: FootAt) {
        self.at = at;
    }

    /// Whether the line shows now.
    pub fn shown(&self, cx: &App) -> bool {
        self.foot.read(cx).shown.shown()
    }

    /// Shows the line along the foot, or hides it completely.
    pub fn toggle_shown(&self, cx: &App) {
        let shown = &self.foot.read(cx).shown;
        shown.set(!shown.shown());
    }

    /// Whether a key is the terminal's: Ctrl+`, with Shift or without.
    pub fn is_key(keystroke: &Keystroke) -> bool {
        let modifiers = keystroke.modifiers;
        matches!(keystroke.key.as_str(), "`" | "~")
            && modifiers.control
            && !modifiers.platform
            && !modifiers.alt
    }

    /// Ctrl+`: a new terminal where there is none here; else the last one, raised, or, raised already, lowered. With Shift,
    /// a new one always. Hidden, the line is as good as closed: the key brings it back with a terminal raised, never
    /// lowering one.
    pub fn pressed(&self, keystroke: &Keystroke, window: &mut Window, cx: &mut App) {
        let modifiers = keystroke.modifiers;
        let foot = self.foot.read(cx);
        let (store, shown) = (foot.store.clone(), foot.shown.clone());
        let was = shown.shown();
        shown.set(true);
        let state = store.get();
        let last = state.terminals.last().map(|one| one.id.clone());
        let raised = state.raised
            && (state.chosen.as_ref()).is_some_and(|one| one.kind == ChoiceKind::Terminal);
        match last {
            Some(last) if !modifiers.shift => {
                if was && raised {
                    store.lower();
                } else {
                    self.show_terminal(&last, window, cx);
                }
            }
            _ => self.open_terminal(self.at.task_id.as_deref(), None, &self.at.place, window, cx),
        }
    }

    /// Opens a terminal, raised, with the keys.
    fn open_terminal(
        &self,
        task_id: Option<&str>,
        launch_id: Option<&str>,
        place: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        let store = self.foot.read(cx).store.clone();
        let id = store.open_terminal(task_id, launch_id, place);
        self.take_keys(&id, window, cx);
    }

    fn show_terminal(&self, id: &str, window: &mut Window, cx: &mut App) {
        self.foot.read(cx).store.show(Choice::terminal(id));
        self.take_keys(id, window, cx);
    }

    /// A terminal raised has the keys, however many times it was before.
    fn take_keys(&self, id: &str, window: &mut Window, cx: &mut App) {
        let focus = self.foot.update(cx, |foot, cx| {
            let state = foot.store.get();
            let name = names_of(&state).get(id).cloned().unwrap_or_default();
            foot.terminal(id, &name, cx).focus.clone()
        });
        focus.focus(window, cx);
    }

    /// The run on show, its output read as it prints while it shows.
    fn output_of(&mut self, launch: Option<&Launch>, cx: &App) -> Option<RunOutput> {
        let Some(launch) = launch else {
            self.output = None;
            return None;
        };
        if self.output.as_ref().is_none_or(|(id, _)| *id != launch.id) {
            let foot = self.foot.read(cx);
            let model = RunOutputModel::new(foot.workspace.clone(), &foot.scope, &launch.id);
            self.output = Some((launch.id.clone(), model));
        }
        let (_, model) = self.output.as_ref()?;
        model.show(true, launch.ended.is_none());
        Some(model.output())
    }

    fn run_title(&self, launch: &Launch, now: i64) -> El {
        let item = run_item(launch, now);
        let phase = phase_of(launch, now);
        title()
            .element(RunMark::new("foot-run-mark", phase))
            .child(el(&STYLES, "name").tag("span").text(name_of(launch)))
            .child(
                el(&STYLES, "state")
                    .tag("span")
                    .element(RunWords::new(item)),
            )
            .child(
                el(&STYLES, "where").tag("span").text(
                    launch
                        .branch
                        .clone()
                        .unwrap_or_else(|| launch.r#where.clone()),
                ),
            )
    }

    fn terminal_title(&self, terminal: &FootTerminal, name: String) -> El {
        let mut title = title()
            .child(
                el(&STYLES, "faint")
                    .tag("span")
                    .element(Icon::new(IconName::Terminal).size(13.)),
            )
            .child(el(&STYLES, "name").tag("span").text(name));
        if terminal.busy {
            title = title.child(
                el(&STYLES, "state")
                    .tag("span")
                    .text(terminal.title.clone()),
            );
        }
        if !terminal.folder.is_empty() {
            title = title.child(
                el(&STYLES, "path")
                    .tag("span")
                    .element(Path::new("foot-folder", terminal.folder.clone())),
            );
        }
        title
    }

    /// A run's ways, at the end of the drawer's head.
    fn run_actions(&self, launch: &Launch, phase: RunPhase, cx: &mut Context<FootView>) -> El {
        let t = &words().app.projects.foot;
        let mut actions = ways();
        if let Some(url) = launch.url.clone().filter(|_| phase == RunPhase::Up) {
            let label = if launch.worker_id.is_none() || launch.shown.is_some() {
                t.open(&address_of(launch.shown.as_deref().unwrap_or(&url)))
            } else {
                t.open_preview.to_owned()
            };
            actions = actions.element(
                small("foot-open", IconName::External, label)
                    .on_click(move |_, _, cx| host(cx).open_page(&url)),
            );
        }
        if launch.worker_id.is_none() {
            let there = launch.clone();
            actions = actions.element(
                small("foot-terminal", IconName::Terminal, t.terminal_here).on_click(cx.listener(
                    move |this, _, window, cx| {
                        let place = there.branch.as_ref().unwrap_or(&there.r#where);
                        let task = there.task_id.as_deref();
                        this.open_terminal(task, Some(&there.id), place, window, cx);
                    },
                )),
            );
        }
        if phase == RunPhase::Failed
            && let Some(help) = self.on_help.clone()
        {
            let failed = launch.clone();
            actions = actions.element(
                Button::new("foot-help", t.help)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .icon(IconName::Agents)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The drawer covers the composer: down first, then the prompt there.
                        this.foot.read(cx).store.lower();
                        let output = match this.output.as_ref().map(|(_, model)| model.output()) {
                            Some(RunOutput::Text(text)) => text,
                            _ => String::new(),
                        };
                        help(fix_of(&failed), output, cx);
                    })),
            );
        }
        let store = self.foot.read(cx).store.clone();
        if launch.ended.is_none() {
            let id = launch.id.clone();
            return actions.element(
                Button::new("foot-stop", t.stop)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, _, _| store.dismiss(Choice::run(&id))),
            );
        }
        // A branch's run fetches it afresh to run again, which its card in the thread does.
        if launch.branch.is_none() {
            let again = launch.clone();
            actions = actions.element(
                Button::new("foot-again", t.again)
                    .size(ButtonSize::Small)
                    .on_click(cx.listener(move |this, _, _, cx| this.run_again(&again, cx))),
            );
        }
        actions
    }

    /// Runs it again where the screen keeps its card, else from here, its card nowhere.
    fn run_again(&self, launch: &Launch, cx: &mut App) {
        if (self.on_run_again)(launch, cx) {
            return;
        }
        let foot = self.foot.read(cx);
        let sent = foot
            .workspace
            .calls()
            .call::<calls::RunProject>(RunProjectPayload {
                command_id: althar_client::command_id(),
                project_id: self.project_id.clone(),
                task_id: launch.task_id.clone(),
                runnable_id: launch.runnable_id.clone(),
                ..RunProjectPayload::default()
            });
        // What it starts, or why it didn't, the line says as the runtime does.
        foot.scope.detach(async move {
            let _ = sent.await;
        });
    }
}

/// What the drawer's head says, each part apart as the head's own are (the kit's `.title`).
fn title() -> El {
    El::new()
        .style("display", "flex")
        .style("align-items", "center")
        .style("gap", "8px")
        .style("flex", "1")
        .style("min-width", "0")
}

/// The ways at its end, as the kit's `.actions` sets them.
fn ways() -> El {
    El::new()
        .style("display", "flex")
        .style("align-items", "center")
        .style("gap", "4px")
}

fn small(id: &'static str, icon: IconName, label: impl Into<gpui_kit::SharedString>) -> IconButton {
    IconButton::new(id, icon, label)
        .size(IconButtonSize::Small)
        .tooltip(Some(Placement::Above))
}

/// A run as its card says it, for Help me fix it.
fn fix_of(launch: &Launch) -> Fix {
    Fix {
        name: launch.label.clone(),
        command: launch.command.clone(),
        ended: launch.ended.as_ref().map(|ended| Ended {
            code: ended.code.map(|code| code.get()),
            ..Ended::default()
        }),
    }
}

impl Render for FootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<FootView>) -> impl IntoElement {
        if !self.shown(cx) {
            self.output = None;
            self.ticks.at(Pace::Never);
            return div().into_any_element();
        }
        let t = &words().app.projects.foot;
        let store = self.foot.read(cx).store.clone();
        let state = store.get();
        let now = Timestamp::now().as_millisecond();
        let waits = state
            .launches
            .iter()
            .any(|one| one.ended.is_none() && one.url.is_none());
        self.ticks
            .at(if waits { Pace::Seconds } else { Pace::Never });
        let chosen = state.chosen.as_ref().filter(|_| state.raised);
        let run = chosen
            .filter(|one| one.kind == ChoiceKind::Run)
            .and_then(|one| state.launches.iter().find(|launch| launch.id == one.id));
        let terminal = chosen
            .filter(|one| one.kind == ChoiceKind::Terminal)
            .and_then(|one| state.terminals.iter().find(|there| there.id == one.id));
        let output = self.output_of(run, cx);
        let drawn: Option<(El, El, AnyElement)> = match (run, terminal) {
            (Some(launch), _) => {
                let running = launch.ended.is_none();
                let mut console = RunConsole::new(
                    (ElementId::from("foot-console"), stable(&launch.id)),
                    launch.command.clone(),
                    match output.unwrap_or(RunOutput::Pending) {
                        RunOutput::Pending => KitOutput::default(),
                        RunOutput::Text(text) => KitOutput {
                            text: Some(text.into()),
                            error: None,
                        },
                        RunOutput::Error(why) => KitOutput {
                            text: None,
                            error: Some(why.into()),
                        },
                    },
                    running,
                )
                .fill(true);
                if let Some(code) = code_of(launch).filter(|code| *code != 0) {
                    console = console.exit(f64::from(code));
                }
                let phase = phase_of(launch, now);
                Some((
                    self.run_title(launch, now),
                    self.run_actions(launch, phase, cx),
                    console.into_any_element(),
                ))
            }
            (None, Some(there)) => {
                let name = names_of(&state).get(&there.id).cloned().unwrap_or_default();
                let session = self.foot.update(cx, |foot, cx| {
                    foot.terminal(&there.id, &name, cx).session.clone()
                });
                let beside = there.clone();
                let opens = ways().element(
                    small("foot-new-here", IconName::Plus, t.new_terminal_here).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.open_terminal(
                                beside.task_id.as_deref(),
                                beside.launch_id.as_deref(),
                                &beside.r#where,
                                window,
                                cx,
                            );
                        }),
                    ),
                );
                Some((
                    self.terminal_title(there, name),
                    opens,
                    el(&STYLES, "terminal")
                        // The web puts the class on the view itself; around it, it stretches it.
                        .style("display", "grid")
                        .element(
                            TerminalView::new(
                                (ElementId::from("foot-terminal"), stable(&there.id)),
                                session,
                            )
                            .auto_focus(true),
                        )
                        .into_any_element(),
                ))
            }
            _ => None,
        };
        let room = (f32::from(window.viewport_size().height) - KEPT_OVER).max(LEAST_ROOM);
        let mut foot = el(&STYLES, "foot");
        if let Some((title, actions, body)) = drawn {
            let (lowers, heightens) = (store.clone(), store.clone());
            let lowered = store.clone();
            let actions = actions.element(
                small("foot-lower", IconName::ChevronD, t.lower)
                    .kbd(t.lower_key)
                    .tooltip_align(Align::End)
                    .on_click(move |_, _, _| lowers.lower()),
            );
            foot = foot.element(
                StatusDrawer::new("foot-drawer", t.drawer, title, state.height as f32, room)
                    .actions(actions)
                    .on_height(move |height, _, _| heightens.set_height(f64::from(height)))
                    .on_lower(move |_, _| lowered.lower())
                    // The whole of the drawer's body: what fills it takes its height, which a share of an unsaid one
                    // doesn't give.
                    .child(div().absolute().top_0().left_0().size_full().child(body)),
            );
        }
        let me = cx.entity();
        let (presses, opens, dismisses) = (me.clone(), me, store.clone());
        foot.element(
            StatusLine::new("foot-line", items_of(&state, now))
                .chosen(chosen.map(|one| one.id.clone()))
                .on_press(move |id, window, cx| {
                    presses.clone().update(cx, |this, cx| {
                        let store = this.foot.read(cx).store.clone();
                        let choice = choice_of(&store.get(), id);
                        store.press(choice.clone());
                        if choice.kind == ChoiceKind::Terminal && store.get().raised {
                            this.take_keys(id, window, cx);
                        }
                    });
                })
                .on_dismiss(move |id, _, _| {
                    dismisses.dismiss(choice_of(&dismisses.get(), id));
                })
                .on_new_terminal(move |window, cx| {
                    opens.clone().update(cx, |this, cx| {
                        let at = this.at.clone();
                        this.open_terminal(at.task_id.as_deref(), None, &at.place, window, cx);
                    });
                })
                .new_terminal_kbd(t.terminal_key),
        )
        .into_any_element()
    }
}

/// An id a drawn part is known by, as one is drawn for each run or terminal.
fn stable(id: &str) -> gpui_kit::SharedString {
    id.to_owned().into()
}
