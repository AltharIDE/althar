//! A canvas of boards: designs laid side by side on pages, as a design tool lays out frames, each board a file of the canvas (a
//! page or a picture) drawn at the size its agent gave it (`readBoards`, packages/contracts/src/canvases/canvases.ts). Its
//! entry, `canvas.json`, says which pages it has and which boards are on each. One page may be written as its boards alone.

use std::collections::HashSet;

use althar_kit::js::{length, trim};
use serde_json::Value;

/// The entry of a canvas of boards.
pub const BOARDS_ENTRY: &str = "canvas.json";

const PAGES: usize = 40;
/// Boards in all of a canvas's pages.
const BOARDS: usize = 120;
/// A page's and a board's name, in characters.
const NAME: usize = 80;
/// A board's width and height, in CSS pixels.
pub const SMALLEST: f64 = 120.0;
pub const LARGEST: f64 = 10_000.0;

/// A board: its name, the file of the canvas drawn on it, and the size it is drawn at.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub name: String,
    pub file: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub name: String,
    pub boards: Vec<Board>,
}

/// A canvas of boards, its pages in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Boards {
    pub pages: Vec<Page>,
}

/// What a board can be: a page of its own, or a picture.
fn is_board_file(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [
        ".html", ".htm", ".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif",
    ]
    .iter()
    .any(|end| lower.ends_with(end))
}

/// A canvas of boards read from its entry's words, checked against the files it holds (`has`): each page named, each
/// board named once on its page, its file one of the canvas's pages or pictures, and its size whole pixels in bounds.
/// What is wrong is said for the agent that wrote it.
pub fn read_boards(words: &str, has: impl Fn(&str) -> bool) -> Result<Boards, String> {
    let Ok(said) = serde_json::from_str::<Value>(words) else {
        return Err(format!("{BOARDS_ENTRY} isn’t JSON."));
    };
    if !said.is_object() {
        return Err(format!(
            "{BOARDS_ENTRY} is an object with pages, or with the boards of its one page."
        ));
    }
    let listed: Option<Vec<Value>> =
        if let Some(pages) = said.get("pages").and_then(Value::as_array) {
            Some(pages.clone())
        } else if let Some(boards) = said.get("boards").filter(|boards| boards.is_array()) {
            let name = match said.get("name").and_then(Value::as_str) {
                Some(name) if !trim(name).is_empty() => name.to_owned(),
                _ => "Page 1".to_owned(),
            };
            Some(vec![serde_json::json!({ "name": name, "boards": boards })])
        } else {
            None
        };
    let Some(listed) = listed.filter(|listed| !listed.is_empty()) else {
        return Err(format!(
            "{BOARDS_ENTRY} has no pages: give it pages, each with a name and its boards, or the boards of its one page."
        ));
    };
    if listed.len() > PAGES {
        return Err(format!(
            "It has {} pages; a canvas can have at most {PAGES}.",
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
            .filter(|_| page.is_object())
        else {
            return Err(format!(
                "Page {} is an object with a name and its boards.",
                at + 1
            ));
        };
        let name = page
            .get("name")
            .and_then(Value::as_str)
            .map(trim)
            .unwrap_or("");
        if name.is_empty() || length(name) > NAME {
            return Err(format!(
                "Page {} needs a name of 1 to {NAME} characters.",
                at + 1
            ));
        }
        if !page_names.insert(name.to_owned()) {
            return Err(format!(
                "Two pages are called {name}; each page’s name is its own."
            ));
        }
        if page_boards.is_empty() {
            return Err(format!("{name} has no boards."));
        }
        let mut boards = Vec::new();
        let mut board_names = HashSet::new();
        for (place, board) in page_boards.iter().enumerate() {
            let place_of = format!("Board {} of {name}", place + 1);
            if !board.is_object() {
                return Err(format!(
                    "{place_of} is an object with a name, a file, a width and a height."
                ));
            }
            let title = board
                .get("name")
                .and_then(Value::as_str)
                .map(trim)
                .unwrap_or("");
            if title.is_empty() || length(title) > NAME {
                return Err(format!(
                    "{place_of} needs a name of 1 to {NAME} characters."
                ));
            }
            if !board_names.insert(title.to_owned()) {
                return Err(format!(
                    "Two boards on {name} are called {title}; each board’s name on a page is its own."
                ));
            }
            let file = board.get("file").and_then(Value::as_str).unwrap_or("");
            let file = file.strip_prefix("./").unwrap_or(file);
            if file.is_empty() || !is_board_file(file) {
                return Err(format!(
                    "{title} on {name} needs a file: a page (.html) or a picture (.svg, .png, .jpg, .gif, .webp, .avif) of the canvas."
                ));
            }
            if !has(file) {
                return Err(format!(
                    "{title} on {name} is drawn from {file}, which isn’t in the canvas."
                ));
            }
            let size = |key: &str| {
                board
                    .get(key)
                    .and_then(Value::as_f64)
                    .filter(|v| v.fract() == 0.0 && *v >= SMALLEST && *v <= LARGEST)
            };
            let (Some(width), Some(height)) = (size("width"), size("height")) else {
                return Err(format!(
                    "{title} on {name} needs a width and a height in whole pixels, from {} to 10,000, such as 1440 by 900 or 390 by 844.",
                    SMALLEST
                ));
            };
            boards.push(Board {
                name: title.to_owned(),
                file: file.to_owned(),
                width,
                height,
            });
        }
        count += boards.len();
        if count > BOARDS {
            return Err(format!(
                "It has more than {BOARDS} boards; a canvas can have at most that many."
            ));
        }
        pages.push(Page {
            name: name.to_owned(),
            boards,
        });
    }
    Ok(Boards { pages })
}
