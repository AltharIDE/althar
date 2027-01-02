//! The code a thread's agent names, as its screen draws it (the renderer's `shared/code/codeHost.tsx`): each name found
//! where the agent works is a chip, and a press on it opens the file beside the thread, on the conversation's workbench.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use althar_client::reads::Watch;
use althar_client::{HERE, Workspace};
use althar_contract::{CodeFound, CodeText};
use althar_kit::primitives::{Align, Button, ButtonSize, Menu, MenuItem, SplitButton, provided};
use althar_kit_reads::code as kit;
use althar_kit_reads::diff::DiffLine;
use althar_kit_reads::markdown::{blocks_of, code_names_in};
use althar_kit_reads::shell::{
    CodeShell, FoundNames, NameAt, Sought, ThreadShell, ThreadShellProvider, thread_shell,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Entity, IntoElement, KeyDownEvent, Keystroke,
    ParentElement as _, Pixels, RenderOnce, SharedString, Window, div,
};
use indexmap::IndexMap;
use jiff::Timestamp;
use serde::de::DeserializeOwned;

use super::code_host::{
    CodeHost, CodeMode, CodeOpen, CodePanel, CodeReading, CodeWhere, PanelAction, first_mode,
};
use super::finds::CodeAsks;
use super::named::{Named, place_among, step_among};
use super::open_in::{Editor, EditorChoice, WorkspaceEditors, text_in, text_more};
use super::picture_view::pictures;
use crate::model::Scope;
use crate::shared::code::kept_lines::lines_of;
use crate::shared::files::viewing::{Versions, file_viewer, shows};
use crate::views::live::Streams;

/// The item a message is, around what it says: its names are read as they were when it was said.
pub struct SaidIn(pub String);

/// The item a text of the thread's is, where its names are read as they are now: a report, a review's words.
pub struct NamedIn(pub String);

/// The thread's ways through the names in it that open code: its items in the order they read, and what goes to the next
/// name, or the last, as the screen that shows them does.
#[derive(Clone)]
pub struct Steps {
    pub items: Rc<[String]>,
    pub go: kit::OnStep,
}

/// ⌥↓ goes to the next of the code a thread names, and ⌥↑ to the last: whether it is either, and forward.
pub fn steps(keystroke: &Keystroke) -> Option<bool> {
    let alone = keystroke.modifiers.alt && keystroke.modifiers.number_of_modifiers() == 1;
    match keystroke.key.as_str() {
        "down" if alone => Some(true),
        "up" if alone => Some(false),
        _ => None,
    }
}

/// How many texts' names are kept found: those of the messages near the view, and some of those passed.
const KEPT: usize = 200;

/// The editor files open in: the first found here, until one is picked in this window.
#[derive(Default)]
pub struct PickedEditor(RefCell<Option<String>>);

impl EditorChoice for PickedEditor {
    fn editor(&self) -> Option<String> {
        self.0.borrow().clone()
    }

    fn set_editor(&self, editor: &str) {
        *self.0.borrow_mut() = Some(editor.to_owned());
    }
}

/// What the wire says of a name, as the kit takes it: they say it alike.
pub(crate) fn as_kit<T: DeserializeOwned>(found: &impl serde::Serialize) -> Option<T> {
    serde_json::from_value(serde_json::to_value(found).ok()?).ok()
}

fn kit_mode(mode: CodeMode) -> kit::CodeMode {
    match mode {
        CodeMode::Rendered => kit::CodeMode::Rendered,
        CodeMode::Now => kit::CodeMode::Now,
        CodeMode::Then => kit::CodeMode::Then,
        CodeMode::Change => kit::CodeMode::Change,
        CodeMode::Source => kit::CodeMode::Source,
    }
}

fn own_mode(mode: kit::CodeMode) -> CodeMode {
    match mode {
        kit::CodeMode::Rendered => CodeMode::Rendered,
        kit::CodeMode::Now => CodeMode::Now,
        kit::CodeMode::Then => CodeMode::Then,
        kit::CodeMode::Change => CodeMode::Change,
        kit::CodeMode::Source => CodeMode::Source,
    }
}

fn place_of(place: CodeWhere) -> kit::CodeWhere {
    kit::CodeWhere {
        kind: match place.kind {
            althar_contract::CodePlaceKind::Task => kit::WhereKind::Task,
            althar_contract::CodePlaceKind::Default => kit::WhereKind::Default,
        },
        branch: place.branch.into(),
        said: place.said.map(Into::into),
    }
}

pub(crate) fn read_of(text: &CodeText) -> kit::CodeRead {
    kit::CodeRead {
        text: text.text.clone().into(),
        from: u32::try_from(text.from).unwrap_or(1),
        total: text.total.get() as u32,
        cut: text.cut,
    }
}

/// What names name, watched.
pub type FoundWatch = Watch<HashMap<String, CodeFound>>;

/// A text's names, and whose text it is: the item they are read as they were for, and the one they stand in.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Names {
    said_in: Option<String>,
    named_in: Option<String>,
    names: Vec<SharedString>,
}
type Found = (Rc<HashMap<String, CodeFound>>, Rc<FoundNames>);

/// What a text's names name, as last read, and as the kit was last given it.
struct Asked {
    watch: FoundWatch,
    given: Option<Found>,
    /// What was found as its texts were last told so ([`CodeBeside::said`]).
    told: Option<Rc<HashMap<String, CodeFound>>>,
}

/// The panel's keys: M goes through a markdown file's ways, as a page, with what the task changed marked, and as its source,
/// and through a drawing's, a table's or a notebook's; Enter with the platform's key opens the file in the editor.
fn panel_keys(
    panel: &Rc<CodePanel>,
    shown: &kit::FoundCode,
    read: &Entity<Streams>,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    let ways: Vec<kit::CodeMode> = if kit::is_markdown(shown) || kit::is_written(shown) {
        let words = words().kit.thread.code_view;
        let ways = kit::modes_of(shown, &words).into_iter();
        ways.map(|way| way.mode).collect()
    } else {
        Vec::new()
    };
    let file = !matches!(shown, kit::FoundCode::Several { .. });
    let (panel, read) = (panel.clone(), read.clone());
    move |event, window, cx| {
        let (key, held) = (&event.keystroke.key, &event.keystroke.modifiers);
        if key == "m" && !held.platform && !held.control && !held.alt && !ways.is_empty() {
            let now = kit_mode(panel.mode());
            let at = ways.iter().position(|way| *way == now);
            panel.choose_mode(own_mode(ways[at.map_or(0, |at| (at + 1) % ways.len())]));
            read.update(cx, |_, cx| cx.notify());
            window.prevent_default();
        } else if key == "enter" && (held.platform || held.control) && file {
            panel.open_in_editor();
            window.prevent_default();
        }
    }
}

/// Open it in the editor files open in, or another from its menu, which becomes the one.
fn open_code_in(panel: &Rc<CodePanel>, main: &Editor, label: String) -> AnyElement {
    let others: Vec<Editor> = (panel.editors().list().editors().into_iter())
        .filter(|editor| editor.id != main.id)
        .collect();
    let opens = panel.clone();
    if others.is_empty() {
        return Button::new("code-open-in", label)
            .size(ButtonSize::Small)
            .on_click(move |_, _, _| opens.open_in_editor())
            .into_any_element();
    }
    let panel = panel.clone();
    SplitButton::new("code-open-in", label, text_more())
        .size(ButtonSize::Small)
        .on_click(move |_, _, _| opens.open_in_editor())
        .menu(move |trigger| {
            let menu = Menu::new("code-open-in-more", trigger, text_more()).align(Align::End);
            (others.into_iter())
                .fold(menu, |menu, editor| {
                    let panel = panel.clone();
                    menu.child(
                        MenuItem::new(text_in(&editor.name)).on_select(move |_, _, _| {
                            panel.editors().open(&editor.id, panel.found());
                        }),
                    )
                })
                .into_any_element()
        })
        .into_any_element()
}

/// What is beside the thread, given all the thread's parts are but what opens code.
#[derive(IntoElement)]
struct OnTop {
    code: Rc<CodeShell>,
    child: AnyElement,
}

impl RenderOnce for OnTop {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut shell = (*thread_shell()).clone();
        shell.code = Some(self.code);
        ThreadShellProvider::new(Rc::new(shell), self.child)
    }
}

/// The editors here that open a workspace elsewhere's files, by the workspace's id here; none for one they can't.
type EditorsOf = Rc<dyn Fn(&str) -> Option<Rc<dyn WorkspaceEditors>>>;

struct EditorsElsewhere(EditorsOf);

impl gpui_kit::Global for EditorsElsewhere {}

/// Gives the window the editors here for workspaces elsewhere, once as the app starts.
pub fn set_editors_elsewhere(
    of: impl Fn(&str) -> Option<Rc<dyn WorkspaceEditors>> + 'static,
    cx: &mut App,
) {
    cx.set_global(EditorsElsewhere(Rc::new(of)));
}

/// The editors here that open this workspace's files; none for this computer's own, whose runtime opens them.
pub fn editors_elsewhere(workspace: &str, cx: &App) -> Option<Rc<dyn WorkspaceEditors>> {
    cx.try_global::<EditorsElsewhere>()
        .and_then(|elsewhere| (elsewhere.0)(workspace))
}

/// Where a name stepped to is, for as long as the thread waits to be told ([`NameAt`]).
type WhereNamed = Weak<Cell<Option<Bounds<Pixels>>>>;

struct Beside {
    workspace: Rc<Workspace>,
    host: CodeHost,
    editors: Option<Rc<dyn WorkspaceEditors>>,
    choice: Rc<dyn EditorChoice>,
    asked: RefCell<IndexMap<Names, Asked>>,
    /// The names as the wire has them, by the kit's key for each: what a press on a chip opens.
    wire: RefCell<HashMap<SharedString, CodeFound>>,
    open: RefCell<Option<Rc<CodePanel>>>,
    /// What is under it beside the thread, which goes as another file is opened from the thread, or all is closed.
    clear_under: RefCell<Option<Rc<dyn Fn()>>>,
    /// The item the one open was pressed in, where it was pressed in the thread.
    from: RefCell<Option<String>>,
    /// The name stepped to, while the thread brings it into view.
    sought: RefCell<Option<(Named, WhereNamed)>>,
    steps: RefCell<Option<Steps>>,
    /// How often some names were found, or others for them, since.
    finds: Cell<u64>,
    /// The name pointed at, as its peek reads it.
    peeked: RefCell<Option<(SharedString, Rc<CodePanel>)>>,
    task_id: RefCell<Option<String>>,
    scope: Scope,
    /// What the file open reads is told here, which its panel alone reads as it draws: the conversation beside it is drawn
    /// again as a file opens and closes, and not as it is read.
    read_on: Scope,
    read: Entity<Streams>,
}

/// What a thread's parts are drawn by of its code ([`CodeBeside::said`]).
#[derive(Clone, Debug, PartialEq)]
pub struct CodeSaid {
    finds: u64,
    opened: Option<SharedString>,
    editor: Option<String>,
    sought: Option<(String, String, usize)>,
}

/// A thread's code: what its names name, and the file open beside it.
#[derive(Clone)]
pub struct CodeBeside(Rc<Beside>);

impl CodeBeside {
    /// `host`: the editors here for a workspace elsewhere; `choice`: the editor files open in.
    pub fn new(
        workspace: Rc<Workspace>,
        host: Option<Rc<dyn WorkspaceEditors>>,
        thread_id: &str,
        choice: Rc<dyn EditorChoice>,
        scope: &Scope,
        cx: &mut App,
    ) -> CodeBeside {
        let (read_on, read) = Streams::part_of(scope, cx);
        let away = workspace.id != HERE;
        CodeBeside(Rc::new(Beside {
            workspace: workspace.clone(),
            host: CodeHost::new(
                workspace,
                host.clone(),
                choice.clone(),
                thread_id,
                away,
                scope,
            ),
            editors: host,
            choice,
            asked: RefCell::default(),
            wire: RefCell::default(),
            open: RefCell::default(),
            clear_under: RefCell::default(),
            from: RefCell::default(),
            sought: RefCell::default(),
            steps: RefCell::default(),
            finds: Cell::default(),
            peeked: RefCell::default(),
            task_id: RefCell::default(),
            scope: scope.clone(),
            read_on,
            read,
        }))
    }

    /// The task whose changes its files are shown with.
    pub fn set_task(&self, task_id: Option<&str>) {
        let mut kept = self.0.task_id.borrow_mut();
        if kept.as_deref() != task_id {
            *kept = task_id.map(str::to_owned);
        }
    }

    /// The task its files are shown with the changes of.
    pub fn task(&self) -> Option<String> {
        self.0.task_id.borrow().clone()
    }

    /// Opens the file a path names, over what names it.
    pub fn open_over(&self, path: &str) {
        self.open_by_name(path, true);
    }

    /// Watches which file a path names, where the thread's agent works.
    pub fn find(&self, path: &str) -> FoundWatch {
        self.0.host.use_found(None, &[path.to_owned()])
    }

    pub fn is_open(&self) -> bool {
        self.0.open.borrow().is_some()
    }

    /// Closes the file open: whether one was.
    pub fn close(&self) -> bool {
        let was = self.0.open.borrow_mut().take().is_some();
        if was {
            self.0.scope.changed();
        }
        was
    }

    /// What opens under it, as the screen's documents do, goes by this.
    pub fn set_clear_under(&self, clear: impl Fn() + 'static) {
        *self.0.clear_under.borrow_mut() = Some(Rc::new(clear));
    }

    /// Whether the one open is on top of what it was opened from, which is there again once it goes back.
    pub fn is_on_top(&self) -> bool {
        (self.0.open.borrow().as_ref()).is_some_and(|panel| panel.on_top())
    }

    fn clears_under(&self) {
        let clear = self.0.clear_under.borrow().clone();
        if let Some(clear) = clear {
            clear();
        }
    }

    /// `on_top`: opened from what is beside the thread, over it; from the thread, in its place.
    fn open(&self, found: CodeFound, on_top: bool) {
        let panel = self.reads(found, on_top, &self.0.read_on);
        if !on_top {
            self.clears_under();
        }
        self.0.from.take();
        *self.0.open.borrow_mut() = Some(Rc::new(panel));
        self.0.scope.changed();
    }

    fn reads(&self, found: CodeFound, on_top: bool, scope: &Scope) -> CodePanel {
        self.0.host.panel_on(
            scope,
            CodeOpen { found, on_top },
            self.0.task_id.borrow().as_deref(),
            self.0.choice.clone(),
            self.0.editors.clone(),
        )
    }

    /// Opens a name that wasn't a chip, as one of several of a name, once it is found.
    fn open_by_name(&self, name: &str, on_top: bool) {
        let me = self.clone();
        (self.0.host).open_by_name(name, move |found| me.open(found, on_top));
    }

    /// What a text's `names` name: none while they are looked for.
    fn found(&self, names: &[SharedString]) -> Option<Rc<FoundNames>> {
        let said_in = provided::<SaidIn>().map(|said| said.0.clone());
        let named_in = (said_in.clone()).or_else(|| provided::<NamedIn>().map(|it| it.0.clone()));
        let key = Names {
            said_in,
            named_in,
            names: names.to_vec(),
        };
        let mut asked = self.0.asked.borrow_mut();
        if !asked.contains_key(&key) {
            let all: Vec<String> = names.iter().map(ToString::to_string).collect();
            let watch = self.0.host.use_found(key.said_in.as_deref(), &all);
            let told = watch.data();
            asked.insert(
                key.clone(),
                Asked {
                    watch,
                    given: None,
                    told,
                },
            );
            if asked.len() > KEPT {
                asked.shift_remove_index(0);
            }
        }
        let one = asked.get_mut(&key)?;
        let read = one.watch.data()?;
        if let Some((of, given)) = &one.given
            && Rc::ptr_eq(of, &read)
        {
            return Some(given.clone());
        }
        let mut wire = self.0.wire.borrow_mut();
        let given: FoundNames = read
            .iter()
            .filter_map(|(name, found)| {
                let shown: kit::FoundCode = as_kit(found)?;
                wire.insert(kit::code_key(&shown), found.clone());
                Some((name.clone().into(), shown))
            })
            .collect();
        let given = Rc::new(given);
        one.given = Some((read, given.clone()));
        Some(given)
    }

    /// `child`, beside the thread: the code its words name opens over it, with the way back to it.
    pub fn over(&self, child: impl IntoElement) -> AnyElement {
        OnTop {
            code: Rc::new(self.code_shell(true)),
            child: child.into_any_element(),
        }
        .into_any_element()
    }

    /// What of the thread's code its parts are drawn by: that is given them anew as it is another ([`CodeBeside::shell`]), and not
    /// for all that the thread is told of. What it opens and does it reads as it is pressed.
    pub fn said(&self) -> CodeSaid {
        for one in self.0.asked.borrow_mut().values_mut() {
            let now = one.watch.data();
            let same = match (&one.told, &now) {
                (Some(was), Some(now)) => Rc::ptr_eq(was, now),
                (was, now) => was.is_none() && now.is_none(),
            };
            if !same {
                one.told = now;
                self.0.finds.set(self.0.finds.get() + 1);
            }
        }
        let sought = self.0.sought.borrow();
        CodeSaid {
            finds: self.0.finds.get(),
            opened: self.opened_key(),
            editor: self.0.host.editors().list().main().map(|main| main.id),
            sought: (sought.as_ref()).map(|(named, at)| {
                (
                    named.said_in.clone(),
                    named.key.clone(),
                    at.as_ptr() as usize,
                )
            }),
        }
    }

    /// The reference open beside the thread, by its key.
    fn opened_key(&self) -> Option<SharedString> {
        (self.0.open.borrow().as_ref())
            .and_then(|panel| as_kit::<kit::FoundCode>(panel.found()))
            .map(|found| kit::code_key(&found))
    }

    /// What the thread's parts are given of its code.
    pub fn shell(&self) -> ThreadShell {
        ThreadShell {
            code: Some(Rc::new(self.code_shell(false))),
            ..ThreadShell::default()
        }
    }

    /// `on_top`: for the parts beside the thread, whose files open over them.
    pub fn code_shell(&self, on_top: bool) -> CodeShell {
        let (finds, opens, names, edits, closes, peeks) = (
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
        );
        let opened = self.opened_key();
        let main = self.0.host.editors().list().main();
        CodeShell {
            found: Rc::new(move |names, _, _| finds.found(names)),
            peek: Rc::new(move |found, _, _, _| peeks.peek(found, on_top)),
            open: Rc::new(move |found, chip, _, _| {
                opens.press(found, on_top);
                *opens.0.from.borrow_mut() = chip.and_then(|chip| opens.said_in(chip));
            }),
            open_by_name: Some(Rc::new(move |name, _, _, _| {
                names.open_by_name(name, on_top)
            })),
            open_in_editor: main.map(|main| {
                Rc::new(move |found: &kit::FoundCode, _: &mut Window, _: &mut App| {
                    if let Some(found) = edits.wire_of(found) {
                        edits.0.host.editors().open(&main.id, &found);
                    }
                }) as _
            }),
            opened,
            sought: self.sought(),
            close: Some(Rc::new(move |_, _| {
                closes.close();
            })),
        }
    }

    /// The name being brought into view, until it has been.
    fn sought(&self) -> Option<Sought> {
        let sought = self.0.sought.borrow();
        let (named, at) = sought.as_ref()?;
        Some(Sought {
            said_in: named.said_in.clone().into(),
            key: named.key.clone().into(),
            at: at.upgrade()?,
        })
    }

    fn wire_of(&self, found: &kit::FoundCode) -> Option<CodeFound> {
        self.0.wire.borrow().get(&kit::code_key(found)).cloned()
    }

    fn press(&self, found: &kit::FoundCode, on_top: bool) {
        if let Some(found) = self.wire_of(found) {
            self.open(found, on_top);
        }
    }

    /// The item a chip is in, whose words' id it is under.
    fn said_in(&self, chip: &ElementId) -> Option<String> {
        let chip = chip.to_string();
        let asked = self.0.asked.borrow();
        let mut said = asked.keys().filter_map(|key| key.named_in.as_deref());
        said.find(|said| chip.contains(*said)).map(str::to_owned)
    }

    /// The thread's ways through its names, as the screen draws the thread; none where it doesn't show.
    pub fn set_steps(&self, steps: Option<Steps>) {
        *self.0.steps.borrow_mut() = steps;
    }

    /// The names that open code in these items, in the order they read, as their texts were last found.
    fn names_in(&self, items: &[String]) -> Vec<Named> {
        let asked = self.0.asked.borrow();
        let said: HashMap<&str, (&Names, &Asked)> = (asked.iter())
            .filter_map(|(names, asked)| Some((names.named_in.as_deref()?, (names, asked))))
            .collect();
        let mut named = Vec::new();
        for item in items {
            let Some((key, asked)) = said.get(item.as_str()) else {
                continue;
            };
            let Some((_, found)) = &asked.given else {
                continue;
            };
            named.extend(key.names.iter().filter_map(|name| {
                Some(Named {
                    said_in: item.clone(),
                    key: kit::code_key(found.get(name)?).to_string(),
                })
            }));
        }
        named
    }

    /// The key of the one open.
    fn open_key(&self) -> Option<SharedString> {
        let open = self.0.open.borrow();
        let found = as_kit::<kit::FoundCode>(open.as_ref()?.found())?;
        Some(kit::code_key(&found))
    }

    /// Where the one open is among the thread's names, with the ways to the next and the last.
    fn nav(&self) -> Option<kit::Nav> {
        let steps = self.0.steps.borrow().clone()?;
        let names = self.names_in(&steps.items);
        let at = place_among(&names, self.0.from.borrow().as_deref(), &self.open_key()?)?;
        Some(kit::Nav {
            at: at + 1,
            of: names.len(),
            on_step: steps.go,
        })
    }

    /// Opens the thread's next name, or its last, that names other code: the item it is in, and where in the window it is
    /// once drawn, for the screen to bring into view.
    pub fn step(&self, items: &[String], forward: bool) -> Option<(String, NameAt)> {
        let names = self.names_in(items);
        let (from, key) = (self.0.from.borrow().clone(), self.open_key());
        let open = key.as_ref().map(|key| (from.as_deref(), key.as_ref()));
        let named = names[step_among(&names, open, forward)?].clone();
        let found = self.0.wire.borrow().get(named.key.as_str()).cloned()?;
        self.open(found, false);
        *self.0.from.borrow_mut() = Some(named.said_in.clone());
        let at = NameAt::default();
        *self.0.sought.borrow_mut() = Some((named.clone(), Rc::downgrade(&at)));
        Some((named.said_in, at))
    }

    /// The peek over a name: its lines as it first shows, where they were read from, and the ways on (`CodePeekOf`).
    fn peek(&self, found: &kit::FoundCode, on_top: bool) -> AnyElement {
        let Some(wire) = self.wire_of(found) else {
            return div().into_any_element();
        };
        let key = kit::code_key(found);
        let kept = self.0.peeked.borrow().clone();
        let panel = match kept.filter(|(of, _)| *of == key) {
            Some((_, panel)) => panel,
            None => {
                let mode = first_mode(&wire);
                let panel = Rc::new(self.reads(wire, on_top, &self.0.scope));
                panel.choose_mode(mode);
                *self.0.peeked.borrow_mut() = Some((key.clone(), panel.clone()));
                panel
            }
        };
        let goes = self.clone();
        let mut peek = kit::CodePeek::new(
            SharedString::from(format!("peek:{key}")),
            found.clone(),
            move |name, _, _| goes.open_by_name(name, false),
        )
        .place(panel.where_from(althar_words::clock::now()).map(place_of));
        peek = match panel.read() {
            CodeReading::Reading => peek,
            CodeReading::Failed => peek.read(None),
            CodeReading::Text(text) => peek.read(Some(read_of(&text))),
        };
        // Not from the coordinator's, which has no task: there a press on the name is the one way beside.
        if self.0.task_id.borrow().is_some() {
            let (opens, found) = (self.clone(), found.clone());
            peek = peek.on_beside(move |_, _| opens.press(&found, on_top));
        }
        if let Some(main) = self.0.host.editors().list().main()
            && matches!(found, kit::FoundCode::File(_))
        {
            peek = peek.editor(kit::Editor {
                label: Some(text_in(&main.name).into()),
                name: main.name.into(),
                on_open: Rc::new(move |_, _| panel.open_in_editor()),
            });
        }
        peek.into_any_element()
    }

    /// The path of the file open.
    pub fn shown_path(&self) -> Option<String> {
        match self.0.open.borrow().as_ref()?.found() {
            CodeFound::CodeFile(file) => Some(file.path.clone()),
            _ => None,
        }
    }

    /// The panel for the file open, at the workbench's `width`.
    /// `version` is what its file was last changed by, which the viewer reads it again for.
    pub fn panel(
        &self,
        width: f32,
        now: Timestamp,
        version: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let panel = self.0.open.borrow().clone()?;
        self.0.read.read(cx);
        let read = self.0.read.clone();
        let shown: kit::FoundCode = as_kit(panel.found())?;
        let (modes, goes, closes) = (panel.clone(), self.clone(), self.clone());
        let (on_top, backs) = (panel.on_top(), self.clone());
        let on_key = panel_keys(&panel, &shown, &read);
        let mut drawn = kit::CodePanel::new(
            SharedString::from(format!("code:{}", kit::code_key(&shown))),
            shown,
            kit_mode(panel.mode()),
            move |mode, _, cx| {
                modes.choose_mode(own_mode(mode));
                read.update(cx, |_, cx| cx.notify());
            },
            move |name, _, _| goes.open_by_name(name, on_top),
            move |_, _| {
                closes.close();
                closes.clears_under();
            },
        )
        .compact(width < 540.)
        .nav(self.nav())
        .place(panel.where_from(now).map(place_of))
        .on_key_down(on_key);
        if on_top {
            drawn = drawn.on_back(move |_, _| {
                backs.close();
            });
        }
        drawn = drawn.image(pictures(
            "code-pictures",
            &self.0.workspace,
            &self.0.scope,
            self.0.host.thread_id(),
            window,
            cx,
        ));
        drawn = match panel.read() {
            CodeReading::Reading => drawn,
            CodeReading::Failed => drawn.read(None),
            CodeReading::Text(text) => drawn.read(Some(read_of(&text))),
        };
        if let Some(change) = panel.change() {
            drawn = drawn
                .change(Some(lines_of(&change, |change| {
                    change.lines.iter().filter_map(as_kit::<DiffLine>).collect()
                })))
                .change_whole(change.whole);
        } else if panel.change_failed() {
            drawn = drawn.change(None);
        }
        // A picture, a PDF, a workbook: as what it is, for one this computer shows.
        if let Some((file, before, unopened)) = panel
            .asks(version)
            .filter(|(file, ..)| shows(&file.path, cx))
        {
            let id = SharedString::from(format!("code-file:{}", file.path));
            let versions = Versions {
                file: Some(file),
                before,
                unopened,
            };
            let opens = panel.in_app().map(|app| app.opens);
            let viewer = file_viewer(id, &self.0.workspace, versions, opens, window, cx);
            drawn = drawn.viewer(viewer);
        }
        if panel.action(f64::from(width)) == PanelAction::OwnApp {
            let (opens, label) = (panel.clone(), words().kit.files.file_viewer.open_app);
            drawn = drawn.actions([Button::new("code-open-app", label)
                .size(ButtonSize::Small)
                .on_click(move |_, _, _| opens.open_in_app())
                .into_any_element()]);
        }
        if let PanelAction::Editor { compact } = panel.action(f64::from(width))
            && let Some(main) = panel.editors().list().main()
        {
            let label = if compact {
                main.name.clone()
            } else {
                text_in(&main.name)
            };
            drawn = drawn.actions([open_code_in(&panel, &main, label)]);
        }
        Some(self.over(drawn))
    }
}

/// How many of the last things said in a thread are looked at as it is read ahead: more than show as it opens.
const LAST_SAID: usize = 8;

/// Finds what the last words of a task the person reaches for name, its items read: the web's screen drawn ahead asks it,
/// while one here is drawn as it first shows. Asked as they are once drawn: a message by the item it is ([`SaidIn`]), or by
/// none where it is a word on the way in a line of its work, as a step's report is.
pub fn find_ahead(workspace: &Workspace, thread_id: &str) {
    let snapshot = workspace.synced().snapshot();
    let Some(items) = snapshot.items.get(thread_id) else {
        return;
    };
    let mut said: Vec<(f64, Option<&str>, &str)> = (items.values())
        .filter_map(|shown| {
            let item = shown.item()?;
            let (content, at) = (&item["content"], item["sequence"].as_f64()?);
            match item["kind"].as_str()? {
                "agent_message" => Some((at, item["id"].as_str(), content["text"].as_str()?)),
                "step_result" => {
                    let built = content["built"].as_str();
                    Some((at, None, built.or(content["summary"].as_str())?))
                }
                _ => None,
            }
        })
        .collect();
    said.sort_by(|one, other| other.0.total_cmp(&one.0));
    said.truncate(LAST_SAID);
    let mut named: Vec<(Option<String>, Vec<String>)> = Vec::new();
    for (_, id, text) in said {
        let names: Vec<String> = (code_names_in(&blocks_of(text)).iter())
            .map(ToString::to_string)
            .collect();
        if !names.is_empty() {
            named.extend(id.map(|id| (Some(id.to_owned()), names.clone())));
            named.push((None, names));
        }
    }
    CodeAsks::new(workspace.calls(), workspace.reads(), workspace.runtime())
        .ahead(thread_id, &named);
}
