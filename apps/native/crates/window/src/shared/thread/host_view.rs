//! What a thread's screen offers the parts in it (the renderer's `ThreadHost.tsx`, the kit's `ThreadShell`): a picture opens
//! in the lightbox, with the rest of its set a key away; a document, a file, and the code an agent names open on the
//! conversation's workbench beside the thread, one at a time. A document is read again as the agent edits it, and so is a
//! file shown as what it is. A file opened while a document shows goes on top of it: closed, the document is back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::keys;
use althar_contract::FileSide;
use althar_contract::Lane;
use althar_kit_files::{FilePanel, FilePanelProps};
use althar_kit_reads::lightbox::Lightbox;
use althar_kit_reads::shell::{DocRef, ImageRef, ShownFile, ThreadShell};
use althar_kit_thread::doc_panel::{DocPanel, DocPanelProps};
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};
use jiff::Timestamp;

use super::table_document::TableDocument;
use super::view::PartReads;
use crate::model::Scope;
use crate::shared::code::view::CodeBeside;
use crate::shared::files::address::FileAsked;
use crate::shared::files::own_app::{OwnApp, viewed_in};
use crate::shared::files::shown::shows_file;
use crate::shared::files::viewing::{Versions, file_viewer};
use crate::shared::items::handed::is_table;
use crate::shared::thread::save_pictures::saves;

/// What each file of the thread's was last changed by, by its whole path.
pub type VersionOf<'a> = &'a dyn Fn(&str) -> String;

/// Opens what it was made for, elsewhere.
pub type OpenIt = Rc<dyn Fn(&mut Window, &mut App)>;

type EditorOf = Box<dyn Fn(&str) -> Option<OpenIt>>;

/// What a thread's screen gives the parts in it, kept for as long as nothing it is made of moved: a row is taken from the
/// last frame while it is given the same (`althar_kit::css::kept`), and what is made anew is another.
///
/// `K` is what it is made of: how often any model said it changed ([`crate::model::moved`]: what is open beside the thread,
/// and the editors there are), and what else its screen puts in it.
pub struct KeptShell<K>(Option<(K, Rc<ThreadShell>)>);

impl<K> Default for KeptShell<K> {
    fn default() -> KeptShell<K> {
        KeptShell(None)
    }
}

impl<K: PartialEq> KeptShell<K> {
    pub fn of(&mut self, of: K, make: impl FnOnce() -> ThreadShell) -> Rc<ThreadShell> {
        if let Some((was, shell)) = &self.0
            && *was == of
        {
            return shell.clone();
        }
        let shell = Rc::new(make());
        self.0 = Some((of, shell.clone()));
        shell
    }
}

/// What is open beside the thread, under the code open on top of it.
#[derive(Clone)]
enum Open {
    Document(DocRef),
    /// A CSV or TSV, as a table.
    Table(Rc<TableDocument>),
    File(ShownFile),
}

/// The pictures at full size: the set, the one it opened on, and which opening it is, as each starts afresh.
#[derive(Clone)]
struct Pictures {
    set: Vec<ImageRef>,
    at: usize,
    opening: usize,
}

struct Beside {
    workspace: Rc<Workspace>,
    thread_id: String,
    code: CodeBeside,
    reads: PartReads,
    editor: RefCell<Option<EditorOf>>,
    pictures: RefCell<Option<Pictures>>,
    openings: Cell<usize>,
    open: RefCell<Option<Open>>,
    /// A document just opened is read again, whatever was read of it before: its panel shows it as it is now.
    reopened: Cell<bool>,
    scope: Scope,
    own_app: Option<Rc<OwnApp>>,
    away: Cell<bool>,
}

/// A thread's host.
#[derive(Clone)]
pub struct ThreadHost(Rc<Beside>);

impl ThreadHost {
    pub fn new(
        workspace: Rc<Workspace>,
        thread_id: &str,
        code: CodeBeside,
        reads: PartReads,
        scope: &Scope,
    ) -> ThreadHost {
        let host = ThreadHost(Rc::new(Beside {
            editor: RefCell::default(),
            thread_id: thread_id.to_owned(),
            code,
            reads,
            pictures: RefCell::default(),
            openings: Cell::default(),
            open: RefCell::default(),
            reopened: Cell::default(),
            own_app: OwnApp::new(workspace.clone(), Some(thread_id), false, scope).map(Rc::new),
            away: Cell::new(true),
            workspace,
            scope: scope.clone(),
        }));
        let under = Rc::downgrade(&host.0);
        host.code().set_clear_under(move || {
            if let Some(under) = under.upgrade() {
                ThreadHost(under).shut();
            }
        });
        host
    }

    /// Whether the thread's files are elsewhere, as those of a task at work on a worker are, or it has none of its own.
    pub fn set_away(&self, away: bool) {
        self.0.away.set(away);
    }

    /// What opens the thread's files each in its own app: none where they aren't on this computer.
    pub fn own_app(&self) -> Option<Rc<OwnApp>> {
        self.0.own_app.clone().filter(|_| !self.0.away.get())
    }

    pub fn code(&self) -> &CodeBeside {
        &self.0.code
    }

    /// Whether anything is open beside the thread.
    pub fn is_open(&self) -> bool {
        self.0.code.is_open() || self.0.open.borrow().is_some()
    }

    /// What is open is as wide as a page: a file shown as what it is.
    pub fn is_page(&self) -> bool {
        match self.0.code.shown_path() {
            Some(path) => shows_file(&path),
            None => matches!(*self.0.open.borrow(), Some(Open::File(_))),
        }
    }

    /// Closes what is open on top: whether anything was.
    pub fn close(&self) -> bool {
        self.0.code.close() || self.shut()
    }

    pub fn close_all(&self) {
        self.0.code.close();
        self.shut();
    }

    fn shut(&self) -> bool {
        let was = self.0.open.borrow_mut().take().is_some();
        if was {
            self.0.scope.changed();
        }
        was
    }

    fn opens(&self, open: Open) {
        self.0.code.close();
        *self.0.open.borrow_mut() = Some(open);
        self.0.scope.changed();
    }

    /// What the coordinator's thread is given: it writes no documents, so none opens beside it, and a file does.
    pub fn shell_of_files(&self) -> ThreadShell {
        let files = self.clone();
        let mut shell = self.shell(false);
        shell.open_file = Some(Rc::new(move |file, _, _| files.opens(Open::File(file))));
        shell
    }

    /// What the thread's parts are given; `beside` false where there is nowhere beside it for a document or a file.
    pub fn shell(&self, beside: bool) -> ThreadShell {
        let pictures = self.clone();
        let mut shell = self.0.code.shell();
        shell.save_picture = Some(saves());
        shell.open_image = Some(Rc::new(move |image, set, _, _| {
            let set = set.unwrap_or_else(|| vec![image.clone()]);
            pictures.show(image, set);
        }));
        if beside {
            let (documents, files) = (self.clone(), self.clone());
            shell.open_doc = Some(Rc::new(move |doc, _, _| {
                documents.opens_document(doc);
            }));
            shell.open_file = Some(Rc::new(move |file, _, _| files.opens(Open::File(file))));
        }
        shell
    }

    fn show(&self, image: ImageRef, set: Vec<ImageRef>) {
        let at = set.iter().position(|one| *one == image).unwrap_or(0);
        let opening = self.0.openings.get() + 1;
        self.0.openings.set(opening);
        *self.0.pictures.borrow_mut() = Some(Pictures { set, at, opening });
        self.0.scope.changed();
    }

    /// The pictures at full size, while they are open.
    pub fn lightbox(&self) -> Option<Lightbox> {
        let Pictures { set, at, opening } = self.0.pictures.borrow().clone()?;
        let closes = self.clone();
        let id = SharedString::from(format!("lightbox:{opening}"));
        Some(
            Lightbox::new(id, set, move |_, _| {
                closes.0.pictures.take();
                closes.0.scope.changed();
            })
            .default_index(at)
            .on_save(saves()),
        )
    }

    /// What is open beside the thread, at the workbench's `width`. `code` is what the task's code was last changed by.
    pub fn panel(
        &self,
        width: f32,
        now: Timestamp,
        code: &str,
        version: VersionOf<'_>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if let Some(panel) = self.0.code.panel(width, now, code, window, cx) {
            return Some(panel);
        }
        let open = self.0.open.borrow().clone()?;
        let panel = match open {
            Open::Document(doc) => self.document(doc, version),
            Open::Table(table) => self.table(&table, version),
            Open::File(file) => self.file(&file, version, window, cx),
        };
        Some(self.0.code.over(panel))
    }

    fn opens_document(&self, doc: DocRef) {
        let source = doc.source.as_ref().or(doc.path.as_ref());
        let open = match source.filter(|source| is_table(source)) {
            None => {
                self.0.reopened.set(true);
                Open::Document(doc)
            }
            Some(source) => Open::Table(Rc::new(TableDocument::new(
                self.0.workspace.clone(),
                self.0.code.clone(),
                &self.0.thread_id,
                &doc,
                source.to_string(),
                &self.0.scope,
            ))),
        };
        self.opens(open);
    }

    /// What opens a document in the person's editor, by its path, where it opens in one.
    pub fn set_editor(&self, editor: impl Fn(&str) -> Option<OpenIt> + 'static) {
        *self.0.editor.borrow_mut() = Some(Box::new(editor));
    }

    fn in_editor(&self, path: &str) -> Option<OpenIt> {
        (self.0.editor.borrow().as_ref()?)(path)
    }

    /// A table: its rows, or its source.
    fn table(&self, table: &Rc<TableDocument>, version: VersionOf<'_>) -> AnyElement {
        let closes = self.clone();
        let panel = table.panel(&version(table.source()), move |_, _| {
            closes.shut();
        });
        match self.in_editor(table.source()) {
            Some(open) => panel.on_open(move |window, cx| open(window, cx)),
            None => panel,
        }
        .into_any_element()
    }

    /// A document as it was when it opened, then as it is now.
    fn document(&self, mut doc: DocRef, version: VersionOf<'_>) -> AnyElement {
        let closes = self.clone();
        let source = doc.source.clone().or_else(|| doc.path.clone());
        let mut props = DocPanelProps::default();
        let mut id = SharedString::from("document");
        if let Some(source) = source {
            id = format!("document:{source}").into();
            let version = version(&source);
            let read = (self.0.reads).document(&self.0.thread_id, &source, &version);
            if self.0.reopened.replace(false) {
                let key = keys::document(&self.0.thread_id, &source, &version).key;
                self.0.workspace.reads().refetch(&key, Lane::Immediate);
            }
            if let Some(read) = read.data() {
                doc.body = read.body.clone().into();
            } else if let Some(failed) = read.failed() {
                props.error = Some(failed.words().into());
            }
        }
        props.doc = doc;
        let open = (props.doc.source.as_ref().or(props.doc.path.as_ref()))
            .and_then(|source| self.in_editor(source));
        let panel = DocPanel::new(id, props, move |_, _| {
            closes.shut();
        });
        match open {
            Some(open) => panel.on_open(move |window, cx| open(window, cx)),
            None => panel,
        }
        .into_any_element()
    }

    /// A file as what it is: one sent with a message is Althar's copy of it, which never changes.
    fn file(
        &self,
        file: &ShownFile,
        version: VersionOf<'_>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let path = file.source.as_ref().unwrap_or(&file.path).to_string();
        let closes = self.clone();
        let id = SharedString::from(format!("file:{path}"));
        // One sent with a message is Althar's own copy, with no app to open it in.
        let own_app = self.own_app().filter(|_| !file.sent);
        let in_app = viewed_in(own_app.as_ref(), &path);
        let versions = Versions {
            file: Some(FileAsked {
                thread_id: self.0.thread_id.clone(),
                version: (!file.sent).then(|| version(&path)),
                side: file.sent.then_some(FileSide::Sent),
                name: Some(name_of(&file.path).to_owned()),
                path,
                jpeg: false,
            }),
            before: None,
            unopened: in_app.as_ref().is_some_and(|app| app.unopened),
        };
        let viewer = file_viewer(
            SharedString::from(format!("{id}:viewer")),
            &self.0.workspace,
            versions,
            in_app.as_ref().map(|app| app.opens.clone()),
            window,
            cx,
        );
        let props = FilePanelProps {
            path: file.path.to_string(),
            ..FilePanelProps::default()
        };
        let mut panel = FilePanel::new(id, props, move |_, _| {
            closes.shut();
        })
        .viewer(viewer);
        if let Some(app) = in_app {
            panel = panel.on_open(move |_, _| (app.opens)());
        }
        panel.into_any_element()
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
