//! What a thread's screen offers the parts in it (the renderer's `ThreadHost.tsx`, the kit's `ThreadShell`): a picture opens
//! in the lightbox, with the rest of its set a key away; a document, a file, and the code an agent names open on the
//! conversation's workbench beside the thread, one at a time. A document is read again as the agent edits it, and so is a
//! file shown as what it is. A file opened while a document shows goes on top of it: closed, the document is back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::FileSide;
use althar_kit::primitives::Edge;
use althar_kit_files::{FilePanel, FilePanelProps};
use althar_kit_reads::lightbox::Lightbox;
use althar_kit_reads::shell::{DocRef, ImageRef, ShownFile, ThreadShell};
use althar_kit_thread::doc_panel::{DocPanel, DocPanelProps};
use althar_kit_thread::part::Held;
use althar_kit_thread::workbench::Workbench;
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};
use jiff::Timestamp;

use super::view::PartReads;
use crate::model::Scope;
use crate::shared::code::bench::BenchWidth;
use crate::shared::code::view::CodeBeside;
use crate::shared::files::address::FileAsked;
use crate::shared::files::own_app::OwnApp;
use crate::shared::files::viewing::{Versions, file_viewer};
use crate::shared::thread::save_pictures::saves;

/// What each file of the thread's was last changed by, by its whole path.
pub type VersionOf<'a> = &'a dyn Fn(&str) -> String;

/// What a workbench opens over: how much room is there, how much of it is left to it, and the edge it is dragged by, the
/// far one from the conversation.
#[derive(Clone, Copy)]
pub struct Over {
    pub room: f64,
    pub keep: f64,
    pub edge: Edge,
}

/// What is open beside the thread, under the code open on top of it.
#[derive(Clone)]
enum Open {
    Document(DocRef),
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
    pictures: RefCell<Option<Pictures>>,
    openings: Cell<usize>,
    open: RefCell<Option<Open>>,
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
        ThreadHost(Rc::new(Beside {
            thread_id: thread_id.to_owned(),
            code,
            reads,
            pictures: RefCell::default(),
            openings: Cell::default(),
            open: RefCell::default(),
            own_app: OwnApp::new(workspace.clone(), Some(thread_id), false, scope).map(Rc::new),
            away: Cell::new(true),
            workspace,
            scope: scope.clone(),
        }))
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
                documents.opens(Open::Document(doc))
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
        Some(match open {
            Open::Document(doc) => self.document(doc, version),
            Open::File(file) => self.file(&file, version, window, cx),
        })
    }

    /// What is open beside the thread on its workbench, and how wide that is: as the person drew it, within the window; or
    /// `over` something, as the board beside a conversation.
    #[allow(clippy::too_many_arguments)]
    pub fn workbench(
        &self,
        id: &'static str,
        bench: &Rc<BenchWidth>,
        over: Option<Over>,
        now: Timestamp,
        code: &str,
        version: VersionOf<'_>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(f32, Workbench)> {
        bench.resized(f64::from(f32::from(window.viewport_size().width)));
        let wanted = bench.width(over.map(|over| over.room));
        // Where it would leave less than `keep` of what it is over, it takes the whole room.
        let whole = over.is_some_and(|over| wanted > over.room - over.keep);
        let room = over.map(|over| match whole {
            true => over.room,
            false => over.room - over.keep,
        });
        let (max, min) = match (whole, room) {
            (true, Some(room)) => (room, room),
            _ => (bench.max(room), bench.min()),
        };
        let width = if whole { max } else { wanted } as f32;
        let panel = self.panel(width, now, code, version, window, cx)?;
        let (sets, keeps, resets) = (bench.clone(), bench.clone(), bench.clone());
        let drawn = Workbench::new(id, width, min as f32, max as f32)
            .edge(over.map_or(Edge::Start, |over| over.edge))
            .held([Held::Any(panel)])
            .on_width(move |width, _, _| sets.set(f64::from(width)))
            .on_commit(move |width, _, _| keeps.keep(f64::from(width)))
            .on_reset(move |_, _| resets.reset());
        Some((width, drawn))
    }

    /// A document as it was when it opened, then as it is now.
    fn document(&self, mut doc: DocRef, version: VersionOf<'_>) -> AnyElement {
        let closes = self.clone();
        let source = doc.source.clone().or_else(|| doc.path.clone());
        let mut props = DocPanelProps::default();
        let mut id = SharedString::from("document");
        if let Some(source) = source {
            id = format!("document:{source}").into();
            let read = (self.0.reads).document(&self.0.thread_id, &source, &version(&source));
            if let Some(read) = read.data() {
                doc.body = read.body.clone().into();
            } else if let Some(failed) = read.failed() {
                props.error = Some(failed.words().into());
            }
        }
        props.doc = doc;
        DocPanel::new(id, props, move |_, _| {
            closes.shut();
        })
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
        let own_app = (self.own_app()).filter(|app| !file.sent && app.opens(&path));
        let opened = path.clone();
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
            unopened: own_app.as_ref().is_some_and(|app| app.unopened(&opened)),
        };
        let viewer = file_viewer(
            SharedString::from(format!("{id}:viewer")),
            &self.0.workspace,
            versions,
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
        if let Some(app) = own_app {
            panel = panel.on_open(move |_, _| app.open(&opened));
        }
        panel.into_any_element()
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
