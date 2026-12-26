//! A web page in a GPUI window (docs/plans/native.md, Webviews): the helper paints it into shared memory, and this
//! view paints its newest frame as an image, the size it is given, and passes the person's mouse, wheel, keys and
//! focus back to it as lines ([`althar_web::protocol`]). Menus, focus and shortcuts stay the window's: a key goes to
//! the page only while the page has the window's focus, so the app's own shortcuts behave the same over a page as
//! anywhere else.
//!
//! The first time a page opens there is no CEF: the view opens the page once CEF is there
//! ([`althar_web::install`]). The page's bar is [`PagePane`]'s, the kit's panel round this view.
//!
//! Each frame is a new image in GPUI's atlas, the previous one dropped as the next is drawn: GPUI has no image it
//! updates in place (the gate's note, docs/research/native-gates.md), the one patch to GPUI worth making early.

mod accessible;
mod canvas;
mod file;
mod keys;
mod pane;
mod unopened;
mod waiting;

pub use althar_kit_browser::Docked;
pub use canvas::CanvasPage;
pub use file::FilePage;
pub use pane::{
    Act, AskLead, Over, PageComment, PageComments, PagePane, bar_address, device_box, keep_words,
    line_words, viewport_options,
};

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use althar_kit::ActiveTheme as _;
use althar_kit::files::picker::answered;
use althar_kit::primitives::Field;
use althar_tokens::Rgba as TokenRgba;
use althar_web::accepts::{Accepted, Family, accepted};
use althar_web::accessible::{Part, Tree};
use althar_web::canvases::pan::{self, Hold, Panning};
use althar_web::clipboard::{self, Clipboard, Contents};
use althar_web::install::{Installer, State};
use althar_web::protocol::{
    Button, DragKind, FromHelper, KeyKind, MouseKind, PageId, Purpose, ToHelper,
};
use althar_web::tunnels::Way;
use althar_web::web::{Holding, Opening, PageEvent, Web};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, ClipboardEntry, ClipboardItem, Context, Corners, CursorStyle,
    DispatchPhase, DragMoveEvent, ElementInputHandler, EntityInputHandler, ExternalDragPayload,
    ExternalPaths, ExternalText, FocusHandle, Focusable, Global, Hsla, Image, ImageFormat,
    InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, Keystroke, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathKind, PathPromptOptions,
    Pixels, Point, Render, RenderImage, Rgba, Role, ScrollDelta, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, Task, TestSupportExt, UTF16Selection, Window, canvas, div,
    px,
};

/// What a page drags, as another app would take it: the picture it is, else the link, else the words.
fn for_others(
    text: String,
    html: String,
    link: String,
    file: Option<String>,
) -> ExternalDragPayload {
    ExternalDragPayload::Item(match file {
        Some(file) => ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                [file.into()].into_iter().collect(),
            ))],
        },
        None => {
            let words = if link.is_empty() { text } else { link };
            match html.is_empty() {
                true => ClipboardItem::new_string(words),
                false => ClipboardItem::new_string_with_html(words, html),
            }
        }
    })
}

/// What keeps the pages' clipboard and the system's one, where Chromium has its own (`althar_web::clipboard`).
struct Shared(Clipboard);

impl Global for Shared {}

/// Has what is copied in a page on the system's clipboard, and what other programs copy pasted in pages.
pub fn share_clipboard(web: &Web, cx: &mut App) {
    let (tell, copied) = async_channel::unbounded::<Contents>();
    cx.set_global(Shared(Clipboard::new(web.clone(), move |contents| {
        let _ = tell.try_send(contents);
    })));
    cx.spawn(async move |cx| {
        while let Ok(contents) = copied.recv().await {
            cx.update(|cx| cx.write_to_clipboard(item_of(contents)));
        }
    })
    .detach();
}

fn item_of(contents: Contents) -> ClipboardItem {
    if contents.text.is_empty() && !contents.png.is_empty() {
        return ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, contents.png));
    }
    ClipboardItem::new_string_with_html(contents.text, contents.html)
}

/// What a page may be given of the system's clipboard: words, or a PNG where there are none.
fn contents_of(item: &ClipboardItem) -> Contents {
    let text = item.text().unwrap_or_default();
    let png = (item.entries.iter()).find_map(|entry| match entry {
        ClipboardEntry::Image(image) if image.format == ImageFormat::Png => {
            Some(image.bytes.clone())
        }
        _ => None,
    });
    Contents {
        png: png.filter(|_| text.is_empty()).unwrap_or_default(),
        html: item.html().unwrap_or_default().to_owned(),
        text,
    }
}

/// How long after what the person did in a page a change of what is selected there is theirs.
#[cfg(target_os = "linux")]
const BY_HAND: Duration = Duration::from_secs(1);

/// Whether a key pastes, as Chromium has it off a Mac.
fn pastes(stroke: &Keystroke) -> bool {
    let held = &stroke.modifiers;
    (stroke.key == "v" && held.control && !held.alt) || (stroke.key == "insert" && held.shift)
}

/// How the page stands, as its bar shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// CEF is being fetched, the first time a page opens.
    Installing(State),
    /// Waiting for its size, or the helper.
    Opening,
    Open,
    /// It closed, or the helper went.
    Gone,
}

/// Hears how far the middle button has dragged, and none once it is let go.
pub type Pans = Box<dyn Fn(Option<Hold>)>;

/// A page, drawn.
pub struct PageView {
    web: Web,
    url: String,
    title: String,
    loading: bool,
    profile: Option<String>,
    /// The one run it is of, where it is a preview's: its tunnel's secrets, and the origins it may reach.
    confined: Option<(Vec<Way>, Vec<String>)>,
    page: Option<PageId>,
    /// Whether the page is this view's, closed as it goes; an agent's page it only shows is not.
    owns: bool,
    /// What an input method is composing, not yet committed.
    marked: Option<String>,
    /// Where the composition is on the page, in points, as the page says it.
    caret: Option<Bounds<Pixels>>,
    /// The pointer the page asks for over itself.
    cursor: CursorStyle,
    /// What the page holds for assistive technology, while something listens (`saying`).
    said: Tree,
    saying: bool,
    /// Said whether or not something listens, as a spec asks.
    asked_to_say: bool,
    /// The wait before the tree is asked for again, once the page has stopped scrolling.
    again: Option<Task<()>>,
    /// Files, or words, are dragged over the page.
    dragged_over: bool,
    /// What the page drags of its own, as another app would take it, until the button is let go.
    dragging: Option<ExternalDragPayload>,
    /// The left button or the middle one went down on the page and hasn't come up.
    pressed: Option<MouseButton>,
    /// When the person last did something in the page.
    worked: Option<Instant>,
    /// What the middle button does on a canvas of boards: moves around, and is heard by none of its pages.
    pan: Option<(Panning, Pans)>,
    /// The dialog the page shows, until it is answered: its kind, words and a prompt's own answer.
    dialog: Option<(String, String, String)>,
    /// How many it has shown: each prompt's field is its own.
    dialogs: usize,
    /// A prompt opened: its field takes the keys as it is drawn.
    asks_for_words: Rc<Cell<bool>>,
    /// Its Cancel, which Return presses where it has the keys.
    cancel: FocusHandle,
    standing: Standing,
    frame: Option<Arc<RenderImage>>,
    /// Frames painted before the newest, dropped from the atlas as the next frame is drawn.
    stale: Vec<Arc<RenderImage>>,
    /// Where the page area is in the window, and its scale, as last laid out.
    bounds: Option<(Bounds<Pixels>, f32)>,
    /// How far Althar is zoomed, as last laid out.
    zoom: f32,
    focus: FocusHandle,
    frames: u64,
    /// The window it was last drawn in.
    window: Option<AnyWindowHandle>,
    _hearing: Task<()>,
    tell: async_channel::Sender<Heard>,
}

/// What the view hears from off its thread.
enum Heard {
    Page(PageEvent),
    Install(State),
}

fn colour(token: TokenRgba) -> Hsla {
    Rgba {
        r: token.r,
        g: token.g,
        b: token.b,
        a: token.a,
    }
    .into()
}

/// How long after the last scroll a page's parts are asked for again.
const SETTLED: Duration = Duration::from_millis(300);

impl PageView {
    /// A page at `url`, for `profile`'s owner (a task's or a project's id), drawn as soon as it is laid out.
    /// `installer` fetches CEF where it isn't there yet.
    pub fn new(
        web: Web,
        url: String,
        profile: Option<String>,
        installer: Option<Installer>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tell, heard) = async_channel::unbounded::<Heard>();
        let hearing = Self::hearing(heard, cx);
        let standing = if web.has_cef() {
            Standing::Opening
        } else {
            Standing::Installing(State::Absent)
        };
        if let (false, Some(installer)) = (web.has_cef(), installer) {
            let tell = tell.clone();
            web.install(installer, move |state| {
                let _ = tell.send_blocking(Heard::Install(state));
            });
        }
        Self {
            web,
            url,
            title: String::new(),
            loading: false,
            profile,
            confined: None,
            page: None,
            owns: true,
            marked: None,
            caret: None,
            cursor: CursorStyle::Arrow,
            dragged_over: false,
            dragging: None,
            said: Tree::default(),
            saying: false,
            asked_to_say: false,
            again: None,
            pressed: None,
            worked: None,
            pan: None,
            dialog: None,
            dialogs: 0,
            asks_for_words: Rc::default(),
            cancel: cx.focus_handle(),
            standing,
            frame: None,
            stale: Vec::new(),
            bounds: None,
            zoom: 1.0,
            focus: cx.focus_handle(),
            frames: 0,
            window: None,
            _hearing: hearing,
            tell,
        }
    }

    /// Confines it to the origin it opens at, as a preview of one run on a worker is: nothing of it is kept, and it reaches
    /// nothing else. Its requests there carry the tunnel's secrets.
    pub fn confined(mut self, ways: Vec<Way>) -> Self {
        let origins = (ways.iter())
            .flat_map(|way| [format!("http://{}", way.host), format!("ws://{}", way.host)])
            .collect();
        self.confined = Some((ways, origins));
        self
    }

    /// Has the middle button move around it, as on a canvas of boards: `pans` is told how far it has dragged, and none once
    /// it is let go. The page hears no press of it.
    pub fn panned_by(&mut self, pans: Pans) {
        self.pan = Some((Panning::new(), pans));
    }

    /// Shows a page someone else holds (an agent's, `althar_web::beside`), from what it says: laid out at the size this
    /// view is given, and left open as the view goes.
    pub fn watching(
        web: Web,
        page: PageId,
        events: std::sync::mpsc::Receiver<PageEvent>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tell, heard) = async_channel::unbounded::<Heard>();
        let hearing = Self::hearing(heard, cx);
        let forward = tell.clone();
        std::thread::spawn(move || {
            for event in events {
                if forward.send_blocking(Heard::Page(event)).is_err() {
                    return;
                }
            }
        });
        Self {
            web,
            url: String::new(),
            title: String::new(),
            loading: false,
            profile: None,
            confined: None,
            page: Some(page),
            owns: false,
            marked: None,
            caret: None,
            cursor: CursorStyle::Arrow,
            dragged_over: false,
            dragging: None,
            said: Tree::default(),
            saying: false,
            asked_to_say: false,
            again: None,
            pressed: None,
            worked: None,
            pan: None,
            dialog: None,
            dialogs: 0,
            asks_for_words: Rc::default(),
            cancel: cx.focus_handle(),
            standing: Standing::Open,
            frame: None,
            stale: Vec::new(),
            bounds: None,
            zoom: 1.0,
            focus: cx.focus_handle(),
            frames: 0,
            window: None,
            _hearing: hearing,
            tell,
        }
    }

    /// Hears what comes from off the view's thread, the newest frame of each batch alone.
    fn hearing(heard: async_channel::Receiver<Heard>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Ok(first) = heard.recv().await {
                // Only the newest frame matters: those queued behind it are passed over.
                let mut batch = vec![first];
                while let Ok(more) = heard.try_recv() {
                    batch.push(more);
                }
                let newest_frame = batch
                    .iter()
                    .rposition(|heard| matches!(heard, Heard::Page(PageEvent::Frame { .. })));
                let kept: Vec<Heard> = batch
                    .into_iter()
                    .enumerate()
                    .filter(|(at, heard)| {
                        !matches!(heard, Heard::Page(PageEvent::Frame { .. }))
                            || Some(*at) == newest_frame
                    })
                    .map(|(_, heard)| heard)
                    .collect();
                if this
                    .update(cx, |this, cx| {
                        kept.into_iter().for_each(|heard| this.heard(heard, cx))
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
    }

    pub fn page(&self) -> Option<PageId> {
        self.page
    }

    /// Where the page was last laid out in the window; none before it was.
    pub fn laid_out_in(&self) -> Option<Bounds<Pixels>> {
        self.bounds.map(|(bounds, _)| bounds)
    }

    /// Whether it has drawn yet: its first frame has come.
    pub fn drawn(&self) -> bool {
        self.frame.is_some()
    }

    pub fn standing(&self) -> &Standing {
        &self.standing
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// The dialog the page shows: its kind and words.
    pub fn dialog(&self) -> Option<(&str, &str)> {
        self.dialog
            .as_ref()
            .map(|(kind, message, _)| (kind.as_str(), message.as_str()))
    }

    /// Answers the dialog the page shows: OK, with a prompt's own answer, or Cancel.
    pub fn answer(&mut self, accept: bool, cx: &mut Context<Self>) {
        if let (Some((_, _, default)), Some(page)) = (self.dialog.take(), self.page) {
            self.web.send(ToHelper::Answer {
                page,
                accept,
                text: accept.then_some(default),
            });
            cx.notify();
        }
    }

    /// A key with a dialog up, as the system's own has it: Return is OK, or Cancel where that has the focus, and Escape
    /// Cancel. Whether it was one of those.
    fn dialog_key(
        &mut self,
        stroke: &gpui_kit::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dialog.is_none() || stroke.modifiers.modified() {
            return false;
        }
        let accept = match stroke.key.as_str() {
            "enter" => !self.cancel.is_focused(window),
            "escape" => false,
            _ => return false,
        };
        self.answer(accept, cx);
        // The page has the keys again, as before it asked.
        self.focus.focus(window, cx);
        true
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// The page as it was last painted, laid out in the window; none before it is.
    pub fn picture(&self) -> Option<Arc<RenderImage>> {
        self.frame.clone().filter(|_| self.bounds.is_some())
    }

    /// How many frames it has drawn.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Goes to another address.
    pub fn navigate(&mut self, url: String) {
        if let Some(page) = self.page {
            self.web.send(ToHelper::Navigate {
                page,
                url: url.clone(),
            });
        }
        self.url = url;
    }

    /// Puts a frame where the window shows the one before, which goes, with nothing around it drawn again; `false` where
    /// the window has to be drawn for it.
    fn took_its_place(
        &self,
        old: Option<&Arc<RenderImage>>,
        new: &Arc<RenderImage>,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(old), Some(window)) = (old, self.window) else {
            return false;
        };
        let swapped = window.update(cx, |_, window, cx| {
            let swapped = window.swap_image(old, new);
            if swapped {
                cx.drop_image(old.clone(), Some(window));
            }
            swapped
        });
        swapped.unwrap_or(false)
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Install(state) => {
                if matches!(self.standing, Standing::Installing(_)) {
                    self.standing = match state {
                        State::Ready { .. } => Standing::Opening,
                        other => Standing::Installing(other),
                    };
                    cx.notify();
                }
            }
            Heard::Page(PageEvent::Frame {
                width,
                height,
                pixels,
            }) => {
                let pixels = Arc::try_unwrap(pixels).unwrap_or_else(|shared| (*shared).clone());
                // BGRA, as GPUI's atlas holds images: no swizzle.
                if let Some(buffer) = image::RgbaImage::from_raw(width, height, pixels) {
                    let image = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
                        buffer
                    )]));
                    let old = self.frame.replace(image.clone());
                    self.frames += 1;
                    // A page that moves gives sixty a second: one more is put in the last one's place, and only the first
                    // has the window drawn, or one of another size.
                    let stood = std::mem::replace(&mut self.standing, Standing::Open);
                    if stood == Standing::Open && self.took_its_place(old.as_ref(), &image, cx) {
                        return;
                    }
                    self.stale.extend(old);
                    cx.notify();
                }
            }
            Heard::Page(PageEvent::Said(said)) => {
                match said {
                    FromHelper::Address { url, loading, .. } => {
                        self.url = url;
                        self.loading = loading;
                    }
                    FromHelper::Title { title, .. } => self.title = title,
                    FromHelper::Dialog {
                        kind,
                        message,
                        default,
                        ..
                    } => {
                        self.dialogs += 1;
                        self.asks_for_words.set(kind == "prompt");
                        self.dialog = Some((kind, message, default));
                    }
                    FromHelper::DialogClosed { .. } => self.dialog = None,
                    // The system's own picker, as the page asked; what the person chose goes back to it.
                    FromHelper::Choose {
                        page,
                        mode,
                        suggested,
                        accept,
                        ..
                    } => {
                        let chosen = if mode == "save" {
                            let suggested = std::path::Path::new(&suggested);
                            let folder = suggested
                                .parent()
                                .filter(|folder| folder.is_dir())
                                .map(std::path::Path::to_path_buf);
                            let folder = folder.or_else(std::env::home_dir).unwrap_or_default();
                            let name = suggested
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned());
                            let asked = cx.prompt_for_new_path(&folder, name.as_deref());
                            cx.spawn(async move |_, cx| {
                                answered(asked.await.ok(), cx)
                                    .into_iter()
                                    .collect::<Vec<_>>()
                            })
                        } else {
                            let asked = cx.prompt_for_paths(PathPromptOptions {
                                files: mode != "folder",
                                directories: mode == "folder",
                                multiple: mode == "openMultiple",
                                kinds: kinds_of(&accept),
                                every_kind: Some(words().main.app.kinds_of_file.every.into()),
                                ..Default::default()
                            });
                            cx.spawn(async move |_, cx| {
                                answered(asked.await.ok(), cx).unwrap_or_default()
                            })
                        };
                        let web = self.web.clone();
                        cx.spawn(async move |_, _| {
                            let paths = chosen
                                .await
                                .into_iter()
                                .map(|path| path.to_string_lossy().into_owned())
                                .collect();
                            web.send(ToHelper::Chosen { page, paths });
                        })
                        .detach();
                        return;
                    }
                    FromHelper::Accessible { places, said, .. } => {
                        if !self.saying {
                            return;
                        }
                        if !places {
                            self.said.changed(&said);
                        } else if self.said.moved(&said) {
                            self.say_again(cx);
                            return;
                        }
                    }
                    FromHelper::Dragging {
                        text,
                        html,
                        link,
                        file,
                        ..
                    } => {
                        let held = self.pressed.is_some();
                        let file = file.filter(|file| {
                            althar_web::frames::is_dragged(std::path::Path::new(file))
                        });
                        self.dragging = held.then(|| for_others(text, html, link, file));
                        return;
                    }
                    FromHelper::Selected { text, .. } => {
                        // Selected by the person, not by the page itself, as Chromium has it.
                        #[cfg(target_os = "linux")]
                        if !text.is_empty() && self.worked.is_some_and(|at| at.elapsed() < BY_HAND)
                        {
                            cx.write_to_primary(ClipboardItem::new_string(text));
                        }
                        #[cfg(not(target_os = "linux"))]
                        althar_kit::editing::focused(
                            &self.focus,
                            move |_| althar_kit::editing::Said {
                                selected: text.clone(),
                                ..Default::default()
                            },
                            cx,
                        );
                        return;
                    }
                    FromHelper::Cursor { cursor, .. } => {
                        self.cursor = match cursor.as_str() {
                            "pointer" => CursorStyle::PointingHand,
                            "text" => CursorStyle::IBeam,
                            "crosshair" => CursorStyle::Crosshair,
                            "vertical-text" => CursorStyle::IBeamCursorForVerticalLayout,
                            "move" | "grab" => CursorStyle::OpenHand,
                            "grabbing" => CursorStyle::ClosedHand,
                            "e-resize" => CursorStyle::ResizeRight,
                            "w-resize" => CursorStyle::ResizeLeft,
                            "ew-resize" => CursorStyle::ResizeLeftRight,
                            "n-resize" => CursorStyle::ResizeUp,
                            "s-resize" => CursorStyle::ResizeDown,
                            "ns-resize" => CursorStyle::ResizeUpDown,
                            "nw-resize" | "se-resize" | "nwse-resize" => {
                                CursorStyle::ResizeUpLeftDownRight
                            }
                            "ne-resize" | "sw-resize" | "nesw-resize" => {
                                CursorStyle::ResizeUpRightDownLeft
                            }
                            "col-resize" => CursorStyle::ResizeColumn,
                            "row-resize" => CursorStyle::ResizeRow,
                            "no-drop" | "not-allowed" => CursorStyle::OperationNotAllowed,
                            "alias" => CursorStyle::DragLink,
                            "copy" => CursorStyle::DragCopy,
                            _ => CursorStyle::Arrow,
                        };
                    }
                    // A sign-in, or a canvas's link to the web: the person's own browser opens it.
                    FromHelper::Outside {
                        from: Some(url), ..
                    }
                    | FromHelper::Outside { url, .. }
                    | FromHelper::Popup { url, .. }
                        if url.starts_with("https://") || url.starts_with("http://") =>
                    {
                        althar_kit::links::outside(&url, cx);
                        return;
                    }
                    FromHelper::Caret {
                        x,
                        y,
                        width,
                        height,
                        ..
                    } => {
                        self.caret = Some(Bounds::new(
                            gpui_kit::point(px(x as f32), px(y as f32)),
                            gpui_kit::size(px(width as f32), px(height as f32)),
                        ));
                        return;
                    }
                    // A page of its own, whose window says so; one it only shows is said by its bar.
                    FromHelper::Crashed { .. } if self.owns => {
                        if let Some(page) = self.page.take() {
                            self.web.close(page);
                        }
                        self.standing = Standing::Gone;
                    }
                    FromHelper::Closed { .. } => {
                        self.page = None;
                        self.standing = Standing::Gone;
                    }
                    _ => return,
                }
                cx.notify();
            }
            Heard::Page(PageEvent::Gone) => {
                self.page = None;
                self.standing = Standing::Gone;
                cx.notify();
            }
            // What its keeper says of it changed: whoever draws its bar reads it again.
            Heard::Page(PageEvent::Changed) => cx.notify(),
        }
    }

    /// Laid out at `bounds`, in a window drawn at `scale`, `zoom` of it Althar's own: opens the page at that size the first
    /// time, and tells it a new size after. Althar's zoom isn't the page's, which has as many more pixels.
    fn laid_out(&mut self, bounds: Bounds<Pixels>, scale: f32, zoom: f32) {
        let width = (f32::from(bounds.size.width) * zoom).round().max(1.0) as u32;
        let height = (f32::from(bounds.size.height) * zoom).round().max(1.0) as u32;
        let scale = scale / zoom;
        let was_zoomed = std::mem::replace(&mut self.zoom, zoom);
        let before = self.bounds.replace((bounds, scale));
        match self.page {
            Some(page) => {
                let changed = before
                    .map(|(old, old_scale)| {
                        (old.size, old_scale, was_zoomed) != (bounds.size, scale, zoom)
                    })
                    .unwrap_or(true);
                if changed {
                    self.web.resize(page, width, height, scale);
                }
            }
            None if self.standing == Standing::Opening && self.web.has_cef() => {
                let tell = self.tell.clone();
                let (purpose, ways, allowed) = match self.confined.clone() {
                    // One with nowhere it may go would be let go anywhere.
                    Some((_, allowed)) if allowed.is_empty() => {
                        self.standing = Standing::Gone;
                        return;
                    }
                    Some((ways, allowed)) => (Purpose::Preview, ways, allowed),
                    None => (Purpose::Beside, Vec::new(), Vec::new()),
                };
                let opening = Opening {
                    url: self.url.clone(),
                    width,
                    height,
                    scale,
                    purpose,
                    profile: self.profile.clone(),
                    listening: Vec::new(),
                    allowed,
                };
                match self.web.open_through(opening, ways, move |event| {
                    let _ = tell.send_blocking(Heard::Page(event));
                }) {
                    Ok(page) => self.page = Some(page),
                    Err(_) => self.standing = Standing::Gone,
                }
            }
            None => {}
        }
    }

    /// Where a point of the window is in the page, in points.
    fn inside(&self, at: Point<Pixels>) -> (f32, f32) {
        let origin = self
            .bounds
            .map(|(bounds, _)| bounds.origin)
            .unwrap_or_default();
        let inside = (at - origin) * self.zoom;
        (f32::from(inside.x), f32::from(inside.y))
    }

    fn mouse(
        &mut self,
        kind: MouseKind,
        at: Point<Pixels>,
        button: Option<MouseButton>,
        clicks: usize,
        modifiers: u32,
    ) {
        let Some(page) = self.page else { return };
        if button.is_some() {
            self.worked = Some(Instant::now());
        }
        let (x, y) = self.inside(at);
        if let Some((panning, pans)) = &mut self.pan {
            let does = panning.event(&heard(kind, button, x, y), 1.0);
            if let Some(hold) = does.hold {
                pans(hold);
            }
            if does.take {
                return;
            }
        }
        // What a move has held is the helper's to know.
        let button = button.filter(|_| kind != MouseKind::Move);
        let button = button.and_then(|button| match button {
            MouseButton::Left => Some(Button::Left),
            MouseButton::Middle => Some(Button::Middle),
            MouseButton::Right => Some(Button::Right),
            _ => None,
        });
        self.web.send(ToHelper::Mouse {
            page,
            kind,
            x,
            y,
            button,
            clicks: clicks as u32,
            modifiers,
        });
    }

    /// A press of the left button or the middle one, which gives the page the keys.
    fn held(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let _ = self.clipboard_for(None, cx);
        if let Some(page) = self.page {
            self.web.send(ToHelper::Focus {
                page,
                focused: true,
            });
        }
        if event.button == MouseButton::Middle {
            // The page scrolls by it itself, or takes it as it likes.
            cx.stop_propagation();
        }
        self.pressed = Some(event.button);
        self.mouse(
            MouseKind::Down,
            event.position,
            Some(event.button),
            event.click_count,
            keys::flags(&event.modifiers),
        );
    }

    fn let_go(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Chromium pastes as it is let go.
        let _held = (event.button == MouseButton::Middle)
            .then(|| self.lends_selected(cx))
            .flatten();
        self.pressed = None;
        self.dragging = None;
        self.mouse(
            MouseKind::Up,
            event.position,
            Some(event.button),
            event.click_count,
            keys::flags(&event.modifiers),
        );
    }

    /// Let go off the page, where it was pressed on it.
    fn let_go_off(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.pressed == Some(event.button) {
            self.let_go(event, window, cx);
        }
    }

    /// Moved off the page with a button pressed on it: the page hears it, as a drag goes on past its edge. What it drags
    /// goes to the system out of the window, for other apps to take, and is over for the page.
    fn dragged_off(&mut self, event: &MouseMoveEvent, window: &Window) {
        let in_window = Bounds::new(Point::default(), window.viewport_size());
        if self.pressed.is_some()
            && !in_window.contains(&event.position)
            && let Some(dragged) = self.dragging.take()
            && window.drag_out(&dragged)
        {
            self.pressed = None;
            self.dragged(DragKind::Out, event.position, &[], "", 0);
            return;
        }
        if self.pressed.is_some() && self.pressed == event.pressed_button {
            self.mouse(
                MouseKind::Move,
                event.position,
                event.pressed_button,
                0,
                keys::flags(&event.modifiers),
            );
        }
    }

    /// Has the page say what it holds for assistive technology, or stop, as something begins or ceases to listen.
    fn say_accessible(&mut self, on: bool) {
        let Some(page) = self.page.filter(|_| self.saying != on) else {
            return;
        };
        self.saying = on;
        self.again = None;
        if !on {
            self.said = Tree::default();
        }
        self.web.send(ToHelper::Accessible { page, on });
    }

    /// Something in the page scrolled, whose parts' new places Chromium doesn't say: once it has stopped, the tree is
    /// asked for afresh.
    fn say_again(&mut self, cx: &mut Context<Self>) {
        self.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = this.update(cx, |this, _| {
                if let (Some(page), true) = (this.page, this.saying) {
                    for on in [false, true] {
                        this.web.send(ToHelper::Accessible { page, on });
                    }
                }
            });
        }));
    }

    /// Has the page say what it holds whether or not something listens, as a spec reads it; and what it has said.
    pub fn accessible(&mut self, cx: &mut Context<Self>) -> Option<Part> {
        self.asked_to_say = true;
        cx.notify();
        self.said.parts()
    }

    /// Files, or words, dragged over the page from outside Althar, as the window hears them.
    fn dragged(
        &mut self,
        kind: DragKind,
        at: Point<Pixels>,
        files: &[std::path::PathBuf],
        text: &str,
        modifiers: u32,
    ) {
        self.dragged_over = kind == DragKind::Over;
        let Some(page) = self.page else { return };
        let (x, y) = self.inside(at);
        self.web.send(ToHelper::Drag {
            page,
            kind,
            x,
            y,
            files: files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            text: text.to_owned(),
            modifiers,
        });
    }

    /// The person works in the page: its clipboard is the system's by the time a key pastes, which waits for it, and the keys
    /// after it with it.
    fn clipboard_for(&self, stroke: Option<&Keystroke>, cx: &mut Context<Self>) -> Option<Holding> {
        if !clipboard::is_apart(&self.web) {
            return None;
        }
        let shared = cx.try_global::<Shared>()?.0.clone();
        shared.used();
        if !stroke.is_some_and(pastes) {
            return None;
        }
        let contents = contents_of(&cx.read_from_clipboard()?);
        if shared.has(&contents) {
            return None;
        }
        let (held, until) = (self.web.holds(self.page?), self.web.holds(self.page?));
        cx.background_executor()
            .spawn(async move {
                shared.put(contents);
                drop(until);
            })
            .detach();
        Some(held)
    }

    /// What the middle button pastes, given to pages whose clipboard is apart by the time it is let go in one.
    fn lends_selected(&self, cx: &mut Context<Self>) -> Option<Holding> {
        if !clipboard::is_apart(&self.web) {
            return None;
        }
        #[cfg(target_os = "linux")]
        let selected = (cx.read_from_primary())
            .and_then(|item| item.text())
            .unwrap_or_default();
        #[cfg(not(target_os = "linux"))]
        let selected = String::new();
        let shared = cx.try_global::<Shared>()?.0.clone();
        let (held, until) = (self.web.holds(self.page?), self.web.holds(self.page?));
        cx.background_executor()
            .spawn(async move {
                shared.lend(selected);
                drop(until);
            })
            .detach();
        Some(held)
    }

    fn key(&self, kind: KeyKind, event_key: &str, typed: Option<&str>, modifiers: u32) {
        let Some(page) = self.page else { return };
        let key_code = keys::windows_code(event_key);
        let modifiers = if keys::shifted(event_key) {
            modifiers | althar_web::protocol::modifiers::SHIFT
        } else {
            modifiers
        };
        let character = typed.and_then(|typed| {
            let mut chars = typed.chars();
            let first = chars.next()?;
            chars.next().is_none().then_some(first)
        });
        self.web.send(ToHelper::Key {
            page,
            kind,
            key_code,
            native: 0,
            character,
            modifiers,
        });
        if kind == KeyKind::Down
            && let Some(character) = character.or_else(|| keys::typed_by(event_key))
        {
            self.web.send(ToHelper::Key {
                page,
                kind: KeyKind::Char,
                key_code,
                native: 0,
                character: Some(character),
                modifiers,
            });
        }
    }
}

/// A mouse event as a pan reads it. Its place in the page tells how far it has gone, as the page stays where it is.
fn heard(kind: MouseKind, button: Option<MouseButton>, x: f32, y: f32) -> pan::Mouse {
    pan::Mouse {
        kind: match kind {
            MouseKind::Down => pan::MouseKind::Down,
            MouseKind::Up => pan::MouseKind::Up,
            MouseKind::Move => pan::MouseKind::Move,
            MouseKind::Leave => pan::MouseKind::Other,
        },
        button: match button {
            Some(MouseButton::Left) => Some(pan::Button::Left),
            Some(MouseButton::Middle) => Some(pan::Button::Middle),
            Some(MouseButton::Right) => Some(pan::Button::Right),
            _ => None,
        },
        x: f64::from(x),
        y: f64::from(y),
        global_x: None,
        global_y: None,
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The system's input method, as GPUI hands it over: a composition shown in the page as it is made, and what is
/// committed typed into it. Typing without an input method comes through the keys (`on_key_down`).
impl EntityInputHandler for PageView {
    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        adjusted: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let marked = self.marked.as_ref()?;
        let units: Vec<u16> = marked.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted = Some(range.clone());
        String::from_utf16(&units[range]).ok()
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked.as_deref().map(utf16_len).unwrap_or(0);
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        self.marked.as_deref().map(|marked| 0..utf16_len(marked))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        // The composition is kept as it stands: committed.
        if let (Some(marked), Some(page)) = (self.marked.take(), self.page) {
            self.web.send(ToHelper::Text { page, text: marked });
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.marked = None;
        if let Some(page) = self.page {
            self.web.send(ToHelper::Text {
                page,
                text: text.to_owned(),
            });
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        selected: Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let Some(page) = self.page else { return };
        let length = utf16_len(text);
        let selected = selected.unwrap_or(length..length);
        self.marked = (!text.is_empty()).then(|| text.to_owned());
        self.web.send(ToHelper::Compose {
            page,
            text: text.to_owned(),
            from: selected.start as u32,
            to: selected.end as u32,
        });
    }

    fn bounds_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        element: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let caret = self.caret?;
        let caret = caret.map(|at| at / self.zoom);
        Some(Bounds::new(element.origin + caret.origin, caret.size))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// The window's shortcuts from anywhere, which a page that has the keys leaves to it: ⇧⌘C to comment on the page, ⇧⌘D to
/// dictate.
fn the_window_s(stroke: &gpui_kit::Keystroke) -> bool {
    let modifiers = &stroke.modifiers;
    althar_kit::foundations::keys::primary_down(modifiers)
        && modifiers.shift
        && !modifiers.alt
        && ["c", "d"]
            .iter()
            .any(|key| stroke.key.eq_ignore_ascii_case(key))
}

impl Focusable for PageView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for PageView {
    fn drop(&mut self) {
        if let (Some(page), true) = (self.page, self.owns) {
            self.web.close(page);
        }
    }
}

/// The kinds of file the system's picker shows first, for what a file input says it takes.
fn kinds_of(accept: &str) -> Vec<PathKind> {
    let said = &words().main.app.kinds_of_file;
    let named = |kind: &Accepted| match kind.family {
        Family::Pictures => said.pictures.to_owned(),
        Family::Sounds => said.sounds.to_owned(),
        Family::Videos => said.videos.to_owned(),
        Family::Own => said.of(&kind.extension.to_uppercase()),
    };
    (accepted(accept).iter())
        .map(|kind| PathKind {
            name: named(kind).into(),
            extension: kind.extension.clone().into(),
        })
        .collect()
}

impl Render for PageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.window = Some(window.window_handle());
        let theme = cx.theme().tokens;
        let listened = window.is_a11y_active() || self.asked_to_say;
        self.say_accessible(listened);
        let nodes = (self.said.parts().filter(|_| self.saying))
            .map(|page| accessible::node(&page, (0., 0.)));
        // What was dragged went out of the window, which the window says only by drawing again without them.
        if self.dragged_over && !cx.has_active_drag() {
            self.dragged(DragKind::Leave, window.mouse_position(), &[], "", 0);
        }
        // The frames drawn before the newest leave the atlas now that it is drawn in their place.
        for old in self.stale.drain(..) {
            cx.drop_image(old, Some(window));
        }
        // A dialog the page shows, over it, until the person or an agent answers it.
        let dialog = self.dialog.as_ref().map(|(kind, message, default)| {
            let words = &words().kit.browser.page_dialog;
            let button =
                |id: &'static str, label: &'static str, accept: bool, cx: &mut Context<Self>| {
                    div()
                        .id(id)
                        .role(Role::Button)
                        .aria_label(label)
                        .px(px(12.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(colour(theme.line_2))
                        .bg(colour(if accept { theme.ink_fill } else { theme.paper }))
                        .text_color(colour(if accept { theme.on_ink } else { theme.t_1 }))
                        .child(label)
                        .when(!accept, |button| button.track_focus(&self.cancel))
                        .focusable()
                        .tab_stop(true)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.answer(accept, cx);
                            this.focus.focus(window, cx);
                        }))
                        .test_support()
                };
            let cancel =
                (kind != "alert").then(|| button("page-dialog-cancel", words.cancel, false, cx));
            div()
                .id("page-dialog")
                // Nothing under it is pressed through it.
                .occlude()
                .role(Role::AlertDialog)
                .aria_label(SharedString::from(words.label(kind)))
                .absolute()
                .top(px(16.))
                .left(px(16.))
                .right(px(16.))
                .p(px(12.))
                .rounded(px(6.))
                .bg(colour(theme.paper))
                .border_1()
                .border_color(colour(theme.line_2))
                .shadow_md()
                .flex()
                .flex_col()
                .gap(px(10.))
                .text_size(px(13.))
                .text_color(colour(theme.t_1))
                .child(SharedString::from(message.clone()))
                // A prompt's answer, which starts as the page gives it and goes with OK.
                .children((kind == "prompt").then(|| {
                    let typing = cx.entity().downgrade();
                    Field::new(("page-dialog-answer", self.dialogs))
                        .aria_label(message.clone())
                        .focus_when(self.asks_for_words.clone())
                        .default_value(default.clone())
                        .on_change(move |typed, _, cx| {
                            let typed = typed.to_string();
                            let _ = typing.update(cx, |this, _| {
                                if let Some((_, _, answer)) = &mut this.dialog {
                                    *answer = typed;
                                }
                            });
                        })
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.))
                        .children(cancel)
                        .child(button("page-dialog-ok", words.ok, true, cx)),
                )
                .test_support()
        });
        let entity = cx.entity().downgrade();
        let input = cx.entity();
        let off = cx.entity().downgrade();
        let focus = self.focus.clone();
        let frame = self.frame.clone();
        let surface = canvas(
            move |bounds, window, cx| {
                let (scale, zoom) = (window.scale_factor(), window.page_zoom());
                if let Some(entity) = entity.upgrade() {
                    entity.update(cx, |this, _| this.laid_out(bounds, scale, zoom));
                }
            },
            move |bounds, (), window, cx| {
                if let Some(frame) = frame {
                    let _ = window.paint_image(bounds, bounds, Corners::default(), frame, 0, false);
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && !bounds.contains(&event.position) {
                        let _ = off.update(cx, |this, _| this.dragged_off(event, window));
                    }
                });
                // An input method's composition and commits come to the page while it has the window's focus.
                window.handle_input(&focus, ElementInputHandler::new(bounds, input), cx);
            },
        )
        .size_full();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colour(theme.n_1))
            .child(
                div()
                    .id("page")
                    .flex_1()
                    .relative()
                    .overflow_hidden()
                    .bg(gpui_kit::white())
                    .track_focus(&self.focus)
                    .cursor(self.cursor)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::held))
                    .on_mouse_down(MouseButton::Middle, cx.listener(Self::held))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, _, _| {
                            this.mouse(
                                MouseKind::Down,
                                event.position,
                                Some(event.button),
                                event.click_count,
                                keys::flags(&event.modifiers),
                            );
                        }),
                    )
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::let_go))
                    .on_mouse_up(MouseButton::Middle, cx.listener(Self::let_go))
                    // Let go off the page, where a selection or a drag was pulled past its edge: the page hears it, or it
                    // would hold on.
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::let_go_off))
                    .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::let_go_off))
                    // Off the page, nothing of it is under the pointer.
                    .on_hover(cx.listener(|this, over: &bool, window, _| {
                        if !over && this.pressed.is_none() {
                            this.mouse(MouseKind::Leave, window.mouse_position(), None, 0, 0);
                        }
                    }))
                    .on_drag_move(cx.listener(
                        |this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                            let at = event.event.position;
                            let held = keys::flags(&event.event.modifiers);
                            if event.bounds.contains(&at) {
                                let files = event.drag(cx).paths().to_vec();
                                this.dragged(DragKind::Over, at, &files, "", held);
                            } else if this.dragged_over {
                                this.dragged(DragKind::Leave, at, &[], "", held);
                            }
                        },
                    ))
                    .on_drop(cx.listener(|this, files: &ExternalPaths, window, _| {
                        let at = window.mouse_position();
                        this.dragged(DragKind::Drop, at, files.paths(), "", 0);
                    }))
                    .on_drag_move(cx.listener(
                        |this, event: &DragMoveEvent<ExternalText>, _, cx| {
                            let at = event.event.position;
                            let held = keys::flags(&event.event.modifiers);
                            if event.bounds.contains(&at) {
                                let words = event.drag(cx).0.clone();
                                this.dragged(DragKind::Over, at, &[], &words, held);
                            } else if this.dragged_over {
                                this.dragged(DragKind::Leave, at, &[], "", held);
                            }
                        },
                    ))
                    .on_drop(cx.listener(|this, words: &ExternalText, window, _| {
                        let at = window.mouse_position();
                        this.dragged(DragKind::Drop, at, &[], &words.0, 0);
                    }))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseUpEvent, _, _| {
                            this.mouse(
                                MouseKind::Up,
                                event.position,
                                Some(event.button),
                                event.click_count,
                                keys::flags(&event.modifiers),
                            );
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, _| {
                        this.mouse(
                            MouseKind::Move,
                            event.position,
                            event.pressed_button,
                            0,
                            keys::flags(&event.modifiers),
                        );
                    }))
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, _, _| {
                        let Some(page) = this.page else { return };
                        let (dx, dy) = match event.delta {
                            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
                            // A line is about 40 points, as Chromium scrolls one.
                            ScrollDelta::Lines(delta) => (delta.x * 40.0, delta.y * 40.0),
                        };
                        let (dx, dy) = (dx * this.zoom, dy * this.zoom);
                        let (x, y) = this.inside(event.position);
                        // Chromium hit-tests a wheel where the pointer last moved: a wheel with no move before it
                        // (a trackpad flick as the window comes forward, or a driver) would scroll nothing.
                        this.mouse(
                            MouseKind::Move,
                            event.position,
                            None,
                            0,
                            keys::flags(&event.modifiers),
                        );
                        this.web.send(ToHelper::Wheel {
                            page,
                            x,
                            y,
                            dx,
                            dy,
                            modifiers: keys::flags(&event.modifiers),
                        });
                    }))
                    .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if this.dialog_key(&event.keystroke, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        let stroke = &event.keystroke;
                        // What is typed in a dialog over it isn't the page's.
                        if the_window_s(stroke) || !this.focus.is_focused(window) {
                            return;
                        }
                        this.worked = Some(Instant::now());
                        let _held = this.clipboard_for(Some(stroke), cx);
                        this.key(
                            KeyKind::Down,
                            &stroke.key,
                            stroke.key_char.as_deref(),
                            keys::flags(&stroke.modifiers),
                        );
                        cx.stop_propagation();
                    }))
                    .on_key_up(cx.listener(|this, event: &KeyUpEvent, window, _| {
                        if !this.focus.is_focused(window) {
                            return;
                        }
                        let stroke = &event.keystroke;
                        this.key(
                            KeyKind::Up,
                            &stroke.key,
                            None,
                            keys::flags(&stroke.modifiers),
                        );
                    }))
                    .child(surface)
                    .children(nodes)
                    .children(dialog),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext as _, Entity, TestAppContext};

    /// A window around a page, which counts how often it is drawn.
    struct Around {
        page: Entity<PageView>,
        drawn: Rc<Cell<usize>>,
    }

    impl Render for Around {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.drawn.set(self.drawn.get() + 1);
            div().size(px(200.)).child(self.page.clone())
        }
    }

    /// A page that moves is shown moving with the window around it drawn for its first frame alone, and for one of
    /// another size.
    #[gpui_kit::test]
    fn a_page_s_next_frame_draws_nothing_around_it_again(cx: &mut TestAppContext) {
        cx.update(althar_kit::init);
        let drawn = Rc::<Cell<usize>>::default();
        let (counts, (_events, heard)) = (drawn.clone(), std::sync::mpsc::channel());
        let web = Web::new("no-helper".into(), std::env::temp_dir(), "t");
        let (around, cx) = cx.add_window_view(|_, cx| Around {
            page: cx.new(|cx| PageView::watching(web, 1, heard, cx)),
            drawn: counts,
        });
        let page = around.read_with(cx, |around, _| around.page.clone());
        let mut frame = |width: u32, shade: u8| {
            let pixels = Arc::new(vec![shade; (width * 10 * 4) as usize]);
            let frame = Heard::Page(PageEvent::Frame {
                width,
                height: 10,
                pixels,
            });
            page.update(cx, |page, cx| page.heard(frame, cx));
            cx.run_until_parked();
            (drawn.get(), page.read_with(cx, |page, _| page.frames()))
        };
        let (first, _) = frame(10, 1);
        assert_eq!(frame(10, 2), (first, 2));
        assert_eq!(frame(10, 3), (first, 3));
        let (resized, frames) = frame(20, 4);
        assert!(resized > first && frames == 4);
        assert_eq!(frame(20, 5), (resized, 5));
    }

    #[gpui_kit::test]
    fn a_page_of_its_own_that_crashed_is_gone_and_one_it_shows_is_its_keepers_to_say(
        cx: &mut TestAppContext,
    ) {
        cx.update(althar_kit::init);
        let web = || Web::new("no-helper".into(), std::env::temp_dir(), "t");
        let (_events, heard) = std::sync::mpsc::channel();
        let own = cx.new(|cx| PageView::new(web(), "http://localhost:1/".into(), None, None, cx));
        let shown = cx.new(|cx| PageView::watching(web(), 1, heard, cx));
        for (page, gone) in [(own, true), (shown, false)] {
            let crashed = FromHelper::Crashed {
                page: 1,
                why: "its renderer ended".into(),
            };
            page.update(cx, |page, cx| page.heard(Heard::Page(crashed.into()), cx));
            page.read_with(cx, |page, _| {
                assert_eq!(*page.standing() == Standing::Gone, gone);
            });
        }
    }

    /// A page asking is answered from the keyboard, as the system's own dialog is: Return is OK, Escape is Cancel.
    #[gpui_kit::test]
    fn a_page_s_dialog_is_answered_by_return_and_escape(cx: &mut TestAppContext) {
        cx.update(althar_kit::init);
        let (_events, heard) = std::sync::mpsc::channel();
        let web = Web::new("no-helper".into(), std::env::temp_dir(), "t");
        let (around, cx) = cx.add_window_view(|_, cx| Around {
            page: cx.new(|cx| PageView::watching(web, 1, heard, cx)),
            drawn: Rc::default(),
        });
        let page = around.read_with(cx, |around, _| around.page.clone());
        for (kind, key) in [
            ("confirm", "enter"),
            ("confirm", "escape"),
            ("prompt", "enter"),
            ("prompt", "escape"),
        ] {
            page.update_in(cx, |page, window, cx| {
                page.focus.focus(window, cx);
                let said = FromHelper::Dialog {
                    page: 1,
                    kind: kind.into(),
                    message: "Leave?".into(),
                    default: "no".into(),
                };
                page.heard(Heard::Page(PageEvent::Said(said)), cx);
            });
            cx.run_until_parked();
            assert!(page.read_with(cx, |page, _| page.dialog().is_some()));
            // Another key is the page's, or its field's.
            cx.simulate_keystrokes("a");
            assert!(page.read_with(cx, |page, _| page.dialog().is_some()));
            cx.simulate_keystrokes(key);
            assert!(
                page.read_with(cx, |page, _| page.dialog().is_none()),
                "{kind} {key}"
            );
            assert!(page.update_in(cx, |page, window, _| page.focus.is_focused(window)));
        }
    }
}
