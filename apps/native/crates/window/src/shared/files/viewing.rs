//! A thread's file shown as what it is, beside its conversation or in what its task changed (the renderer's
//! `files/FileViewer` on `althar-file:`): a picture drawn here, and a PDF, a workbook, a video on the app's page for them.
//! Its bytes come from its workspace a piece at a time, as it is now or as it was before the change, so a workspace on
//! another computer shows its files too. They wait in a folder only this person can read, gone once nothing shows them.

use std::fs::{self, DirBuilder, File};
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use althar_client::{Failed, Workspace};
use althar_contract::{ErrorCode, FilePiece, ReadCanvasPiecePayload, ReadFilePiecePayload, calls};
use althar_kit::css::El;
use althar_kit::primitives::{Problem, Segmented, SegmentedOption, Skeleton, SkeletonShape};
use althar_kit_files::{ImageView, bar};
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
use crate::features::browser::host::{self, FileAt};

/// How much of a file is read at a time (the contract's `FILE_PIECE`).
const PIECE: i64 = 2 * 1024 * 1024;

/// The largest picture drawn here: it is held whole for it.
const PICTURE_BYTES: i64 = 64 * 1024 * 1024;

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

/// A file read to be looked at, in a folder of its own that only this person can read; gone as this is dropped.
pub struct Kept {
    folder: PathBuf,
    path: PathBuf,
}

impl Kept {
    fn new(name: &str) -> io::Result<(Kept, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // One left by an app that ended early may have this process's number: the next is tried, and none is ever shared.
        for _ in 0..1_000 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let folder =
                std::env::temp_dir().join(format!("althar-file-{}-{n}", std::process::id()));
            match alone().create(&folder) {
                Ok(()) => {
                    let path = folder.join(plain(name));
                    let kept = Kept { folder, path };
                    let file = File::create_new(&kept.path)?;
                    return Ok((kept, file));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.folder);
    }
}

/// Makes a folder only this person can read.
fn alone() -> DirBuilder {
    #[allow(
        unused_mut,
        reason = "Unix alone says who can read it: Windows' own is under the person's profile"
    )]
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

/// A name with nothing in it that is a way to another folder.
fn plain(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    match kept.trim_matches(['.', ' ']) {
        "" => "file".to_owned(),
        _ => kept,
    }
}

/// Why a file can't be shown, in words.
pub type Trouble = &'static str;

fn trouble_of(failed: &Failed) -> Trouble {
    let said = &words().kit.files.file_viewer.trouble;
    match &failed.error().code {
        Some(ErrorCode::NotFound(_)) => said.gone,
        Some(ErrorCode::DocumentRefused(_)) => said.too_large,
        _ => said.away,
    }
}

pub enum Read {
    Bytes(Vec<u8>),
    Kept(Kept),
}

/// What a workspace gives the bytes of a piece at a time: a thread's file, or a version of a canvas that is one.
pub enum Source {
    File(FileAsked),
    Canvas {
        canvas_id: String,
        number: u32,
        /// Its file, as its manifest names it.
        entry: String,
    },
}

impl Source {
    fn name(&self) -> String {
        match self {
            Source::File(asked) => named(asked),
            Source::Canvas { entry, .. } => name_of(entry).to_owned(),
        }
    }

    async fn piece(
        &self,
        workspace: &Workspace,
        offset: i64,
        version: Option<String>,
    ) -> Result<FilePiece, Failed> {
        let calls = workspace.calls();
        match self {
            Source::File(asked) => {
                calls
                    .call::<calls::ReadFilePiece>(ReadFilePiecePayload {
                        thread_id: asked.thread_id.clone(),
                        path: asked.path.clone(),
                        side: asked.side,
                        offset,
                        length: PIECE,
                        version,
                        ..Default::default()
                    })
                    .await
            }
            Source::Canvas {
                canvas_id, number, ..
            } => {
                calls
                    .call::<calls::ReadCanvasPiece>(ReadCanvasPiecePayload {
                        canvas_id: canvas_id.clone(),
                        number: i64::from(*number),
                        offset,
                        length: PIECE,
                        version,
                        ..Default::default()
                    })
                    .await
            }
        }
    }
}

/// Reads a file from its workspace: held whole for a picture, else kept on this computer a piece at a time.
pub async fn read(
    workspace: Rc<Workspace>,
    asked: Source,
    picture: bool,
    cx: &mut AsyncApp,
) -> Result<Read, Trouble> {
    let said = &words().kit.files.file_viewer.trouble;
    let name = asked.name();
    let mut bytes = Vec::new();
    let mut kept: Option<(Kept, File)> = None;
    let (mut offset, mut version) = (0_i64, None::<String>);
    loop {
        let piece = (asked.piece(&workspace, offset, version.clone()).await)
            .map_err(|failed| trouble_of(&failed))?;
        if picture && piece.bytes > PICTURE_BYTES {
            return Err(said.too_large);
        }
        // Each of the same bytes as the first.
        if version.as_ref().is_some_and(|was| *was != piece.version) {
            return Err(said.changed);
        }
        version = Some(piece.version);
        let (total, name, body, held) = (piece.bytes, name.clone(), piece.body_base64, kept.take());
        // Off the window's thread: a video's pieces are large.
        let (part, held) = cx
            .background_executor()
            .spawn(async move {
                let part = STANDARD.decode(body).map_err(|_| None)?;
                if picture {
                    return Ok((part, None));
                }
                let (kept, mut file) = match held {
                    Some(held) => held,
                    None => Kept::new(&name).map_err(Some)?,
                };
                file.write_all(&part).map_err(Some)?;
                Ok::<_, Option<io::Error>>((part, Some((kept, file))))
            })
            .await
            .map_err(|_| said.stopped)?;
        kept = held;
        offset += part.len() as i64;
        let ended = part.is_empty();
        if picture {
            bytes.extend(part);
        }
        if offset >= total {
            return Ok(match kept {
                Some((kept, _)) => Read::Kept(kept),
                None => Read::Bytes(bytes),
            });
        }
        if ended {
            return Err(said.changed);
        }
    }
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
        #[expect(dead_code, reason = "held for as long as its page shows it")] Kept,
    ),
}

struct Opened {
    asked: FileAsked,
    stage: Stage,
    _reading: Task<()>,
}

/// The viewer: a file, or the file before a change, one at a time.
struct Viewer {
    workspace: Rc<Workspace>,
    versions: Versions,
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
            let format = picture_format(&named(&reads));
            let source = Source::File(reads.clone());
            let read = read(workspace, source, format.is_some(), cx).await;
            let _ = this.update(cx, |this, cx| {
                let stage = match (read, format) {
                    (Err(trouble), _) => Stage::Trouble(trouble),
                    (Ok(Read::Bytes(bytes)), format) => Stage::Picture(Arc::new(
                        Image::from_bytes(format.unwrap_or(ImageFormat::Png), bytes),
                    )),
                    (Ok(Read::Kept(kept)), _) => page(kept, &named(&reads), cx.weak_entity(), cx),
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

/// Where the app's page for a file kept here has it.
pub fn kept_at(kept: &Kept, name: &str) -> FileAt {
    FileAt::Path {
        name: name.to_owned(),
        path: kept.path.clone(),
    }
}

/// The app's page for a file kept here; why there is none, where this computer can draw no page.
fn page(kept: Kept, name: &str, viewer: WeakEntity<Viewer>, cx: &mut App) -> Stage {
    let at = kept_at(&kept, name);
    let drawn = Rc::new(move |cx: &mut App| {
        let _ = viewer.update(cx, |_, cx| cx.notify());
    });
    match host::host(cx).and_then(|host| host.viewer(at, drawn, cx)) {
        Some(view) => Stage::Page(view, kept),
        None => Stage::Trouble(words().kit.files.file_viewer.undrawn),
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
                let me = cx.weak_entity();
                let again = opened.asked.clone();
                Problem::new("file-trouble", SharedString::from(*trouble))
                    .action(
                        althar_kit::primitives::LinkButton::new("file-again", t.retry).on_click(
                            move |_, _, cx| {
                                let again = again.clone();
                                let _ = me.update(cx, |this, cx| {
                                    this.opened = None;
                                    this.start(again, cx);
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .into_any_element()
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
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let viewer = window.use_keyed_state(id, cx, |_, _| Viewer {
        workspace: workspace.clone(),
        versions: versions.clone(),
        before: false,
        opened: None,
    });
    if viewer.read(cx).versions != versions {
        viewer.update(cx, |viewer, cx| {
            viewer.versions = versions;
            cx.notify();
        });
    }
    // As tall as the room it is given, whether that is set or only grown into.
    div()
        .flex_1()
        .min_h_0()
        .size_full()
        .relative()
        .child(div().absolute().inset_0().child(viewer))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Kept, plain};
    use std::io::Write as _;

    #[test]
    fn a_files_name_leads_to_no_other_folder() {
        assert_eq!(plain("report.pdf"), "report.pdf");
        assert_eq!(plain("../../.ssh/id"), "id");
        assert_eq!(plain("a\\b\\deck.pptx"), "deck.pptx");
        assert_eq!(plain("c:evil?.pdf"), "cevil.pdf");
        assert_eq!(plain(".."), "file");
        assert_eq!(plain(""), "file");
    }

    #[test]
    fn a_file_kept_to_be_looked_at_is_the_persons_alone_and_goes_with_what_shows_it() {
        let (kept, mut file) = Kept::new("report.pdf").expect("a file");
        file.write_all(b"%PDF").expect("written");
        drop(file);
        assert_eq!(std::fs::read(&kept.path).expect("read"), b"%PDF");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&kept.folder)
                .expect("a folder")
                .permissions();
            assert_eq!(mode.mode() & 0o777, 0o700);
        }
        let folder = kept.folder.clone();
        drop(kept);
        assert!(!folder.exists());
    }
}
