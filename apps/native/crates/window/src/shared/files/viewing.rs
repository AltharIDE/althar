//! A thread's file shown as what it is, beside its conversation or in what its task changed (the renderer's
//! `files/FileViewer` on `althar-file:`): a picture drawn here, and a PDF, a workbook, a video on the app's page for them.
//! Its bytes come from its workspace a piece at a time, as it is now or as it was before the change, so a workspace on
//! another computer shows its files too: a picture's whole, and the page's as it wants them.

use std::io;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::{Failed, Workspace};
use althar_contract::{ErrorCode, FilePiece, ReadCanvasPiecePayload, ReadFilePiecePayload, calls};
use althar_kit::css::El;
use althar_kit::primitives::{Problem, Segmented, SegmentedOption, Skeleton, SkeletonShape};
use althar_kit_files::{ImageView, OnOpen, Retry, bar, failed};
use althar_words::words;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{
    AnyElement, AnyView, App, AsyncApp, Context, ElementId, Image, ImageFormat,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, WeakEntity, Window, div, px,
};

use super::address::FileAsked;
use super::shown::{name_of, shows_file};
use crate::features::browser::host::{self, FileAt, FilePieces};

/// How much of a file is read at a time (the contract's `FILE_PIECE`).
const PIECE: i64 = 2 * 1024 * 1024;

/// The largest picture drawn here. Electron's page has no such limit; here one is held whole, and its decoder takes no more.
const PICTURE_BYTES: i64 = 512 * 1024 * 1024;

/// A file and, for one a change was made to, the file before it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Versions {
    /// None where the change deleted it.
    pub file: Option<FileAsked>,
    /// None where the change added it, or there is none to show.
    pub before: Option<FileAsked>,
    /// Its own app was asked for and didn't open.
    pub unopened: bool,
}

fn picture_format(name: &str) -> Option<ImageFormat> {
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "svg" => ImageFormat::Svg,
        "bmp" => ImageFormat::Bmp,
        "ico" => ImageFormat::Ico,
        _ => return None,
    })
}

/// Whether this computer shows a file as what it is: pictures always, the rest where the app has a page for them.
pub fn shows(path: &str, cx: &App) -> bool {
    picture_format(path).is_some() || (shows_file(path) && host::host(cx).is_some())
}

/// Why a file can't be shown, in words, and whether another try can help.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub said: &'static str,
    pub again: bool,
}

impl From<&'static str> for Trouble {
    fn from(said: &'static str) -> Trouble {
        Trouble { said, again: true }
    }
}

fn too_large() -> Trouble {
    Trouble {
        said: words().kit.files.file_viewer.trouble.too_large,
        again: false,
    }
}

fn trouble_of(failed: &Failed) -> Trouble {
    let said = &words().kit.files.file_viewer.trouble;
    match &failed.error().code {
        Some(ErrorCode::NotFound(_)) => said.gone.into(),
        Some(ErrorCode::DocumentRefused(_)) => too_large(),
        _ => said.away.into(),
    }
}

/// What a workspace gives the bytes of a piece at a time: a thread's file, or a version of a canvas that is one.
#[derive(Clone)]
pub enum Source {
    File(FileAsked),
    Canvas { canvas_id: String, number: u32 },
}

impl Source {
    /// A piece of it as its workspace has it: of the version read first, where one was.
    async fn piece(
        &self,
        workspace: &Workspace,
        offset: i64,
        length: i64,
        version: Option<String>,
    ) -> Result<FilePiece, Failed> {
        let calls = workspace.calls();
        match self {
            Source::File(asked) => {
                let wanted = ReadFilePiecePayload {
                    thread_id: asked.thread_id.clone(),
                    path: asked.path.clone(),
                    side: asked.side,
                    offset,
                    length,
                    version,
                    ..Default::default()
                };
                calls.call::<calls::ReadFilePiece>(wanted).await
            }
            Source::Canvas { canvas_id, number } => {
                let wanted = ReadCanvasPiecePayload {
                    canvas_id: canvas_id.clone(),
                    number: i64::from(*number),
                    offset,
                    length,
                    version,
                    ..Default::default()
                };
                calls.call::<calls::ReadCanvasPiece>(wanted).await
            }
        }
    }
}

/// Reads a picture whole from its workspace.
pub async fn read_whole(
    workspace: &Workspace,
    asked: &Source,
    cx: &mut AsyncApp,
) -> Result<Vec<u8>, Trouble> {
    let said = &words().kit.files.file_viewer.trouble;
    let mut bytes = Vec::new();
    let mut version = None::<String>;
    loop {
        let piece = asked
            .piece(workspace, bytes.len() as i64, PIECE, version.clone())
            .await
            .map_err(|failed| trouble_of(&failed))?;
        if piece.bytes > PICTURE_BYTES {
            return Err(too_large());
        }
        // Each of the same bytes as the first.
        if version.as_ref().is_some_and(|was| *was != piece.version) {
            return Err(said.changed.into());
        }
        version = Some(piece.version);
        let total = piece.bytes;
        bytes.reserve_exact((total.max(0) as usize).saturating_sub(bytes.len()));
        let part = decoded(piece.body_base64, cx)
            .await
            .map_err(|_| said.stopped)?;
        let ended = part.is_empty();
        bytes.extend(part);
        if bytes.len() as i64 >= total {
            return Ok(bytes);
        }
        if ended {
            return Err(said.changed.into());
        }
    }
}

/// A piece's bytes, off the window's thread: a video's pieces are large.
async fn decoded(body: String, cx: &AsyncApp) -> io::Result<Vec<u8>> {
    let decoding = cx.background_executor().spawn(async move {
        STANDARD
            .decode(body)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
    });
    decoding.await
}

/// Why a piece wasn't given, as the page's request is answered.
fn unread(failed: &Failed) -> io::Error {
    let kind = match &failed.error().code {
        Some(ErrorCode::NotFound(_)) => io::ErrorKind::NotFound,
        Some(ErrorCode::DocumentRefused(_)) => io::ErrorKind::FileTooLarge,
        _ => io::ErrorKind::Other,
    };
    kind.into()
}

/// What the page wants of a file: from where, how much, and where its bytes go.
type Wanted = (i64, i64, async_channel::Sender<io::Result<Vec<u8>>>);

/// A file for the app's page, read from its workspace as the page wants its bytes, so a long video plays from where the
/// person is and a large file is never held whole here (Electron's `serveFile`): its first piece is read now, which says
/// how large it is. What is wanted is read on the window's thread, for as long as the task given is held.
pub async fn pieces_of(
    workspace: Rc<Workspace>,
    asked: Source,
    cx: &mut AsyncApp,
) -> Result<(FilePieces, Task<()>), Trouble> {
    let said = &words().kit.files.file_viewer.trouble;
    let first = asked
        .piece(&workspace, 0, PIECE, None)
        .await
        .map_err(|failed| trouble_of(&failed))?;
    let (size, version) = (first.bytes, first.version);
    let start = decoded(first.body_base64, cx)
        .await
        .map_err(|_| said.stopped)?;
    let start: Arc<[u8]> = start.into();
    let (want, wants) = async_channel::unbounded::<Wanted>();
    let reading = cx.spawn(async move |cx| {
        while let Ok((offset, length, answer)) = wants.recv().await {
            let (workspace, asked, version) = (workspace.clone(), asked.clone(), version.clone());
            cx.spawn(async move |cx| {
                let read = async {
                    let next = asked
                        .piece(&workspace, offset, length, Some(version.clone()))
                        .await
                        .map_err(|failed| unread(&failed))?;
                    if next.version != version {
                        return Err(io::Error::other("the file changed as it was read"));
                    }
                    decoded(next.body_base64, cx).await
                };
                let _ = answer.send(read.await).await;
            })
            .detach();
        }
    });
    let read = move |from: u64, length: u64| {
        let (from, length) = (from as usize, length.min(PIECE as u64) as usize);
        if from < start.len() {
            return Ok(start[from..start.len().min(from + length)].to_vec());
        }
        let (answer, answered) = async_channel::bounded(1);
        let gone = || io::Error::from(io::ErrorKind::BrokenPipe);
        want.send_blocking((from as i64, length as i64, answer))
            .map_err(|_| gone())?;
        answered.recv_blocking().map_err(|_| gone())?
    };
    let pieces = FilePieces {
        size: size.max(0) as u64,
        read: Arc::new(read),
    };
    Ok((pieces, reading))
}

fn named(asked: &FileAsked) -> String {
    asked
        .name
        .clone()
        .unwrap_or_else(|| name_of(&asked.path).to_owned())
}

enum Stage {
    Reading,
    Trouble(Trouble),
    Picture(Arc<Image>),
    /// On the app's page for it; what it reads goes with it.
    Page(
        AnyView,
        #[expect(dead_code, reason = "reads for as long as its page shows it")] Task<()>,
    ),
}

struct Opened {
    asked: FileAsked,
    stage: Stage,
    _reading: Task<()>,
}

/// Opens a file in the app its kind has.
pub type OpensApp = Rc<dyn Fn()>;

/// The viewer: a file, or the file before a change, one at a time.
struct Viewer {
    workspace: Rc<Workspace>,
    versions: Versions,
    /// Opens the file in its own app, where its kind has one here.
    opens_app: Option<OpensApp>,
    /// The person looks at the file before the change.
    before: bool,
    opened: Option<Opened>,
}

impl Viewer {
    fn asked(&self) -> Option<&FileAsked> {
        match (&self.versions.file, &self.versions.before) {
            (Some(_), Some(before)) if self.before => Some(before),
            (Some(file), _) => Some(file),
            (None, before) => before.as_ref(),
        }
    }

    /// Opens what is asked for, where it isn't what is open: a newer version takes the place of the one shown once read.
    fn open(&mut self, cx: &mut Context<Viewer>) {
        let Some(asked) = self.asked().cloned() else {
            self.opened = None;
            return;
        };
        if self.opened.as_ref().is_some_and(|it| it.asked == asked) {
            return;
        }
        self.start(asked, cx);
    }

    fn start(&mut self, asked: FileAsked, cx: &mut Context<Viewer>) {
        let (workspace, reads) = (self.workspace.clone(), asked.clone());
        let reading = cx.spawn(async move |this, cx| {
            let name = named(&reads);
            let format = picture_format(&name);
            let source = Source::File(reads.clone());
            let shown = match format {
                Some(format) => read_whole(&workspace, &source, cx)
                    .await
                    .map(|bytes| Shown::Picture(format, bytes)),
                None => pieces_of(workspace, source, cx)
                    .await
                    .map(|(pieces, reading)| Shown::Page(pieces, reading)),
            };
            let _ = this.update(cx, |this, cx| {
                let stage = match shown {
                    Err(trouble) => Stage::Trouble(trouble),
                    Ok(Shown::Picture(format, bytes)) => {
                        Stage::Picture(Arc::new(Image::from_bytes(format, bytes)))
                    }
                    Ok(Shown::Page(pieces, reading)) => page(
                        pieces,
                        reading,
                        &name,
                        this.opens_app.is_some(),
                        cx.weak_entity(),
                        cx,
                    ),
                };
                if let Some(opened) = this.opened.as_mut().filter(|it| it.asked == reads) {
                    opened.stage = stage;
                    cx.notify();
                }
            });
        });
        // The same file's earlier version stays while its next is read.
        let stays = self
            .opened
            .take()
            .filter(|was| was.asked.path == asked.path && was.asked.side == asked.side);
        let stage = match stays.map(|was| was.stage) {
            Some(stage @ (Stage::Picture(_) | Stage::Page(..))) => stage,
            _ => Stage::Reading,
        };
        self.opened = Some(Opened {
            asked,
            stage,
            _reading: reading,
        });
    }
}

/// What a file read is shown as.
enum Shown {
    Picture(ImageFormat, Vec<u8>),
    Page(FilePieces, Task<()>),
}

/// The app's page for a file; why there is none, where this computer can draw no page.
fn page(
    pieces: FilePieces,
    reading: Task<()>,
    name: &str,
    has_app: bool,
    viewer: WeakEntity<Viewer>,
    cx: &mut App,
) -> Stage {
    let at = FileAt::Pieces {
        name: name.to_owned(),
        pieces,
    };
    let opens_app = has_app.then(|| {
        let viewer = viewer.clone();
        let opens = move |cx: &mut App| {
            let opens = viewer.read_with(cx, |viewer, _| viewer.opens_app.clone());
            if let Ok(Some(opens)) = opens {
                opens();
            }
        };
        Rc::new(opens) as host::OpensApp
    });
    let drawn = Rc::new(move |cx: &mut App| {
        let _ = viewer.update(cx, |_, cx| cx.notify());
    });
    match host::host(cx).and_then(|host| host.viewer(at, opens_app, drawn, cx)) {
        Some(view) => Stage::Page(view, reading),
        None => Stage::Trouble(words().kit.files.file_viewer.undrawn.into()),
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Viewer>) -> impl IntoElement {
        self.open(cx);
        let t = &words().kit.files.file_viewer;
        let mut viewer = div()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden();
        if self.versions.unopened {
            viewer =
                viewer.child(
                    div().flex_none().mx(px(14.)).my(px(10.)).child(
                        Problem::new("unopened", SharedString::from(t.unopened)).banner(true),
                    ),
                );
        }
        let choice = (self.versions.file.is_some() && self.versions.before.is_some()).then(|| {
            let me = cx.weak_entity();
            let chosen = if self.before { "before" } else { "after" };
            Segmented::new(
                "versions",
                vec![
                    SegmentedOption::new("before", t.before),
                    SegmentedOption::new("after", t.after),
                ],
                Some(chosen.into()),
            )
            .label(t.versions)
            .on_change(move |value, _, cx| {
                let before = value.as_ref() == "before";
                let _ = me.update(cx, |this, cx| {
                    this.before = before;
                    cx.notify();
                });
            })
            .into_any_element()
        });
        let Some(opened) = &self.opened else {
            return viewer.children(bar(choice, None)).into_any_element();
        };
        let mut barred = None;
        let name = SharedString::from(named(&opened.asked));
        let body = match &opened.stage {
            Stage::Reading => El::new()
                .on(div()
                    .id("opening")
                    .role(Role::Status)
                    .aria_label(t.opening)
                    .size_full()
                    .p(px(20.)))
                .observed()
                .element(Skeleton::new("file-shape").shape(SkeletonShape::Sheet))
                .into_any_element(),
            Stage::Trouble(trouble) => {
                let again = trouble.again.then(|| {
                    let (me, asked) = (cx.weak_entity(), opened.asked.clone());
                    Rc::new(move |_: &mut Window, cx: &mut App| {
                        let _ = me.update(cx, |this, cx| {
                            this.opened = None;
                            this.start(asked.clone(), cx);
                            cx.notify();
                        });
                    }) as Retry
                });
                let opens = self
                    .opens_app
                    .clone()
                    .map(|opens| Rc::new(move |_: &mut Window, _: &mut App| opens()) as OnOpen);
                failed(&"file".into(), trouble.said, again, opens)
            }
            Stage::Picture(image) => {
                let shown = ImageView {
                    id: "file-picture".into(),
                    image: image.clone(),
                    name: name.to_string(),
                }
                .view(window, cx);
                barred = Some((shown.start, shown.end));
                shown.body
            }
            Stage::Page(view, _) => div().size_full().child(view.clone()).into_any_element(),
        };
        viewer
            .children(bar(choice, barred))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(div().absolute().inset_0().flex().flex_col().child(body)),
            )
            .into_any_element()
    }
}

/// A file shown as what it is, kept by `id` while it is drawn.
pub fn file_viewer(
    id: impl Into<ElementId>,
    workspace: &Rc<Workspace>,
    versions: Versions,
    opens_app: Option<OpensApp>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let viewer = window.use_keyed_state(id, cx, |_, _| Viewer {
        workspace: workspace.clone(),
        versions: versions.clone(),
        opens_app: opens_app.clone(),
        before: false,
        opened: None,
    });
    viewer.update(cx, |viewer, cx| {
        let had_app = std::mem::replace(&mut viewer.opens_app, opens_app).is_some();
        if viewer.versions != versions || had_app != viewer.opens_app.is_some() {
            viewer.versions = versions;
            cx.notify();
        }
    });
    // As tall as the room it is given, whether that is set or only grown into.
    div()
        .flex_1()
        .min_h_0()
        .size_full()
        .relative()
        .child(div().absolute().inset_0().child(viewer))
        .into_any_element()
}
