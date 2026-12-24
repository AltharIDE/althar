//! The code a thread's agent names, as the thread's screen offers it to the kit (the renderer's
//! `shared/code/codeHost.tsx`): what each name names, found where the agent works; the file beside the thread on a press,
//! in the panel on the conversation's workbench, read as it is now and, for the coordinator's, as it was when said; and in
//! the person's editor, the one Settings says, on ⌘-press or from the panel.
//!
//! What only the DOM did stays with the view: stepping through the thread's names with ⌥↓ and ⌥↑ (it clicks the chips
//! the page holds), the peek and panel's drawing, and the `M` key's ways through a file (the kit's `modesOf`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{HERE, Workspace, command_id};
use althar_contract::{
    CodeFile, CodeFileSinceNow, CodeFound, CodePlace, CodeText, OpenCodePayload,
    PlaceOfCodePayload, calls,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use jiff::Timestamp;

use super::finds::{ChangedFile, CodeAsks, change_read, code_keys, place_read, text_read};
use super::open_in::{EditorChoice, EditorList, WorkspaceEditors, open_on_workspace};
use crate::model::{Scope, State};
use crate::shared::files::address::FileAsked;
use crate::shared::files::own_app::{OwnApp, ViewedIn, viewed_in};
use crate::shared::files::shown::{ViewedFile, format_of, shows_file, viewed_file};
use crate::shared::words::ago;

/// How a file is shown: as it is, as it was when the message was said, or what its task changed in it. A markdown file is
/// also a page (`rendered`), `change` is that page with what changed marked, and `source` its source.
// kit: thread/CodeMode once ported
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeMode {
    Rendered,
    Now,
    Then,
    Change,
    Source,
}

/// What a name names, as one reference: its name and what it was found to be. The same name in two messages may name two
/// files, by the folders each names, or the same lines at two times; each is a reference of its own.
// kit: thread/codeKey once ported
pub fn code_key(found: &CodeFound) -> String {
    let parts: Vec<String> = match found {
        CodeFound::CodeFile(file) => vec![
            "file".into(),
            file.name.clone(),
            file.path.clone(),
            file.line.map(|line| line.to_string()).unwrap_or_default(),
            file.end.map(|end| end.to_string()).unwrap_or_default(),
            file.since
                .as_ref()
                .map(|since| since.commit.clone())
                .unwrap_or_default(),
        ],
        CodeFound::Missing(missing) => {
            vec!["missing".into(), missing.name.clone(), missing.path.clone()]
        }
        CodeFound::Several(several) => ["several".to_owned(), several.name.clone()]
            .into_iter()
            .chain(several.paths.iter().cloned())
            .collect(),
        #[allow(unreachable_patterns)]
        _ => Vec::new(),
    };
    parts.join("\n")
}

/// How it opens first: as it was when said, where the lines it named were rewritten since; else as it is.
// kit: thread/firstMode once ported
pub fn first_mode(found: &CodeFound) -> CodeMode {
    match found {
        CodeFound::CodeFile(file) if rewritten(file) => CodeMode::Then,
        _ => CodeMode::Now,
    }
}

/// Whether the lines a message named were rewritten since: the wire's `null`, where one left out says nothing of them.
fn rewritten(file: &CodeFile) -> bool {
    (file.since.as_ref()).is_some_and(|since| matches!(since.now, Some(None)))
}

/// Where the lines a message named are now, where its file changed since.
fn moved_to(file: &CodeFile) -> Option<&CodeFileSinceNow> {
    file.since.as_ref()?.now.as_ref()?.as_ref()
}

fn extension_of(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(_, tail)| tail.to_ascii_lowercase())
        .unwrap_or_default()
}

/// A markdown file the panel can show as a page.
// kit: thread/isMarkdown once ported
pub fn is_markdown(found: &CodeFound) -> bool {
    matches!(found, CodeFound::CodeFile(file) if file.content == althar_contract::CodeFileContent::Text
        && matches!(extension_of(&file.path).as_str(), "md" | "markdown"))
}

/// A file that is text and shows as something else first, where the host shows it: a drawing, a table, a notebook.
// kit: thread/isWritten once ported
pub fn is_written(found: &CodeFound) -> bool {
    matches!(found, CodeFound::CodeFile(file) if file.content == althar_contract::CodeFileContent::Text
        && matches!(extension_of(&file.path).as_str(), "svg" | "csv" | "tsv" | "ipynb"))
}

/// How the panel first shows a file: a markdown file as a page, with what the task changed in it marked where it changed
/// it, unless the lines named in it are what was asked for; a drawing, a table or a notebook as what it is.
// kit: thread/panelMode once ported
pub fn panel_mode(found: &CodeFound) -> CodeMode {
    match found {
        CodeFound::CodeFile(file) if file.line.is_none() => {
            if is_markdown(found) {
                if file.changed.is_none() {
                    CodeMode::Rendered
                } else {
                    CodeMode::Change
                }
            } else if is_written(found) {
                CodeMode::Rendered
            } else {
                first_mode(found)
            }
        }
        _ => first_mode(found),
    }
}

/// The lines to mark in what is shown: those named, followed to where they are now; none past the file's end, nor
/// rewritten.
// kit: thread/markOf once ported
pub fn mark_of(file: &CodeFile, mode: CodeMode) -> Option<(i64, i64)> {
    let line = file.line?;
    if file.since.is_none() && line as f64 > file.lines.get() {
        return None;
    }
    let named = Some((line, file.end.unwrap_or(line)));
    if mode == CodeMode::Then {
        return named;
    }
    if rewritten(file) {
        return None;
    }
    moved_to(file).map_or(named, |now| Some((now.line, now.end.unwrap_or(now.line))))
}

/// The line to open the file at in an editor: where the lines named are now.
// kit: thread/lineToOpen once ported
pub fn line_to_open(file: &CodeFile) -> Option<i64> {
    if let Some(now) = moved_to(file) {
        return Some(now.line);
    }
    file.line.filter(|line| *line as f64 <= file.lines.get())
}

/// Where it was read from: the task's folder on its branch, or the default branch; and when the message was said, in
/// words.
// kit: thread/CodeWhere once ported
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeWhere {
    pub kind: althar_contract::CodePlaceKind,
    pub branch: String,
    /// How long ago the message was said: "2h ago".
    pub said: Option<String>,
}

/// A file open beside the thread: what it names, and whether it went on top of the lead's document.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeOpen {
    pub found: CodeFound,
    pub on_top: bool,
}

/// Where a file was read from, for the words that say it: its repository's branch, and when the message was said.
pub fn where_of(place: Option<&CodePlace>, found: &CodeFound, now: Timestamp) -> Option<CodeWhere> {
    let place = place?;
    let path = match found {
        CodeFound::Several(_) => "",
        CodeFound::CodeFile(file) => &file.path,
        CodeFound::Missing(missing) => &missing.path,
        #[allow(unreachable_patterns)]
        _ => "",
    };
    let repository = if place.repositories.len() > 1 {
        place
            .repositories
            .iter()
            .find(|one| path.starts_with(&format!("{}/", one.slug)))
    } else {
        place.repositories.first()
    };
    let said = match found {
        CodeFound::CodeFile(file) => file.since.as_ref().map(|since| ago(&since.said, now)),
        _ => None,
    };
    Some(CodeWhere {
        kind: place.kind,
        branch: repository.map(|one| one.branch.clone()).unwrap_or_default(),
        said,
    })
}

/// Where a thread's file is opened: a file, an editor and a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCodeAt {
    pub thread_id: String,
    pub editor: String,
    pub path: String,
    pub line: Option<i64>,
}

/// Opens a thread's file in an editor here at a line: by this computer's own runtime, or, on another computer's
/// workspace, where the workspace says it is, over SSH. Whether it opened.
pub fn open_code_in(
    workspace: &Workspace,
    host: Option<Rc<dyn WorkspaceEditors>>,
    at: &OpenCodeAt,
) -> BoxedLocal<bool> {
    if workspace.id == HERE {
        let sent = workspace.calls().call::<calls::OpenCode>(OpenCodePayload {
            thread_id: at.thread_id.clone(),
            editor: at.editor.clone(),
            path: at.path.clone(),
            line: at.line,
            command_id: command_id(),
            ..Default::default()
        });
        return async move { sent.await.unwrap_or(false) }.boxed_local();
    }
    let place = workspace
        .calls()
        .call::<calls::PlaceOfCode>(PlaceOfCodePayload {
            thread_id: at.thread_id.clone(),
            path: at.path.clone(),
            ..Default::default()
        });
    let (editor, line) = (at.editor.clone(), at.line);
    async move {
        match place.await {
            Ok(place) => open_on_workspace(host.as_deref(), &editor, place.as_ref(), line).await,
            Err(_) => false,
        }
    }
    .boxed_local()
}

/// The editors here, the one files open in, and opening a thread's file in one, which then becomes the one
/// (`useCodeEditors`).
pub struct CodeEditors {
    workspace: Rc<Workspace>,
    host: Option<Rc<dyn WorkspaceEditors>>,
    list: EditorList,
    thread_id: String,
    scope: Scope,
}

impl CodeEditors {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Option<Rc<dyn WorkspaceEditors>>,
        choice: Rc<dyn EditorChoice>,
        thread_id: &str,
        scope: &Scope,
    ) -> CodeEditors {
        CodeEditors {
            list: EditorList::new(workspace.clone(), host.clone(), choice, scope),
            workspace,
            host,
            thread_id: thread_id.to_owned(),
            scope: scope.clone(),
        }
    }

    pub fn list(&self) -> &EditorList {
        &self.list
    }

    /// Opens what a name names in `editor`, which becomes the one files open in; at the line its lines are on now.
    pub fn open(&self, editor: &str, found: &CodeFound) {
        let (path, line) = match found {
            CodeFound::CodeFile(file) => (file.path.clone(), line_to_open(file)),
            CodeFound::Missing(missing) => (missing.path.clone(), None),
            _ => return,
        };
        self.list.choose(editor);
        let opened = open_code_in(
            &self.workspace,
            self.host.clone(),
            &OpenCodeAt {
                thread_id: self.thread_id.clone(),
                editor: editor.to_owned(),
                path,
                line,
            },
        );
        self.scope.detach(async move {
            opened.await;
        });
    }
}

/// A file's lines as read, in a way it is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum CodeReading {
    /// Nothing to read for it, or not yet.
    Reading,
    /// They couldn't be.
    Failed,
    Text(Rc<CodeText>),
}

/// What to read of a file to show it in `mode` (`useCodeRead`): none for what isn't text, nor for a changed markdown
/// file's Changes, which is drawn from its diff where that can be read.
pub fn code_read_of(
    thread_id: &str,
    found: &CodeFound,
    mode: CodeMode,
) -> Option<althar_client::Read<CodeText>> {
    let CodeFound::CodeFile(file) = found else {
        return None;
    };
    if file.content != althar_contract::CodeFileContent::Text {
        return None;
    }
    // A markdown file's Changes is drawn from its diff, but is the page as it is where that can't be read: its lines are
    // read too.
    if mode == CodeMode::Change && !is_markdown(found) {
        return None;
    }
    let commit = (mode == CodeMode::Then)
        .then(|| file.since.as_ref().map(|since| since.commit.clone()))
        .flatten();
    // Around the lines marked in the way it is shown: as they were, read as it was; else where they are now.
    let line = mark_of(file, mode)
        .map(|(line, _)| line)
        .or_else(|| line_to_open(file))
        .or(file.line);
    Some(text_read(thread_id, &file.path, commit.as_deref(), line))
}

/// What the panel beside a thread offers beside its file: the app its kind has, or an editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelAction {
    /// A PDF opens in the app its kind has.
    OwnApp,
    /// A drawing or a table is text too, and opens in an editor; narrow, the editor's name alone.
    Editor {
        compact: bool,
    },
    None,
}

/// A thread's code, for its screen: what a name names, found where the agent works, and the file open beside it (the
/// parts of `useCodeHost` that aren't the page's).
pub struct CodeHost {
    workspace: Rc<Workspace>,
    scope: Scope,
    thread_id: String,
    asks: CodeAsks,
    editors: CodeEditors,
    away: bool,
}

impl CodeHost {
    /// The thread whose code it is.
    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    pub fn new(
        workspace: Rc<Workspace>,
        host: Option<Rc<dyn WorkspaceEditors>>,
        choice: Rc<dyn EditorChoice>,
        thread_id: &str,
        away: bool,
        scope: &Scope,
    ) -> CodeHost {
        CodeHost {
            asks: CodeAsks::new(workspace.calls(), workspace.reads(), workspace.runtime()),
            editors: CodeEditors::new(workspace.clone(), host, choice, thread_id, scope),
            workspace,
            scope: scope.clone(),
            thread_id: thread_id.to_owned(),
            away,
        }
    }

    pub fn editors(&self) -> &CodeEditors {
        &self.editors
    }

    /// Watches what a message's names name (`useFound`, in the item the message is).
    pub fn use_found(
        &self,
        item_id: Option<&str>,
        names: &[String],
    ) -> Watch<HashMap<String, CodeFound>> {
        let told = self.scope.clone();
        self.workspace.reads().watch(
            &self.asks.found_read(&self.thread_id, item_id, names),
            true,
            move || told.changed(),
        )
    }

    /// Watches where the thread's agent works.
    pub fn place(&self) -> Watch<CodePlace> {
        let told = self.scope.clone();
        self.workspace
            .reads()
            .watch(&place_read(&self.thread_id), true, move || told.changed())
    }

    /// What a name that wasn't a chip names, as one of several of a name or one of nearly a missing one's: found, to be
    /// opened in the same place.
    pub fn found_by_name(&self, name: &str) -> BoxedLocal<Option<CodeFound>> {
        let read = self
            .asks
            .found_read(&self.thread_id, None, &[name.to_owned()]);
        let fetched = self
            .workspace
            .reads()
            .fetch(&read, althar_contract::Lane::Immediate);
        let name = name.to_owned();
        async move {
            let found = fetched.await.ok()?;
            found.get(&name).cloned()
        }
        .boxed_local()
    }

    /// Opens a name by its name, once it is found: `open` is told what it names.
    pub fn open_by_name(&self, name: &str, open: impl FnOnce(CodeFound) + 'static) {
        let found = self.found_by_name(name);
        self.scope.detach(async move {
            if let Some(found) = found.await {
                open(found);
            }
        });
    }

    /// The panel beside the thread for a file open.
    pub fn panel(
        &self,
        open: CodeOpen,
        task_id: Option<&str>,
        choice: Rc<dyn EditorChoice>,
        host: Option<Rc<dyn WorkspaceEditors>>,
    ) -> CodePanel {
        CodePanel::new(
            self.workspace.clone(),
            host,
            choice,
            &self.thread_id,
            task_id,
            self.away,
            open,
            &self.scope,
        )
    }
}

/// What is read for the mode the file is shown in.
struct Reading<T> {
    key: Option<althar_client::ReadKey>,
    watch: Option<Watch<T>>,
}

impl<T> Default for Reading<T> {
    fn default() -> Self {
        Reading {
            key: None,
            watch: None,
        }
    }
}

/// The panel beside the thread, for the file open: the way it shows it kept per file (`CodePanelOf`).
pub struct CodePanel {
    workspace: Rc<Workspace>,
    scope: Scope,
    thread_id: String,
    task_id: Option<String>,
    open: CodeOpen,
    kept: State<Option<(String, CodeMode)>>,
    text: RefCell<Reading<CodeText>>,
    change: RefCell<Reading<ChangedFile>>,
    editors: CodeEditors,
    own_app: Option<Rc<OwnApp>>,
    place: Watch<CodePlace>,
}

impl CodePanel {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workspace: Rc<Workspace>,
        host: Option<Rc<dyn WorkspaceEditors>>,
        choice: Rc<dyn EditorChoice>,
        thread_id: &str,
        task_id: Option<&str>,
        away: bool,
        open: CodeOpen,
        scope: &Scope,
    ) -> CodePanel {
        let told = scope.clone();
        let place = workspace
            .reads()
            .watch(&place_read(thread_id), true, move || told.changed());
        let panel = CodePanel {
            editors: CodeEditors::new(workspace.clone(), host, choice, thread_id, scope),
            own_app: OwnApp::new(workspace.clone(), Some(thread_id), away, scope).map(Rc::new),
            workspace,
            scope: scope.clone(),
            thread_id: thread_id.to_owned(),
            task_id: task_id.map(str::to_owned),
            open,
            kept: State::new(None, scope),
            text: RefCell::default(),
            change: RefCell::default(),
            place,
        };
        panel.refresh();
        panel
    }

    pub fn found(&self) -> &CodeFound {
        &self.open.found
    }

    /// Whether it went on top of what it was opened from.
    pub fn on_top(&self) -> bool {
        self.open.on_top
    }

    /// The way it is shown: the one the person chose for this file, else how the panel first shows it.
    pub fn mode(&self) -> CodeMode {
        match self.kept.get().as_ref() {
            Some((key, mode)) if *key == code_key(&self.open.found) => *mode,
            _ => panel_mode(&self.open.found),
        }
    }

    /// Shows it another way.
    pub fn choose_mode(&self, mode: CodeMode) {
        self.kept.set(Some((code_key(&self.open.found), mode)));
        self.refresh();
    }

    fn shows(&self) -> bool {
        matches!(&self.open.found, CodeFound::CodeFile(file) if shows_file(&file.path))
    }

    /// What the task changed, for Change, for a markdown file's Changes, which marks it on the page, and for its Source,
    /// the diff; and for a file shown as what it is, to show it as it was too.
    fn changes(&self) -> bool {
        let mode = self.mode();
        mode == CodeMode::Change
            || mode == CodeMode::Source
            || (self.shows()
                && matches!(&self.open.found, CodeFound::CodeFile(file) if file.changed.is_some()))
    }

    /// Reads what the way it is shown wants, and lets go of what it no longer does.
    fn refresh(&self) {
        let reads = self.workspace.reads();
        let mode = self.mode();
        let wanted = code_read_of(&self.thread_id, &self.open.found, mode);
        {
            let mut text = self.text.borrow_mut();
            if text.key.as_ref() != wanted.as_ref().map(|read| &read.key) {
                let told = self.scope.clone();
                text.key = wanted.as_ref().map(|read| read.key.clone());
                // The panel reads the file again as it opens: it shows the file as it is now.
                text.watch = wanted.as_ref().map(|read| {
                    let watch = reads.watch(read, true, move || told.changed());
                    reads.invalidate(
                        &read.key,
                        althar_client::reads::Again::Shown,
                        althar_contract::Lane::Immediate,
                    );
                    watch
                });
            }
        }
        let path = match &self.open.found {
            CodeFound::CodeFile(file) => file.path.clone(),
            _ => String::new(),
        };
        let wanted = match &self.task_id {
            Some(task) if self.changes() && !path.is_empty() => Some(change_read(task, &path, "")),
            _ => None,
        };
        let mut change = self.change.borrow_mut();
        if change.key.as_ref() != wanted.as_ref().map(|read| &read.key) {
            let told = self.scope.clone();
            change.key = wanted.as_ref().map(|read| read.key.clone());
            change.watch = wanted.as_ref().map(|read| {
                let watch = reads.watch(read, true, move || told.changed());
                reads.invalidate(
                    &read.key,
                    althar_client::reads::Again::Shown,
                    althar_contract::Lane::Immediate,
                );
                watch
            });
        }
    }

    /// The file's lines in the way it is shown: reading while read, failed where they couldn't be.
    pub fn read(&self) -> CodeReading {
        let text = self.text.borrow();
        match &text.watch {
            None => CodeReading::Reading,
            Some(watch) => match (watch.data(), watch.failed()) {
                (_, Some(_)) => CodeReading::Failed,
                (Some(data), None) => CodeReading::Text(data),
                (None, None) => CodeReading::Reading,
            },
        }
    }

    /// What the task changed in the file: none where it isn't read for the way it is shown, nor yet.
    pub fn change(&self) -> Option<Rc<ChangedFile>> {
        self.change.borrow().watch.as_ref()?.data()
    }

    /// Whether what the task changed couldn't be read, with nothing read of it before.
    pub fn change_failed(&self) -> bool {
        let change = self.change.borrow();
        (change.watch.as_ref())
            .is_some_and(|watch| watch.data().is_none() && watch.failed().is_some())
    }

    /// Where it was read from.
    pub fn where_from(&self, now: Timestamp) -> Option<CodeWhere> {
        where_of(self.place.data().as_deref(), &self.open.found, now)
    }

    /// The file for the viewer of what it is (a picture, a PDF): as it is, and as it was before the change where there is
    /// one to show; none for a file the window doesn't show as what it is.
    pub fn viewer(&self, version: &str) -> Option<(ViewedFile, Option<ViewedFile>, bool)> {
        let (now, before, unopened) = self.asks(version)?;
        Some((viewed_file(now), before.map(viewed_file), unopened))
    }

    /// What the viewer asks the workspace for: the file as it is, as it was before the change where there is one to show,
    /// and whether its own app didn't open.
    pub fn asks(&self, version: &str) -> Option<(FileAsked, Option<FileAsked>, bool)> {
        let CodeFound::CodeFile(file) = &self.open.found else {
            return None;
        };
        if !self.shows() {
            return None;
        }
        let now = FileAsked {
            thread_id: self.thread_id.clone(),
            path: file.path.clone(),
            version: Some(version.to_owned()),
            ..Default::default()
        };
        let before = match (&file.changed, self.change()) {
            (Some(_), Some(change)) => change.before.clone().map(|before| FileAsked {
                thread_id: self.thread_id.clone(),
                path: before,
                side: Some(althar_contract::FileSide::Before),
                ..Default::default()
            }),
            _ => None,
        };
        let unopened = viewed_in(self.own_app.as_ref(), &file.path)
            .map(|viewed| viewed.unopened)
            .unwrap_or(false);
        Some((now, before, unopened))
    }

    /// What it offers beside the file, at the workbench's `width`.
    pub fn action(&self, width: f64) -> PanelAction {
        let CodeFound::CodeFile(file) = &self.open.found else {
            return match &self.open.found {
                CodeFound::Several(_) => PanelAction::None,
                _ => PanelAction::Editor {
                    compact: width < 400.0,
                },
            };
        };
        // A PDF opens in the app its kind has; a drawing or a table is text too, and opens in an editor.
        if format_of(&file.path).is_some() && !is_written(&self.open.found) {
            return match self
                .own_app
                .as_ref()
                .is_some_and(|app| app.opens(&file.path))
            {
                true => PanelAction::OwnApp,
                false => PanelAction::None,
            };
        }
        PanelAction::Editor {
            compact: width < 400.0,
        }
    }

    /// The file's own app, for its viewer to offer where it can't show it.
    pub fn in_app(&self) -> Option<ViewedIn> {
        let CodeFound::CodeFile(file) = &self.open.found else {
            return None;
        };
        viewed_in(self.own_app.as_ref(), &file.path)
    }

    /// Opens the file in its own app.
    pub fn open_in_app(&self) {
        if let (Some(app), CodeFound::CodeFile(file)) = (&self.own_app, &self.open.found) {
            app.open(&file.path);
        }
    }

    /// ⌘↵: opens it in the editor files open in, where there is one and it names a file.
    pub fn open_in_editor(&self) {
        if let Some(main) = self.editors.list().main() {
            self.editors.open(&main.id, &self.open.found);
        }
    }

    pub fn editors(&self) -> &CodeEditors {
        &self.editors
    }
}

/// The keys the panel reads by, for a test to say them.
pub fn text_key(
    thread_id: &str,
    path: &str,
    commit: Option<&str>,
    line: Option<i64>,
) -> althar_client::ReadKey {
    code_keys::text(thread_id, path, commit, line)
}
