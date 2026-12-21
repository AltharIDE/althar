//! What a download draws with: the pure parts of `apps/desktop/src/main/canvases/download.ts`, as the DevTools
//! commands Electron's `contents.printToPDF` and its own helpers send. What can't be had: the save and folder dialogs,
//! the hidden `BrowserWindow` the page is drawn in, the debugger attach, the isolated world the SVG is measured in
//! and the staged write (`downloadCanvas`, `downloadBoard`); the helper draws and the shell asks where to save.

use serde_json::{Value, json};

use super::board_download::{
    BOARD_SCALES, BoardFormat, board_file_name, board_formats, draws_at, sized,
};
use super::boards::CanvasBoards;
use super::download_files::BOARD_PRINT;

/// The window a page is drawn in, in CSS pixels.
pub const PAGE_WIDTH: u32 = 1440;
pub const PAGE_HEIGHT: u32 = 900;
/// The tallest a page's screenshot is.
pub const TALLEST: u32 = 20_000;
/// How long a drawing may take, in milliseconds.
pub const DRAW_TIME_MS: u64 = 30_000;

/// Electron's `printToPDF` as the DevTools `Page.printToPDF` takes it: backgrounds printed and the page's own size
/// (`DRAWN_PDF`), with no margins where `zero_margins` (a canvas of boards, one board). Where none are given Electron
/// leaves its defaults: A4 paper of 8.27 by 11.7 inches, which DevTools takes as its paper's size.
pub fn print_to_pdf_params(zero_margins: bool) -> Value {
    let mut params = json!({
        "printBackground": true,
        "preferCSSPageSize": true,
        "landscape": false,
        "displayHeaderFooter": false,
        "scale": 1,
        "paperWidth": 8.27,
        "paperHeight": 11.7,
    });
    if zero_margins {
        params["marginTop"] = json!(0);
        params["marginBottom"] = json!(0);
        params["marginLeft"] = json!(0);
        params["marginRight"] = json!(0);
    }
    params
}

/// `Emulation.setDeviceMetricsOverride`, as `viewport` sends it.
pub fn viewport_params(width: u32, height: u32, scale: u32) -> Value {
    json!({ "width": width, "height": height, "deviceScaleFactor": scale, "mobile": false })
}

/// `Emulation.setScrollbarsHidden`, sent after it.
pub fn scrollbars_hidden_params() -> Value {
    json!({ "hidden": true })
}

/// `Page.captureScreenshot`, as `screenshot` sends it: the view's top left, `width` by `height` of its pixels.
pub fn screenshot_params(width: u32, height: u32, jpeg: bool) -> Value {
    let mut params = json!({
        "format": if jpeg { "jpeg" } else { "png" },
        "captureBeyondViewport": true,
        "fromSurface": true,
        "clip": { "x": 0, "y": 0, "width": width, "height": height, "scale": 1 },
    });
    if jpeg {
        params["quality"] = json!(92);
    }
    params
}

/// How tall a page's screenshot is, from its content's CSS height.
pub fn page_shot_height(content_height: f64) -> u32 {
    content_height.ceil().clamp(1.0, TALLEST as f64) as u32
}

/// Whether an SVG of this size is drawn as a PNG at twice it.
pub fn svg_draws(width: f64, height: f64) -> bool {
    !(width < 1.0
        || height < 1.0
        || width * 2.0 > TALLEST as f64
        || height * 2.0 > TALLEST as f64
        || width * height > 25_000_000.0)
}

/// Why a board can't be downloaded as asked, as the words of `words.main.app.canvases`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardRefusal {
    NoBoard,
    Format,
    Size,
    TooLarge,
}

/// One board's download, checked against the version's own boards.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardPlan {
    pub file: String,
    pub width: u32,
    pub height: u32,
    /// The file's name, without its extension.
    pub name: String,
    /// The board's place among every board of the canvas, as its print document numbers them.
    pub index: usize,
}

/// What `downloadBoard` checks before it draws: the board is there, offers the format, the scale is one of its
/// format's and the board draws at it.
pub fn board_plan(
    boards: &CanvasBoards,
    page: usize,
    board: usize,
    format: BoardFormat,
    scale: u32,
) -> Result<BoardPlan, BoardRefusal> {
    let found = boards
        .pages
        .get(page)
        .and_then(|page| page.boards.get(board))
        .ok_or(BoardRefusal::NoBoard)?;
    if !board_formats(&found.file).contains(&format) {
        return Err(BoardRefusal::Format);
    }
    if if sized(format) {
        !BOARD_SCALES.contains(&scale)
    } else {
        scale != 1
    } {
        return Err(BoardRefusal::Size);
    }
    if !draws_at(found.width as f64, found.height as f64, scale as f64) {
        return Err(BoardRefusal::TooLarge);
    }
    let before: usize = boards
        .pages
        .iter()
        .take(page)
        .map(|page| page.boards.len())
        .sum();
    Ok(BoardPlan {
        file: found.file.clone(),
        width: found.width,
        height: found.height,
        name: board_file_name(&found.name, format, scale),
        index: before + board,
    })
}

/// The print document's address, for one board by its place among all (`?board=`) or for every board.
pub fn print_address(print: &str, index: Option<usize>) -> String {
    match index {
        Some(index) => format!("{print}?board={index}"),
        None => print.to_string(),
    }
}

/// The path of the print document, under a version's address.
pub const PRINT_PATH: &str = BOARD_PRINT;
