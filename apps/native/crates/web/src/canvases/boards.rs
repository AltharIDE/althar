//! A canvas of boards as the main process holds it, and what goes between the window and the ground the boards are
//! drawn on: `BOARDS_LIMITS` and `readBoards` of `packages/contracts/src/canvases/canvases.ts`, and `boardsAt`,
//! `groundChangeOf`, `groundPinsOf`, `groundPartOf` and `groundDownloadOf` of `apps/desktop/src/main/canvases/boards.ts`.
//!
//! Not here: `CanvasPointed`, `CanvasGroundNews` and `GroundState` are types of what the ground says back, made and
//! read by the helper's own protocol; `GroundChange` leaves out its `chip`, which `groundChangeOf` never sets.

use std::collections::HashSet;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use super::address::BOARDS_ENTRY;
use super::board_download::BoardFormat;
use super::manifest::{artifact_path, file_in, is_digest, manifest_at};

pub const BOARDS_LIMITS_PAGES: usize = 40;
/// Boards in all of a canvas's pages.
pub const BOARDS_LIMITS_BOARDS: usize = 120;
/// A page's and a board's name, in characters.
pub const BOARDS_LIMITS_NAME: usize = 80;
/// A board's width and height, in CSS pixels.
pub const BOARDS_LIMITS_SMALLEST: f64 = 120.0;
pub const BOARDS_LIMITS_LARGEST: f64 = 10_000.0;

/// A board: its name, the file of the canvas drawn on it, and the size it is drawn at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CanvasBoard {
    pub name: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CanvasBoardsPage {
    pub name: String,
    pub boards: Vec<CanvasBoard>,
}

/// A canvas of boards, its pages in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CanvasBoards {
    pub pages: Vec<CanvasBoardsPage>,
}

/// JS's `trim`: the white space and line terminators of ECMAScript.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// ECMAScript's `\s`.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// A string's length as JS counts it, in UTF-16 units.
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn is_record(value: &Value) -> bool {
    value.is_object()
}

/// What a board can be: a page of its own, or a picture. `/\.(html?|svg|png|jpe?g|gif|webp|avif)$/i`
fn is_board_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [
        ".html", ".htm", ".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif",
    ]
    .iter()
    .any(|end| lower.ends_with(end))
}

fn fail<T>(why: String) -> Result<T, String> {
    Err(why)
}

/// A canvas of boards read from its entry's words, checked against the files it holds (`has`): each page named, each
/// board named once on its page, its file one of the canvas's pages or pictures, and its size whole pixels in bounds.
/// What is wrong is said for the agent that wrote it.
pub fn read_boards(words: &str, has: &dyn Fn(&str) -> bool) -> Result<CanvasBoards, String> {
    let Ok(said) = serde_json::from_str::<Value>(words) else {
        return fail(format!("{BOARDS_ENTRY} isn’t JSON."));
    };
    if !is_record(&said) {
        return fail(format!(
            "{BOARDS_ENTRY} is an object with pages, or with the boards of its one page."
        ));
    }
    let listed: Option<Vec<Value>> =
        if let Some(pages) = said.get("pages").and_then(Value::as_array) {
            Some(pages.clone())
        } else if let Some(boards) = said.get("boards").filter(|boards| boards.is_array()) {
            let name = match said.get("name").and_then(Value::as_str) {
                Some(name) if !js_trim(name).is_empty() => name.to_string(),
                _ => "Page 1".to_string(),
            };
            Some(vec![serde_json::json!({ "name": name, "boards": boards })])
        } else {
            None
        };
    let Some(listed) = listed.filter(|listed| !listed.is_empty()) else {
        return fail(format!(
            "{BOARDS_ENTRY} has no pages: give it pages, each with a name and its boards, or the boards of its one page."
        ));
    };
    if listed.len() > BOARDS_LIMITS_PAGES {
        return fail(format!(
            "It has {} pages; a canvas can have at most {BOARDS_LIMITS_PAGES}.",
            listed.len()
        ));
    }
    let mut pages = Vec::new();
    let mut page_names = HashSet::new();
    let mut count = 0;
    for (at, page) in listed.iter().enumerate() {
        let Some(page_boards) = page
            .get("boards")
            .and_then(Value::as_array)
            .filter(|_| is_record(page))
        else {
            return fail(format!(
                "Page {} is an object with a name and its boards.",
                at + 1
            ));
        };
        let name = page
            .get("name")
            .and_then(Value::as_str)
            .map(js_trim)
            .unwrap_or("");
        if name.is_empty() || js_len(name) > BOARDS_LIMITS_NAME {
            return fail(format!(
                "Page {} needs a name of 1 to {BOARDS_LIMITS_NAME} characters.",
                at + 1
            ));
        }
        if !page_names.insert(name.to_string()) {
            return fail(format!(
                "Two pages are called {name}; each page’s name is its own."
            ));
        }
        if page_boards.is_empty() {
            return fail(format!("{name} has no boards."));
        }
        let mut boards = Vec::new();
        let mut board_names = HashSet::new();
        for (place, board) in page_boards.iter().enumerate() {
            let place_of = format!("Board {} of {name}", place + 1);
            if !is_record(board) {
                return fail(format!(
                    "{place_of} is an object with a name, a file, a width and a height."
                ));
            }
            let title = board
                .get("name")
                .and_then(Value::as_str)
                .map(js_trim)
                .unwrap_or("");
            if title.is_empty() || js_len(title) > BOARDS_LIMITS_NAME {
                return fail(format!(
                    "{place_of} needs a name of 1 to {BOARDS_LIMITS_NAME} characters."
                ));
            }
            if !board_names.insert(title.to_string()) {
                return fail(format!(
                    "Two boards on {name} are called {title}; each board’s name on a page is its own."
                ));
            }
            let file = board.get("file").and_then(Value::as_str).unwrap_or("");
            let file = file.strip_prefix("./").unwrap_or(file);
            if file.is_empty() || !is_board_file(file) {
                return fail(format!(
                    "{title} on {name} needs a file: a page (.html) or a picture (.svg, .png, .jpg, .gif, .webp, .avif) of the canvas."
                ));
            }
            if !has(file) {
                return fail(format!(
                    "{title} on {name} is drawn from {file}, which isn’t in the canvas."
                ));
            }
            let size = |key: &str| {
                board
                    .get(key)
                    .and_then(Value::as_f64)
                    .filter(|v| {
                        v.fract() == 0.0
                            && *v >= BOARDS_LIMITS_SMALLEST
                            && *v <= BOARDS_LIMITS_LARGEST
                    })
                    .map(|v| v as u32)
            };
            let (Some(width), Some(height)) = (size("width"), size("height")) else {
                return fail(format!(
                    "{title} on {name} needs a width and a height in whole pixels, from {} to 10,000, such as 1440 by 900 or 390 by 844.",
                    BOARDS_LIMITS_SMALLEST as u32
                ));
            };
            boards.push(CanvasBoard {
                name: title.to_string(),
                file: file.to_string(),
                width,
                height,
            });
        }
        count += boards.len();
        if count > BOARDS_LIMITS_BOARDS {
            return fail(format!(
                "It has more than {BOARDS_LIMITS_BOARDS} boards; a canvas can have at most that many."
            ));
        }
        pages.push(CanvasBoardsPage {
            name: name.to_string(),
            boards,
        });
    }
    Ok(CanvasBoards { pages })
}

/// A canvas's pages and boards, from the version's canvas.json, or `None` where the version isn't a canvas of boards.
pub fn boards_at(root: &Path, manifest: &str) -> Option<CanvasBoards> {
    let read = manifest_at(root, manifest)?;
    if read.entry != BOARDS_ENTRY {
        return None;
    }
    let entry = file_in(&read, BOARDS_ENTRY)?;
    if !is_digest(&entry.sha256) {
        return None;
    }
    let bytes = std::fs::read(artifact_path(root, &entry.sha256)).ok()?;
    let paths: HashSet<&str> = read.files.iter().map(|file| file.path.as_str()).collect();
    read_boards(&String::from_utf8_lossy(&bytes), &|path| {
        paths.contains(path)
    })
    .ok()
}

/// Every board of a page (or of every page), or one board at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GroundView {
    Every,
    One,
}

/// Pointing at a part, moving around, or using the boards as pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GroundTool {
    Point,
    Hand,
    Use,
}

/// A board by its page's place and its own on that page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct GroundAt {
    pub page: i64,
    pub board: i64,
}

/// How far the ground zooms: to fit, a step in or out, or a scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GroundZoom {
    Fit,
    In,
    Out,
    Scale(f64),
}

impl Serialize for GroundZoom {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            GroundZoom::Fit => serializer.serialize_str("fit"),
            GroundZoom::In => serializer.serialize_str("in"),
            GroundZoom::Out => serializer.serialize_str("out"),
            GroundZoom::Scale(scale) => serializer.serialize_f64(*scale),
        }
    }
}

/// What the window asks the ground to change.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GroundChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<GroundView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<GroundTool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<GroundAt>,
    /// The board before or after the one shown, through every page: -1 or 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<GroundZoom>,
}

const LONGEST: usize = 400;

/// `whole`: an integer number from `low` to `high`.
fn whole(value: Option<&Value>, low: i64, high: i64) -> Option<i64> {
    let number = value?.as_f64()?;
    (number.fract() == 0.0 && number >= low as f64 && number <= high as f64)
        .then_some(number as i64)
}

/// What the window asks the ground to change, each part what it should be; `None` for anything else.
pub fn ground_change_of(value: &Value) -> Option<GroundChange> {
    if !(value.is_object() || value.is_array()) {
        return None;
    }
    let mut change = GroundChange::default();
    if let Some(view) = value.get("view") {
        change.view = Some(match view.as_str()? {
            "every" => GroundView::Every,
            "one" => GroundView::One,
            _ => return None,
        });
    }
    if let Some(tool) = value.get("tool") {
        change.tool = Some(match tool.as_str()? {
            "point" => GroundTool::Point,
            "hand" => GroundTool::Hand,
            "use" => GroundTool::Use,
            _ => return None,
        });
    }
    if value.get("page").is_some() {
        change.page = Some(whole(value.get("page"), -1, 1_000)?);
    }
    if let Some(board) = value.get("board") {
        if !(board.is_object() || board.is_array()) {
            return None;
        }
        change.board = Some(GroundAt {
            page: whole(board.get("page"), 0, 1_000)?,
            board: whole(board.get("board"), 0, 1_000)?,
        });
    }
    if let Some(step) = value.get("step") {
        change.step = Some(match step.as_f64() {
            Some(1.0) => 1,
            Some(-1.0) => -1,
            _ => return None,
        });
    }
    if let Some(zoom) = value.get("zoom") {
        change.zoom = Some(match zoom.as_str() {
            Some("fit") => GroundZoom::Fit,
            Some("in") => GroundZoom::In,
            Some("out") => GroundZoom::Out,
            _ => match zoom.as_f64() {
                Some(scale) if scale.is_finite() && scale > 0.0 && scale <= 8.0 => {
                    GroundZoom::Scale(scale)
                }
                _ => return None,
            },
        });
    }
    Some(change)
}

fn name_in(value: Option<&Value>) -> Option<&str> {
    let text = value?.as_str()?;
    (!text.is_empty() && js_len(text) <= LONGEST).then_some(text)
}

fn selector_in(value: Option<&Value>) -> Option<&str> {
    let text = value?.as_str()?;
    (!text.is_empty() && js_len(text) <= 4_000).then_some(text)
}

/// A comment's pin, on the part of a board it was made on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroundPin {
    pub n: i64,
    pub page: String,
    pub board: String,
    pub selector: String,
    /// Answered by an agent: drawn quieter.
    pub answered: bool,
    /// Still in the person's message, not sent: drawn as a draft.
    pub draft: bool,
}

/// The pins the window asks the ground to draw, each what it should be; `None` for anything else.
pub fn ground_pins_of(value: &Value) -> Option<Vec<GroundPin>> {
    let all = value.as_array().filter(|all| all.len() <= 200)?;
    let mut pins = Vec::new();
    for one in all {
        if !(one.is_object() || one.is_array()) {
            return None;
        }
        pins.push(GroundPin {
            n: whole(one.get("n"), 1, 10_000)?,
            page: name_in(one.get("page"))?.to_string(),
            board: name_in(one.get("board"))?.to_string(),
            selector: selector_in(one.get("selector"))?.to_string(),
            answered: one.get("answered") == Some(&Value::Bool(true)),
            draft: one.get("draft") == Some(&Value::Bool(true)),
        });
    }
    Some(pins)
}

/// A part the window asks the ground to find again: its page, board and selector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroundPart {
    pub page: String,
    pub board: String,
    pub selector: String,
}

/// A part the window asks the ground to find again; `None` for anything else.
pub fn ground_part_of(value: &Value) -> Option<GroundPart> {
    if !(value.is_object() || value.is_array()) {
        return None;
    }
    Some(GroundPart {
        page: name_in(value.get("page"))?.to_string(),
        board: name_in(value.get("board"))?.to_string(),
        selector: selector_in(value.get("selector"))?.to_string(),
    })
}

/// A board the ground asks to download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct GroundDownload {
    pub page: i64,
    pub board: i64,
    pub format: BoardFormat,
    pub scale: i64,
}

/// A board the ground asks to download, each part what it should be; `None` for anything else. Whether the board is
/// there and draws at that size is the download's to check, against the version's own boards.
pub fn ground_download_of(value: &Value) -> Option<GroundDownload> {
    if !(value.is_object() || value.is_array()) {
        return None;
    }
    Some(GroundDownload {
        page: whole(value.get("page"), 0, 1_000)?,
        board: whole(value.get("board"), 0, 1_000)?,
        scale: whole(value.get("scale"), 1, 3)?,
        format: BoardFormat::parse(value.get("format")?.as_str()?)?,
    })
}
