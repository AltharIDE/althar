//! What a thread's screen offers the parts in it (the renderer's `ThreadHost.tsx`, the kit's `ThreadShell`): a picture opens
//! in the lightbox, with the rest of its set a key away; a document, a file, and the code an agent names open on the
//! conversation's workbench beside the thread, one at a time. A document is read again as the agent edits it, and so is a
//! file shown as what it is. A file opened while a document shows goes on top of it: closed, the document is back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_contract::{CodeFound, FileSide, Lane};
use althar_kit_files::{FilePanel, FilePanelProps};
use althar_kit_reads::code::is_markdown_path;
use althar_kit_reads::diff::DiffLine;
use althar_kit_reads::lightbox::Lightbox;
use althar_kit_reads::markdown::MarkdownFile;
use althar_kit_reads::shell::{DocRef, ImageRef, ShownFile, ThreadShell};
use althar_kit_thread::doc_panel::{DocPanel, DocPanelProps};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};
use jiff::Timestamp;

use super::table_document::TableDocument;
use super::view::PartReads;
use crate::model::Scope;
use crate::shared::code::finds::{ChangedFile, ImagesFollow, change_read};
use crate::shared::code::picture_view::pictures;
use crate::shared::code::view::{CodeBeside, FoundWatch, as_kit};
use crate::shared::files::address::FileAsked;
use crate::shared::files::own_app::{OwnApp, viewed_in};
use crate::shared::files::shown::shows_file;
use crate::shared::files::viewing::{Versions, file_viewer};
use crate::shared::items::handed::{is_table, whole_path};
use crate::shared::thread::save_pictures::saves;

/// What each file of the thread's was last changed by, by its whole path.
pub type VersionOf<'a> = &'a dyn Fn(&str) -> String;

/// Opens what it was made for, elsewhere.
pub type OpenIt = Rc<dyn Fn(&mut Window, &mut App)>;

type EditorOf = Box<dyn Fn(&str) -> Option<OpenIt>>;

/// What a thread's screen gives the parts in it, kept for as long as nothing it is made of moved: a row is taken from the
/// last frame while it is given the same (`althar_kit::css::kept`), and what is made anew is another.
///
/// `K` is what it is made of: what of its code they are drawn by ([`CodeSaid`]: what is open beside the thread, the names found
/// and the editor there is), and what else its screen puts in it. Never how often anything changed: each message of a thread
/// is given it, and would be drawn again for all that an agent does.
///
/// [`CodeSaid`]: crate::shared::code::view::CodeSaid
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

/// Where the document open beside the thread is, and what the task changed in it.
struct Located {
    whole: String,
    version: String,
    found: FoundWatch,
    /// The file it was found to be, whose change is read.
    changed: Option<(String, Watch<ChangedFile>)>,
    /// Its pictures are read again as it is.
    _follow: ImagesFollow,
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
    /// The task's first worktree, which a path a card shows is from.
    worktree: RefCell<Option<String>>,
    located: RefCell<Option<Located>>,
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
            worktree: RefCell::default(),
            located: RefCell::default(),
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

    /// The task's first worktree, where it has one.
    pub fn set_worktree(&self, worktree: Option<&str>) {
        let mut kept = self.0.worktree.borrow_mut();
        if kept.as_deref() != worktree {
            *kept = worktree.map(str::to_owned);
        }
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
        self.0.located.take();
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
        let file = self.0.code.panel(width, now, code, window, cx);
        let open = self.0.open.borrow().clone();
        let under = open.map(|open| {
            let panel = match open {
                Open::Document(doc) => self.document(doc, version, window, cx),
                Open::Table(table) => self.table(&table, version),
                Open::File(file) => self.file(&file, version, window, cx),
            };
            self.0.code.over(panel)
        });
        match (file, under) {
            // What is under a file stays, not drawn, as the web's `hidden`: how far down it is, and what in it had the
            // focus, which Back gives back to the link pressed.
            (Some(file), Some(under)) => Some(
                div()
                    .size_full()
                    .child(file)
                    .child(div().hidden().child(under))
                    .into_any_element(),
            ),
            (file, under) => file.or(under),
        }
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
    fn document(
        &self,
        mut doc: DocRef,
        version: VersionOf<'_>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let closes = self.clone();
        let source = doc.source.clone().or_else(|| doc.path.clone());
        let mut props = DocPanelProps::default();
        let mut id = SharedString::from("document");
        // Its pictures and links are beside it, where it is.
        let mut path = (doc.path.as_ref())
            .filter(|path| !path.starts_with('/'))
            .map(ToString::to_string);
        if let Some(source) = source {
            id = format!("document:{source}").into();
            let version = version(&source);
            let read = (self.0.reads).document(&self.0.thread_id, &source, &version);
            if self.0.reopened.replace(false) {
                let key = keys::document(&self.0.thread_id, &source, &version).key;
                self.0.workspace.reads().refetch(&key, Lane::Immediate);
            }
            let (at, change) = self.located(&source, &version);
            path = at.or(path);
            props.change = change;
            if let Some(read) = read.data() {
                doc.body = read.body.clone().into();
            } else if let Some(failed) = read.failed() {
                props.error = Some(failed.words().into());
            }
        }
        props.doc = doc;
        let open = (props.doc.source.as_ref().or(props.doc.path.as_ref()))
            .and_then(|source| self.in_editor(source));
        let mut panel = DocPanel::new(id.clone(), props, move |_, _| {
            closes.shut();
        });
        if let Some(path) = path {
            let names = self.0.code.clone();
            panel = panel.file(MarkdownFile {
                folder: (path
                    .rsplit_once('/')
                    .map_or("", |(folder, _)| folder)
                    .to_owned())
                .into(),
                image: Some(pictures(
                    SharedString::from(format!("pictures:{id}")),
                    &self.0.workspace,
                    &self.0.scope,
                    &self.0.thread_id,
                    window,
                    cx,
                )),
                // A file it links to opens on top of it, with Back, as one named in the document's words does.
                open: Some(Rc::new(move |path, _, _| names.open_over(path))),
                ..MarkdownFile::default()
            });
        }
        match open {
            Some(open) => panel.on_open(move |window, cx| open(window, cx)),
            None => panel,
        }
        .into_any_element()
    }

    /// Which file a document is where the thread's agent works, by its path from the top of its repository, and what the task
    /// changed in the whole of it: a task of several repositories names its files by their repository's name, and a card
    /// shows a path from the first one's worktree, so neither is the path read by.
    fn located(&self, source: &str, version: &str) -> (Option<String>, Option<Vec<DiffLine>>) {
        let whole = whole_path(source, self.0.worktree.borrow().as_deref());
        if !is_markdown_path(&whole) {
            self.0.located.take();
            return (None, None);
        }
        let reads = self.0.workspace.reads();
        let mut kept = self.0.located.borrow_mut();
        let same = |at: &Located| at.whole == whole && at.version == version;
        if !kept.as_ref().is_some_and(same) {
            let page = keys::document(&self.0.thread_id, source, version).key;
            *kept = Some(Located {
                found: self.0.code.find(&whole),
                whole: whole.clone(),
                version: version.to_owned(),
                changed: None,
                _follow: ImagesFollow::new(reads, page),
            });
        }
        let Some(at) = kept.as_mut() else {
            return (None, None);
        };
        let found = at.found.data();
        let Some(CodeFound::CodeFile(file)) = found.as_ref().and_then(|found| found.get(&whole))
        else {
            return (None, None);
        };
        let task = (self.0.code.task()).filter(|_| file.changed.is_some());
        match task {
            None => at.changed = None,
            Some(task) if (at.changed.as_ref()).is_none_or(|(path, _)| *path != file.path) => {
                let told = self.0.scope.clone();
                let read = change_read(&task, &file.path, version);
                let watch = reads.watch(&read, true, move || told.landed());
                at.changed = Some((file.path.clone(), watch));
            }
            Some(_) => {}
        }
        // One read in hunks can't be marked on its page.
        let change = (at.changed.as_ref())
            .and_then(|(_, watch)| watch.data())
            .filter(|change| change.whole)
            .map(|change| change.lines.iter().filter_map(as_kit::<DiffLine>).collect());
        (Some(file.path.clone()), change)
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
