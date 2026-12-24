//! `thread/Shell`: what a thread's host offers the parts inside it: a side panel for reading a document at full
//! size, a lightbox for an image, a step's own thread, the code an agent names. Each is optional. A part whose control
//! needs one the host does not offer leaves that control out, so a part renders on its own in a story, and never shows
//! a button that does nothing.
//!
//! The web gives it through a React context (`ThreadShellProvider`, `useThreadShell`); here a host wraps what it holds
//! in a [`ThreadShellProvider`], and a part reads it with [`thread_shell`] as it renders, as a part reads any context
//! the kit provides ([`althar_kit::primitives::Provide`]).
//!
//! A canvas's reference ([`CanvasRef`]) is `thread/Canvas/canvas.ts`' on the web; it is here, beside the host that
//! opens one, as the thread's canvas line is in `althar-kit-thread`, above this crate.

use std::{cell::Cell, collections::HashMap, fmt, rc::Rc};

use althar_kit::{
    foundations::vocabulary::StepState,
    primitives::{ModelInfo, Provide, provided},
};
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, IntoElement, Pixels, RenderOnce, SharedString, Task, Window,
};
use serde::Deserialize;

use crate::code::FoundCode;

/// A document the host opens at full size.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DocRef {
    pub title: Option<SharedString>,
    /// Where it is, as the person reads it.
    pub path: Option<SharedString>,
    /// Where the host reads it from, where that isn't its path as shown: its whole path, say.
    pub source: Option<SharedString>,
    /// The document, as markdown.
    pub body: SharedString,
    /// A CSV or TSV's rows as far as they were read, where it is one: it opens as a table, and its body is nothing.
    pub table: Option<TableRef>,
}

/// A file the host shows as what it is: a PDF, a workbook, a picture, a film.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShownFile {
    /// Where it is, as the person reads it; for one sent with a message, its name.
    pub path: SharedString,
    /// Where the host reads it from, where that isn't its path as shown.
    pub source: Option<SharedString>,
    /// It was sent with a message: `source` is its copy there.
    pub sent: bool,
}

/// A table's rows as far as they were read: its head, the first row, and the rows after it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TableRef {
    pub head: Vec<SharedString>,
    pub rows: Vec<Vec<SharedString>>,
    /// How many rows it has past its head; `None` while they are counted.
    pub total: Option<usize>,
}

/// Where an image stands, when the host knows before the picture loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImageStatus {
    Loading,
    Failed,
}

/// Something to draw in place of an image, when there is no `src` (`view: ReactNode`).
#[derive(Clone)]
pub struct ImageView(pub Rc<MakeView>);

/// What makes an [`ImageView`]'s element, each frame.
pub type MakeView = dyn Fn(&mut Window, &mut App) -> AnyElement;

impl ImageView {
    pub fn new(view: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> ImageView {
        ImageView(Rc::new(view))
    }

    /// The view, made for this frame.
    pub fn make(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        (self.0)(window, cx)
    }
}

impl fmt::Debug for ImageView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ImageView")
    }
}

impl PartialEq for ImageView {
    fn eq(&self, other: &ImageView) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// An image a part shows, and the lightbox opens at full size.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageRef {
    pub name: SharedString,
    /// An animated image, played only on request in the lightbox. `thumb` is its still poster.
    pub animated: bool,
    /// A known still poster; otherwise one is made from the first frame.
    pub poster: Option<SharedString>,
    pub meta: Option<SharedString>,
    /// What the picture shows, in words: its alternative text. Without it, its name.
    pub alt: Option<SharedString>,
    /// A caption to show in place of the name.
    pub label: Option<SharedString>,
    /// Where the image is, at full size.
    pub src: Option<SharedString>,
    /// Where its full-size original is, to save it, where `src` is a copy the host drew it from instead. Without it,
    /// `src`.
    pub original: Option<SharedString>,
    /// A smaller copy, for where it shows small, as in Shots. Without it, `src`.
    pub thumb: Option<SharedString>,
    /// Its size in pixels, when known, so its box has its shape before it loads.
    pub width: Option<f32>,
    pub height: Option<f32>,
    /// What the host already knows of it: still on its way, or not to be had (with `meta` saying why). Without it,
    /// the picture says itself as it loads.
    pub status: Option<ImageStatus>,
    /// Something to draw in place of an image, when there is no `src`. A story's element is made by the gallery.
    #[serde(skip)]
    pub view: Option<ImageView>,
}

/// How saving a picture went: kept, not wanted after all (the person cancelled), or not kept, with why in a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureSaved {
    Saved,
    Cancelled,
    Failed { why: SharedString },
}

/// A step of a task, whose own thread the host opens.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StepRef {
    pub id: SharedString,
    pub label: SharedString,
    pub model: Option<ModelInfo>,
    pub state: Option<StepState>,
}

/// How a canvas is drawn: a document, a diagram, an SVG, a picture, a file in the viewer (a PDF, a workbook), a page
/// of its own, or boards laid side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanvasKind {
    Markdown,
    Mermaid,
    Svg,
    Picture,
    File,
    Html,
    Boards,
}

/// One of the project's canvases (ADR-104), as a thread's part names it, to open it beside the conversation: a
/// version, or the latest.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasRef {
    pub canvas_id: SharedString,
    pub name: SharedString,
    pub title: SharedString,
    pub kind: CanvasKind,
    /// A version to open at; the latest where it is `None`.
    pub version: Option<u32>,
}

/// What a text's names name, by name: only those that are code.
pub type FoundNames = HashMap<SharedString, FoundCode>;

/// A handler the host gives, taking what it acts on.
pub type Handler<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// What the host does with a name's code, given the name pressed or hovered (`from`).
pub type CodeAction<R = ()> =
    Rc<dyn Fn(&FoundCode, Option<&ElementId>, &mut Window, &mut App) -> R>;

/// What a text's names name, asked of the host by the names.
pub type FindNames = Rc<dyn Fn(&[SharedString], &mut Window, &mut App) -> Option<Rc<FoundNames>>>;

/// Opens a file by the name a document's link gives, from where it was pressed.
pub type OpenByName = Rc<dyn Fn(&str, Option<&ElementId>, &mut Window, &mut App)>;

/// Opens a name's code in the person's editor.
pub type OpenInEditor = Rc<dyn Fn(&FoundCode, &mut Window, &mut App)>;

/// Closes what is open.
pub type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// Opens an image, with the set it belongs to.
pub type OpenImage = Rc<dyn Fn(ImageRef, Option<Vec<ImageRef>>, &mut Window, &mut App)>;

/// Saves a picture, saying how it went once it has.
pub type SavePicture = Rc<dyn Fn(ImageRef, &mut Window, &mut App) -> Task<PictureSaved>>;

/// What the host does with the code an agent names in what it says: finds what each name names, where the thread's
/// agent works; shows a peek at it; opens it beside the thread, or in the person's editor.
///
/// Where the web passes the element a name was pressed on (`from: HTMLElement`), the native kit passes that element's
/// id ([`ElementId`]), which stepping through the thread's names goes on from.
#[derive(Clone)]
pub struct CodeShell {
    /// What a text's names name, by name: only those that are code; `None` while the host looks. Asked once a frame by
    /// each text that has any such names, with the same names until its text changes (the web's `useFound` hook).
    pub found: FindNames,
    /// What the peek over a name holds, as the host fills a `CodePeek`; `from` is the name it is over.
    pub peek: CodeAction<AnyElement>,
    /// Opens it beside the thread; `from` is the name pressed, which stepping through the thread's names goes on
    /// from.
    pub open: CodeAction,
    /// Opens the file a path names, as it is found where the thread's agent works: from a document's link; `from` is
    /// where it was pressed.
    pub open_by_name: Option<OpenByName>,
    /// Opens it in the person's editor, as ⌘-click on its name does.
    pub open_in_editor: Option<OpenInEditor>,
    /// The reference open beside the thread, as its [`code_key`](crate::code::code_key): its chips show it open, and
    /// pressing one again closes it.
    pub opened: Option<SharedString>,
    /// The name to say where it is as it is drawn, for the thread to bring it into view: its key, and the item it is in.
    pub sought: Option<Sought>,
    pub close: Option<Close>,
}

/// A name of a thread's looked for: where it is, once it is drawn.
#[derive(Clone)]
pub struct Sought {
    pub said_in: SharedString,
    pub key: SharedString,
    pub at: NameAt,
}

/// Where a name is in the window, once it is drawn.
pub type NameAt = Rc<Cell<Option<Bounds<Pixels>>>>;

impl fmt::Debug for CodeShell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodeShell")
            .field("opened", &self.opened)
            .finish_non_exhaustive()
    }
}

/// What a link says it does, for assistive technology, where `open_link` takes it: one line for every link, or by
/// the link's address.
#[derive(Clone)]
pub enum LinkNote {
    Every(SharedString),
    By(Rc<dyn Fn(&str) -> SharedString>),
}

impl LinkNote {
    /// What the link to `href` says it does.
    pub fn of(&self, href: &str) -> SharedString {
        match self {
            LinkNote::Every(note) => note.clone(),
            LinkNote::By(note) => note(href),
        }
    }
}

impl fmt::Debug for LinkNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkNote::Every(note) => f.debug_tuple("Every").field(note).finish(),
            LinkNote::By(_) => f.write_str("By(..)"),
        }
    }
}

/// The host's services, for every part inside: each optional, as on the web.
#[derive(Clone, Default)]
pub struct ThreadShell {
    pub open_doc: Option<Handler<DocRef>>,
    /// Opens a file beside the thread, shown as what it is: a PDF, a workbook, a picture, a film.
    pub open_file: Option<Handler<ShownFile>>,
    /// Opens an image at full size; with the set it belongs to, such as a turn's screenshots, the others are a key
    /// away.
    pub open_image: Option<OpenImage>,
    /// Saves a picture's full-size original on this computer, where the person chooses, under a name made from its
    /// own. Without it, pictures offer no download.
    pub save_picture: Option<SavePicture>,
    pub open_step: Option<Handler<StepRef>>,
    /// The code an agent names: without it, a name in backticks is code text, as any other.
    pub code: Option<Rc<CodeShell>>,
    /// Opens a web link a message holds, as the host chooses: beside the conversation, or in the person's browser. A
    /// link pressed with a modifier, or with any button but the first, is left to open in a new tab. Without it,
    /// every link does.
    pub open_link: Option<Handler<SharedString>>,
    /// What a link says it does, for assistive technology, where `open_link` takes it.
    pub link_note: Option<LinkNote>,
    /// Opens one of the project's canvases beside the conversation (ADR-104): a line naming it is pressed.
    pub open_canvas: Option<Handler<CanvasRef>>,
    /// The canvas open beside the conversation, by its id: its lines show it open.
    pub opened_canvas: Option<SharedString>,
}

impl fmt::Debug for ThreadShell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThreadShell")
            .field("open_doc", &self.open_doc.is_some())
            .field("open_file", &self.open_file.is_some())
            .field("open_image", &self.open_image.is_some())
            .field("save_picture", &self.save_picture.is_some())
            .field("open_step", &self.open_step.is_some())
            .field("code", &self.code)
            .field("open_link", &self.open_link.is_some())
            .field("link_note", &self.link_note)
            .field("open_canvas", &self.open_canvas.is_some())
            .field("opened_canvas", &self.opened_canvas)
            .finish()
    }
}

/// The host's services, for every part inside (`ThreadShellProvider`): its child laid out as it is, as a context
/// wraps nothing of its own.
#[derive(IntoElement)]
pub struct ThreadShellProvider {
    value: Rc<ThreadShell>,
    child: AnyElement,
}

impl ThreadShellProvider {
    pub fn new(value: impl Into<Rc<ThreadShell>>, child: impl IntoElement) -> ThreadShellProvider {
        ThreadShellProvider {
            value: value.into(),
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for ThreadShellProvider {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Provide::new(self.value, self.child)
    }
}

/// The host's services for the part being made (`useThreadShell()`): an empty shell, offering nothing, outside any
/// provider.
pub fn thread_shell() -> Rc<ThreadShell> {
    provided::<ThreadShell>().unwrap_or_default()
}
