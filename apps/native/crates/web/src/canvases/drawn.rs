//! A version downloaded: what `downloadCanvas` and `downloadBoard` do in `apps/desktop/src/main/canvases/download.ts`,
//! in two halves, since the window asks where to save between them. [`Canvases::download`] and [`Canvases::board_download`]
//! check what is asked and say what to ask the person for ([`Saves`]); [`Canvases::save`] draws it, in a page of its own
//! nobody sees, and writes it there. Everything here blocks, and every refusal is in words the window shows.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use althar_words::words;
use base64::Engine;
use serde_json::{Value, json};

use super::address::canvas_address;
use super::board_download::BoardFormat;
use super::boards::GroundDownload;
use super::download::{
    BoardRefusal, DRAW_TIME_MS, PAGE_HEIGHT, PAGE_WIDTH, board_plan, page_shot_height,
    print_address, print_to_pdf_params, screenshot_params, scrollbars_hidden_params, svg_draws,
};
use super::download_files::{
    BOARD_PRINT, board_outputs, reserve_folder, safe_name, safe_stored_path, stored_boards,
};
use super::manifest::{
    CANVAS_LIMITS, CanvasFile, CanvasKind, CanvasManifest, artifact_path, canvas_kind_of, file_in,
    is_digest, manifest_at,
};
use super::shown::Canvases;
use super::views::CanvasTarget;
use crate::protocol::FromHelper;
use crate::web::{Devtools, PageEvent, Web};

/// What a version downloads as, each kind its own (the contract's `CANVAS_DOWNLOADS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadFormat {
    Source,
    Svg,
    Png,
    Pdf,
    Files,
}

impl DownloadFormat {
    /// What a kind offers, the first of them the usual one.
    pub fn of(kind: CanvasKind) -> &'static [DownloadFormat] {
        use DownloadFormat::{Files, Pdf, Png, Source, Svg};
        match kind {
            CanvasKind::Markdown | CanvasKind::Picture => &[Source],
            CanvasKind::Mermaid => &[Svg, Png, Source],
            CanvasKind::Svg => &[Source, Png],
            CanvasKind::Html | CanvasKind::Boards => &[Png, Pdf, Files],
        }
    }
}

/// Where a download goes, for the window to ask: a file by the name and extension suggested, or a folder to make one in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saves {
    File { name: String, extension: String },
    Folder,
}

/// A download checked, and what it asks the person.
#[derive(Clone, Debug)]
pub struct Download {
    pub saves: Saves,
    target: CanvasTarget,
    makes: Makes,
}

#[derive(Clone, Debug)]
enum Makes {
    /// A stored file as it is.
    Copy(PathBuf),
    /// Every file of the version, each at its path in a folder of this name.
    Files(String, Vec<(PathBuf, String)>),
    Drawn(Drawn),
    /// Each board's PNG, in its page's folder, in a folder of this name.
    Boards(String, Vec<(Drawn, String, String)>),
}

#[derive(Clone, Debug)]
enum Drawn {
    /// An SVG drawn as a PNG at twice its size, or, where `false`, checked and written as it is.
    Svg(String, bool),
    /// A page's own height, from its top.
    Page(String),
    /// A page, or `boards` of them, printed; a canvas's boards with no margins.
    Pdf(String, usize),
    Board {
        address: String,
        width: u32,
        height: u32,
        scale: u32,
        jpeg: bool,
    },
}

fn stored(root: &Path, file: &CanvasFile) -> Result<PathBuf, String> {
    if !is_digest(&file.sha256) {
        return Err(words().main.app.canvases.file_missing.to_owned());
    }
    Ok(artifact_path(root, &file.sha256))
}

impl Canvases {
    /// Checks a version's download as `format`, named `name`. `svg` is a diagram's, as the window drew it.
    pub fn download(
        &self,
        target: &CanvasTarget,
        name: &str,
        format: DownloadFormat,
        svg: Option<String>,
    ) -> Result<Download, String> {
        let said = words().main.app.canvases;
        let root = self.root();
        let manifest = manifest_at(root, &target.manifest).ok_or(said.no_version)?;
        let entry = file_in(&manifest, "").ok_or(said.no_version)?;
        let kind = canvas_kind_of(&manifest.entry).ok_or(said.no_version)?;
        if !DownloadFormat::of(kind).contains(&format) {
            return Err(said.format.to_owned());
        }
        let file = |extension: &str| Saves::File {
            name: safe_name(name),
            extension: extension.to_owned(),
        };
        let address = |path: &str| canvas_address(&target.canvas_id, target.version, path);
        let (saves, makes) = match (format, kind) {
            (DownloadFormat::Source, _) => {
                let extension = Path::new(&entry.path).extension();
                (
                    file(&extension.unwrap_or_default().to_string_lossy()),
                    Makes::Copy(stored(root, entry)?),
                )
            }
            (DownloadFormat::Files, _) => (
                Saves::Folder,
                Makes::Files(name.to_owned(), files_of(root, &manifest)?),
            ),
            (_, CanvasKind::Svg | CanvasKind::Mermaid) => {
                let text = if kind == CanvasKind::Svg {
                    if entry.size_f64() > CANVAS_LIMITS.text as f64 {
                        return Err(said.svg_too_large.to_owned());
                    }
                    let bytes = fs::read(stored(root, entry)?).map_err(|_| said.file_missing)?;
                    if bytes.len() as u64 > CANVAS_LIMITS.text {
                        return Err(said.svg_too_large.to_owned());
                    }
                    String::from_utf8_lossy(&bytes).into_owned()
                } else {
                    svg.ok_or(said.not_drawn)?
                };
                let png = format == DownloadFormat::Png;
                let extension = if png { "png" } else { "svg" };
                (file(extension), Makes::Drawn(Drawn::Svg(text, png)))
            }
            (_, CanvasKind::Html) => {
                if !stored(root, entry)?.is_file() {
                    return Err(said.page_missing.to_owned());
                }
                match format {
                    DownloadFormat::Pdf => (file("pdf"), Makes::Drawn(Drawn::Pdf(address(""), 0))),
                    _ => (file("png"), Makes::Drawn(Drawn::Page(address("")))),
                }
            }
            _ => {
                let boards = stored_boards(root, &manifest).ok_or(said.boards_unread)?;
                let print = address(BOARD_PRINT);
                let outputs = board_outputs(&boards);
                if format == DownloadFormat::Pdf {
                    let drawn = Drawn::Pdf(print, outputs.len());
                    (file("pdf"), Makes::Drawn(drawn))
                } else {
                    let mut drawn: Vec<(Drawn, String, String)> = outputs
                        .into_iter()
                        .enumerate()
                        .map(|(index, output)| {
                            let board = Drawn::Board {
                                address: print_address(&print, Some(index)),
                                width: output.board.width,
                                height: output.board.height,
                                scale: 1,
                                jpeg: false,
                            };
                            (board, output.page, output.name)
                        })
                        .collect();
                    if drawn.len() == 1 {
                        (file("png"), Makes::Drawn(drawn.remove(0).0))
                    } else {
                        (Saves::Folder, Makes::Boards(name.to_owned(), drawn))
                    }
                }
            }
        };
        Ok(Download {
            saves,
            target: target.clone(),
            makes,
        })
    }

    /// Checks one board's download, from the button on it: named by the board, at exactly the pixels asked for.
    pub fn board_download(
        &self,
        target: &CanvasTarget,
        asked: &GroundDownload,
    ) -> Result<Download, String> {
        let said = words().main.app.canvases;
        let root = self.root();
        let manifest = manifest_at(root, &target.manifest).ok_or(said.no_version)?;
        let boards = stored_boards(root, &manifest).ok_or(said.boards_unread)?;
        let place = |at: i64| usize::try_from(at).map_err(|_| said.no_board);
        let scale = u32::try_from(asked.scale).map_err(|_| said.board_size)?;
        let plan = board_plan(
            &boards,
            place(asked.page)?,
            place(asked.board)?,
            asked.format,
            scale,
        )
        .map_err(|why| match why {
            BoardRefusal::NoBoard => said.no_board,
            BoardRefusal::Format => said.board_format,
            BoardRefusal::Size => said.board_size,
            BoardRefusal::TooLarge => said.board_too_large,
        })?;
        let print = canvas_address(&target.canvas_id, target.version, BOARD_PRINT);
        let address = print_address(&print, Some(plan.index));
        let makes = match asked.format {
            BoardFormat::Svg => {
                let file = (manifest.files.iter())
                    .find(|file| file.path == plan.file)
                    .ok_or(said.board_missing)?;
                Makes::Copy(stored(root, file)?)
            }
            BoardFormat::Pdf => Makes::Drawn(Drawn::Pdf(address, 1)),
            BoardFormat::Png | BoardFormat::Jpg => Makes::Drawn(Drawn::Board {
                address,
                width: plan.width,
                height: plan.height,
                scale,
                jpeg: asked.format == BoardFormat::Jpg,
            }),
        };
        Ok(Download {
            saves: Saves::File {
                name: safe_name(&plan.name),
                extension: asked.format.as_str().to_owned(),
            },
            target: target.clone(),
            makes,
        })
    }

    /// Makes a download where the person said: at `at`, or in a folder of its own in `at`. Gives what was saved.
    pub fn save(&self, download: &Download, at: &Path) -> Result<PathBuf, String> {
        let said = words().main.app.canvases;
        match &download.makes {
            Makes::Copy(source) => staged(at, |path| {
                fs::copy(source, path).map_err(|_| said.save_failed)?;
                Ok(())
            }),
            Makes::Drawn(drawn) => staged(at, |path| {
                let bytes = self.draw(&download.target, drawn)?;
                fs::write(path, bytes).map_err(|_| said.save_failed.to_owned())
            }),
            Makes::Files(name, files) => in_folder(at, name, |folder| {
                for (source, path) in files {
                    let target = path
                        .split('/')
                        .fold(folder.to_owned(), |at, part| at.join(part));
                    let copied = made_beside(&target).and_then(|()| fs::copy(source, &target));
                    copied.map_err(|_| said.folder_failed)?;
                }
                Ok(())
            }),
            Makes::Boards(name, boards) => in_folder(at, name, |folder| {
                for (drawn, page, name) in boards {
                    let bytes = self.draw(&download.target, drawn)?;
                    let target = folder.join(page).join(name);
                    let written = made_beside(&target).and_then(|()| fs::write(&target, bytes));
                    written.map_err(|_| said.folder_failed)?;
                }
                Ok(())
            }),
        }
    }

    /// Draws in a page of its own, gone once it is drawn, however that went.
    fn draw(&self, target: &CanvasTarget, drawn: &Drawn) -> Result<Vec<u8>, String> {
        let said = words().main.app.canvases;
        let address = match drawn {
            // Nothing of the canvas's is loaded where an SVG is laid out.
            Drawn::Svg(..) => None,
            Drawn::Page(address) | Drawn::Pdf(address, _) | Drawn::Board { address, .. } => {
                Some(address.clone())
            }
        };
        let by = Instant::now() + Duration::from_millis(DRAW_TIME_MS);
        let (tell, heard) = mpsc::channel();
        let web = self.web().clone();
        let page = self
            .open_at(
                target,
                address,
                (PAGE_WIDTH, PAGE_HEIGHT),
                1.0,
                move |event| {
                    if !web.dismisses(&event) {
                        event.but_frames(&tell);
                    }
                },
                |_| {},
            )
            .map_err(|_| said.draw_failed)?;
        let done = self
            .web()
            .devtools(page)
            .ok_or_else(|| said.draw_failed.to_owned())
            .and_then(|devtools| {
                let drawing = Drawing {
                    web: self.web(),
                    devtools,
                    by,
                };
                loaded(&heard, by)?;
                drawing.run(drawn)
            });
        self.web().close(page);
        done
    }
}

fn files_of(root: &Path, manifest: &CanvasManifest) -> Result<Vec<(PathBuf, String)>, String> {
    (manifest.files.iter())
        .map(|file| {
            if !safe_stored_path(&file.path) {
                return Err(words().main.app.canvases.unsafe_name.to_owned());
            }
            Ok((stored(root, file)?, file.path.clone()))
        })
        .collect()
}

/// Makes the folder a file goes in, and refuses to write over one there.
fn made_beside(path: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if path.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    Ok(())
}

/// Writes beside where a file goes and moves it there, so one that fails replaces nothing the person had.
fn staged(at: &Path, write: impl FnOnce(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
    let failed = || words().main.app.canvases.save_failed.to_owned();
    let folder = at.parent().ok_or_else(failed)?;
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|_| failed())?;
    let stage = folder.join(format!(
        ".althar-download-{:016x}",
        u64::from_ne_bytes(random)
    ));
    fs::create_dir(&stage).map_err(|_| failed())?;
    let file = stage.join("download");
    let done = write(&file).and_then(|()| fs::rename(&file, at).map_err(|_| failed()));
    let _ = fs::remove_dir_all(&stage);
    done.map(|()| at.to_owned())
}

/// Fills a folder of its own in `parent`, gone where that fails.
fn in_folder(
    parent: &Path,
    name: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let folder = reserve_folder(parent, name)
        .map_err(|_| words().main.app.canvases.folder_failed.to_owned())?;
    match write(&folder) {
        Ok(()) => Ok(folder),
        Err(why) => {
            let _ = fs::remove_dir_all(&folder);
            Err(why)
        }
    }
}

/// What is said of a page that ran out of time, and in the log of who looks for a fault, what it was still at.
fn too_slow(at: &str) -> String {
    if std::env::var_os("ALTHAR_WEB_DEBUG").is_some() {
        eprintln!("althar-web: a download ran out of time at {at}");
    }
    words().main.app.canvases.too_slow.to_owned()
}

/// Waits for the page to have loaded, as `loadURL` does.
fn loaded(heard: &mpsc::Receiver<PageEvent>, by: Instant) -> Result<(), String> {
    let said = words().main.app.canvases;
    loop {
        match heard.recv_timeout(by.saturating_duration_since(Instant::now())) {
            Ok(PageEvent::Said(FromHelper::Address { loading: false, .. })) => return Ok(()),
            Ok(
                PageEvent::Said(FromHelper::Failed { .. } | FromHelper::Crashed { .. })
                | PageEvent::Gone,
            )
            | Err(RecvTimeoutError::Disconnected) => return Err(said.draw_failed.to_owned()),
            Err(RecvTimeoutError::Timeout) => return Err(too_slow("its load")),
            Ok(_) => {}
        }
    }
}

/// Lays an SVG out in the page, which alone parses it: its size, or null where it is none.
const SVG_IN_PAGE: &str = r"async (text, draw) => {
  const parsed = new DOMParser().parseFromString(text, 'image/svg+xml')
  const svg = parsed.documentElement
  if (svg.localName !== 'svg' || svg.namespaceURI !== 'http://www.w3.org/2000/svg' || parsed.querySelector('parsererror')) return null
  if (!draw) return { width: 0, height: 0 }
  // The image decoder keeps scripts and links in the SVG inert, as in the workbench.
  const image = new Image()
  image.src = URL.createObjectURL(new Blob([text], { type: 'image/svg+xml' }))
  await image.decode()
  const box = svg.viewBox.baseVal
  const ratio = box.width > 0 && box.height > 0 ? box.width / box.height : 0
  const sized = (name) => {
    const value = svg.getAttribute(name)?.trim()
    return value !== undefined && value !== '' && !value.endsWith('%')
  }
  const width = Math.ceil(sized('width') || ratio === 0 ? image.naturalWidth : sized('height') ? image.naturalHeight * ratio : box.width)
  const height = Math.ceil(sized('height') || ratio === 0 ? image.naturalHeight : sized('width') ? image.naturalWidth / ratio : box.height)
  image.style.cssText = `display:block;width:${width}px;height:${height}px`
  document.body.style.margin = '0'
  document.body.replaceChildren(image)
  return { width, height }
}";

/// Waits for a page's fonts and pictures, and for every board in a print document; false where a board isn't there.
const PAGE_READY: &str = r"async (boards) => {
  const ready = async (doc) => {
    for (const image of doc.images) image.loading = 'eager'
    await Promise.allSettled([doc.fonts.ready, ...Array.from(doc.images, (image) => image.decode())])
  }
  const documents = [document]
  if (boards > 0) {
    const pieces = document.querySelectorAll('body > section > :is(iframe, img)')
    if (pieces.length !== boards) return false
    for (const piece of pieces) {
      if (piece instanceof HTMLImageElement) {
        try {
          await piece.decode()
        } catch {
          return false
        }
      } else if (piece instanceof HTMLIFrameElement) {
        const inside = piece.contentDocument
        if (inside === null || inside.URL === 'about:blank') return false
        documents.push(inside)
      }
    }
  }
  await Promise.all(documents.map(ready))
  return true
}";

struct Drawing<'a> {
    web: &'a Web,
    devtools: Devtools,
    by: Instant,
}

impl Drawing<'_> {
    fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let left = self.by.saturating_duration_since(Instant::now());
        let said = words().main.app.canvases;
        if left.is_zero() {
            return Err(too_slow(method));
        }
        (self.devtools.call(method, params, left)).map_err(|_| {
            if Instant::now() >= self.by {
                too_slow(method)
            } else {
                said.draw_failed.to_owned()
            }
        })
    }

    /// Runs a script in a world of its own, which the canvas's scripts can't reach.
    fn evaluate(&self, expression: String) -> Result<Value, String> {
        let tree = self.call("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"].clone();
        let world = self.call(
            "Page.createIsolatedWorld",
            json!({ "frameId": frame, "worldName": "althar-download" }),
        )?;
        let answer = self.call(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "contextId": world["executionContextId"],
                "returnByValue": true,
                "awaitPromise": true,
            }),
        )?;
        if !answer["exceptionDetails"].is_null() {
            return Err(words().main.app.canvases.draw_failed.to_owned());
        }
        Ok(answer["result"]["value"].clone())
    }

    /// Makes the page this large, drawn at `scale`: the page's own view, since a page with no window draws only what that
    /// shows, whatever DevTools says its size is.
    fn viewport(&self, width: u32, height: u32, scale: u32) -> Result<(), String> {
        self.call("Emulation.setScrollbarsHidden", scrollbars_hidden_params())?;
        (self.web).resize(self.devtools.page(), width, height, scale as f32);
        let resized = json!([width, height, scale]);
        while self.evaluate("[innerWidth, innerHeight, devicePixelRatio]".to_owned())? != resized {
            std::thread::sleep(Duration::from_millis(20));
        }
        self.drawn()
    }

    /// Waits for the page to be drawn as it is now.
    fn drawn(&self) -> Result<(), String> {
        self.evaluate(
            "new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))"
                .to_owned(),
        )?;
        Ok(())
    }

    fn ready(&self, boards: usize) -> Result<(), String> {
        if self.evaluate(format!("({PAGE_READY})({boards})"))? == Value::Bool(true) {
            return Ok(());
        }
        Err(words().main.app.canvases.board_not_loaded.to_owned())
    }

    fn data(&self, method: &str, params: Value) -> Result<Vec<u8>, String> {
        let answer = self.call(method, params)?;
        (answer["data"].as_str())
            .and_then(|data| base64::engine::general_purpose::STANDARD.decode(data).ok())
            .filter(|bytes| !bytes.is_empty())
            .ok_or_else(|| words().main.app.canvases.draw_failed.to_owned())
    }

    fn shot(&self, width: u32, height: u32, jpeg: bool) -> Result<Vec<u8>, String> {
        self.data(
            "Page.captureScreenshot",
            screenshot_params(width, height, jpeg),
        )
    }

    fn run(&self, drawn: &Drawn) -> Result<Vec<u8>, String> {
        let said = words().main.app.canvases;
        match drawn {
            Drawn::Svg(text, png) => {
                let size = self.evaluate(format!("({SVG_IN_PAGE})({}, {png})", json!(text)))?;
                if size.is_null() {
                    return Err(said.not_svg.to_owned());
                }
                if !png {
                    return Ok(text.clone().into_bytes());
                }
                let side = |name: &str| size[name].as_f64().unwrap_or(0.);
                let (width, height) = (side("width"), side("height"));
                if !svg_draws(width, height) {
                    return Err(said.svg_too_large.to_owned());
                }
                // Drawn on nothing: what it leaves clear stays so in the file.
                self.call(
                    "Emulation.setDefaultBackgroundColorOverride",
                    json!({ "color": { "r": 0, "g": 0, "b": 0, "a": 0 } }),
                )?;
                self.viewport(width as u32, height as u32, 2)?;
                self.shot(width as u32, height as u32, false)
            }
            Drawn::Page(_) => {
                self.viewport(PAGE_WIDTH, PAGE_HEIGHT, 1)?;
                self.ready(0)?;
                let sizes = self.call("Page.getLayoutMetrics", json!({}))?;
                let height = sizes["cssContentSize"]["height"].as_f64().unwrap_or(0.);
                let height = page_shot_height(height);
                // Drawn whole, its view grows to hold it; what it is laid out in stays the window's height, or one as tall as
                // the window would grow with it.
                self.call(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": PAGE_WIDTH, "height": PAGE_HEIGHT, "deviceScaleFactor": 1, "mobile": false,
                    }),
                )?;
                (self.web).resize(self.devtools.page(), PAGE_WIDTH, height, 1.0);
                self.drawn()?;
                self.ready(0)?;
                self.shot(PAGE_WIDTH, height, false)
            }
            Drawn::Pdf(_, boards) => {
                self.ready(*boards)?;
                self.data("Page.printToPDF", print_to_pdf_params(*boards > 0))
            }
            Drawn::Board {
                width,
                height,
                scale,
                jpeg,
                ..
            } => {
                self.viewport(*width, *height, *scale)?;
                self.ready(1)?;
                self.shot(*width, *height, *jpeg)
            }
        }
    }
}
