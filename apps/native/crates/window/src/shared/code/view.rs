//! The code a thread's agent names, as its screen draws it (the renderer's `shared/code/codeHost.tsx`): each name found
//! where the agent works is a chip, and a press on it opens the file beside the thread, on the conversation's workbench.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{HERE, Workspace};
use althar_contract::{CodeFound, CodeText};
use althar_kit::primitives::{Button, ButtonSize, provided};
use althar_kit_reads::code as kit;
use althar_kit_reads::diff::DiffLine;
use althar_kit_reads::shell::{CodeShell, FoundNames, ThreadShell};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement, KeyDownEvent, SharedString, Window, div};
use indexmap::IndexMap;
use jiff::Timestamp;
use serde::de::DeserializeOwned;

use super::code_host::{
    CodeHost, CodeMode, CodeOpen, CodePanel, CodeReading, CodeWhere, PanelAction, first_mode,
};
use super::open_in::{EditorChoice, WorkspaceEditors, text_in};
use super::picture_view::pictures;
use crate::model::Scope;
use crate::shared::files::viewing::{Versions, file_viewer, shows};

/// The item a message is, around what it says: its names are read as they were when it was said.
pub struct SaidIn(pub String);

/// How many texts' names are kept found: those of the messages near the view, and some of those passed.
const KEPT: usize = 200;

/// The editor files open in: the first found here, until one is picked in this window.
// host: `preferences.editor`, once the window's screens have the shell's port.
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
fn as_kit<T: DeserializeOwned>(found: &impl serde::Serialize) -> Option<T> {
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

type Names = (Option<String>, Vec<SharedString>);
type Found = (Rc<HashMap<String, CodeFound>>, Rc<FoundNames>);

/// What a text's names name, as last read, and as the kit was last given it.
struct Asked {
    watch: FoundWatch,
    given: Option<Found>,
}

/// The panel's keys: M goes through a markdown file's ways, as a page, with what the task changed marked, and as its source,
/// and through a drawing's, a table's or a notebook's; Enter with the platform's key opens the file in the editor.
fn panel_keys(
    panel: &Rc<CodePanel>,
    shown: &kit::FoundCode,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    let ways: Vec<kit::CodeMode> = if kit::is_markdown(shown) || kit::is_written(shown) {
        let words = words().kit.thread.code_view;
        let ways = kit::modes_of(shown, &words).into_iter();
        ways.map(|way| way.mode).collect()
    } else {
        Vec::new()
    };
    let file = !matches!(shown, kit::FoundCode::Several { .. });
    let panel = panel.clone();
    move |event, window, _| {
        let (key, held) = (&event.keystroke.key, &event.keystroke.modifiers);
        if key == "m" && !held.platform && !held.control && !held.alt && !ways.is_empty() {
            let now = kit_mode(panel.mode());
            let at = ways.iter().position(|way| *way == now);
            panel.choose_mode(own_mode(ways[at.map_or(0, |at| (at + 1) % ways.len())]));
            window.prevent_default();
        } else if key == "enter" && (held.platform || held.control) && file {
            panel.open_in_editor();
            window.prevent_default();
        }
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

struct Beside {
    workspace: Rc<Workspace>,
    host: CodeHost,
    editors: Option<Rc<dyn WorkspaceEditors>>,
    choice: Rc<dyn EditorChoice>,
    asked: RefCell<IndexMap<Names, Asked>>,
    /// The names as the wire has them, by the kit's key for each: what a press on a chip opens.
    wire: RefCell<HashMap<SharedString, CodeFound>>,
    open: RefCell<Option<Rc<CodePanel>>>,
    /// The name pointed at, as its peek reads it.
    peeked: RefCell<Option<(SharedString, Rc<CodePanel>)>>,
    task_id: RefCell<Option<String>>,
    scope: Scope,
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
    ) -> CodeBeside {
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
            peeked: RefCell::default(),
            task_id: RefCell::default(),
            scope: scope.clone(),
        }))
    }

    /// The task whose changes its files are shown with.
    pub fn set_task(&self, task_id: Option<&str>) {
        let mut kept = self.0.task_id.borrow_mut();
        if kept.as_deref() != task_id {
            *kept = task_id.map(str::to_owned);
        }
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

    fn open(&self, found: CodeFound) {
        let panel = self.reads(found);
        *self.0.open.borrow_mut() = Some(Rc::new(panel));
        self.0.scope.changed();
    }

    fn reads(&self, found: CodeFound) -> CodePanel {
        self.0.host.panel(
            CodeOpen {
                found,
                on_top: false,
            },
            self.0.task_id.borrow().as_deref(),
            self.0.choice.clone(),
            self.0.editors.clone(),
        )
    }

    /// Opens a name that wasn't a chip, as one of several of a name, once it is found.
    fn open_by_name(&self, name: &str) {
        let me = self.clone();
        self.0.host.open_by_name(name, move |found| me.open(found));
    }

    /// What a text's `names` name: none while they are looked for.
    fn found(&self, names: &[SharedString]) -> Option<Rc<FoundNames>> {
        let said_in = provided::<SaidIn>().map(|said| said.0.clone());
        let key: Names = (said_in, names.to_vec());
        let mut asked = self.0.asked.borrow_mut();
        if !asked.contains_key(&key) {
            let all: Vec<String> = names.iter().map(ToString::to_string).collect();
            let watch = self.0.host.use_found(key.0.as_deref(), &all);
            asked.insert(key.clone(), Asked { watch, given: None });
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

    /// What the thread's parts are given of its code.
    pub fn shell(&self) -> ThreadShell {
        let (finds, opens, names, edits, closes, peeks) = (
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
            self.clone(),
        );
        let opened = self
            .0
            .open
            .borrow()
            .as_ref()
            .and_then(|panel| as_kit::<kit::FoundCode>(panel.found()))
            .map(|found| kit::code_key(&found));
        let main = self.0.host.editors().list().main();
        ThreadShell {
            code: Some(Rc::new(CodeShell {
                found: Rc::new(move |names, _, _| finds.found(names)),
                peek: Rc::new(move |found, _, _, _| peeks.peek(found)),
                open: Rc::new(move |found, _, _, _| opens.press(found)),
                open_by_name: Some(Rc::new(move |name, _, _, _| names.open_by_name(name))),
                open_in_editor: main.map(|main| {
                    Rc::new(move |found: &kit::FoundCode, _: &mut Window, _: &mut App| {
                        if let Some(found) = edits.wire_of(found) {
                            edits.0.host.editors().open(&main.id, &found);
                        }
                    }) as _
                }),
                opened,
                close: Some(Rc::new(move |_, _| {
                    closes.close();
                })),
            })),
            ..ThreadShell::default()
        }
    }

    fn wire_of(&self, found: &kit::FoundCode) -> Option<CodeFound> {
        self.0.wire.borrow().get(&kit::code_key(found)).cloned()
    }

    fn press(&self, found: &kit::FoundCode) {
        if let Some(found) = self.wire_of(found) {
            self.open(found);
        }
    }

    /// The peek over a name: its lines as it first shows, where they were read from, and the ways on (`CodePeekOf`).
    fn peek(&self, found: &kit::FoundCode) -> AnyElement {
        let Some(wire) = self.wire_of(found) else {
            return div().into_any_element();
        };
        let key = kit::code_key(found);
        let kept = self.0.peeked.borrow().clone();
        let panel = match kept.filter(|(of, _)| *of == key) {
            Some((_, panel)) => panel,
            None => {
                let mode = first_mode(&wire);
                let panel = Rc::new(self.reads(wire));
                panel.choose_mode(mode);
                *self.0.peeked.borrow_mut() = Some((key.clone(), panel.clone()));
                panel
            }
        };
        let goes = self.clone();
        let mut peek = kit::CodePeek::new(
            SharedString::from(format!("peek:{key}")),
            found.clone(),
            move |name, _, _| goes.open_by_name(name),
        )
        .place(panel.where_from(Timestamp::now()).map(place_of));
        peek = match panel.read() {
            CodeReading::Reading => peek,
            CodeReading::Failed => peek.read(None),
            CodeReading::Text(text) => peek.read(Some(read_of(&text))),
        };
        // Not from the coordinator's, which has no task: there a press on the name is the one way beside.
        if self.0.task_id.borrow().is_some() {
            let (opens, found) = (self.clone(), found.clone());
            peek = peek.on_beside(move |_, _| opens.press(&found));
        }
        if let Some(main) = self.0.host.editors().list().main()
            && matches!(found, kit::FoundCode::File(_))
        {
            peek = peek.editor(kit::Editor {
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
        let shown: kit::FoundCode = as_kit(panel.found())?;
        let (modes, goes, closes) = (panel.clone(), self.clone(), self.clone());
        let on_key = panel_keys(&panel, &shown);
        let mut drawn = kit::CodePanel::new(
            SharedString::from(format!("code:{}", kit::code_key(&shown))),
            shown,
            kit_mode(panel.mode()),
            move |mode, _, _| modes.choose_mode(own_mode(mode)),
            move |name, _, _| goes.open_by_name(name),
            move |_, _| {
                closes.close();
            },
        )
        .compact(width < 540.)
        .place(panel.where_from(now).map(place_of))
        .on_key_down(on_key);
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
                .change(Some(
                    change.lines.iter().filter_map(as_kit::<DiffLine>).collect(),
                ))
                .change_whole(change.whole);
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
            drawn = drawn.viewer(file_viewer(id, &self.0.workspace, versions, window, cx));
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
            let opens = panel.clone();
            drawn = drawn.actions([Button::new("code-open-in", label)
                .size(ButtonSize::Small)
                .on_click(move |_, _, _| opens.open_in_editor())
                .into_any_element()]);
        }
        Some(drawn.into_any_element())
    }
}
