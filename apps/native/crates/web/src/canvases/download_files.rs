//! What a download of a canvas writes and names: `safeName`, `safeStoredPath`, `reserveFolder`, `boardOutputs`,
//! `BOARD_PRINT`, `storedBoards`, `boardPrintAt` and `boardPrint` of `apps/desktop/src/main/canvases/downloadFiles.ts`.
//! `reserve_folder` and `stored_boards` use `std::fs`, blocking.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use icu_normalizer::ComposingNormalizerBorrowed;
use url::Url;

use super::address::{BOARDS_ENTRY, canvas_address, is_reserved_canvas_path};
use super::boards::{CanvasBoard, CanvasBoards, is_js_space, js_trim, read_boards};
use super::manifest::{CANVAS_LIMITS, CanvasManifest, artifact_path, is_digest};

/// `/[<>:"/\\|?*\p{Cc}\p{Cs}]/u`
fn forbidden(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
}

/// `/^(?:con|prn|aux|nul|conin\$|conout\$|com[0-9¹²³]|lpt[0-9¹²³])\s*(?:\.|$)/i`
fn is_device(text: &str) -> bool {
    let lower: String = text.chars().map(|c| c.to_ascii_lowercase()).collect();
    let mut names: Vec<String> = ["con", "prn", "aux", "nul", "conin$", "conout$"]
        .iter()
        .map(|name| name.to_string())
        .collect();
    for digit in "0123456789¹²³".chars() {
        names.push(format!("com{digit}"));
        names.push(format!("lpt{digit}"));
    }
    names.iter().any(|name| {
        lower.strip_prefix(name.as_str()).is_some_and(|rest| {
            let rest = rest.trim_start_matches(is_js_space);
            rest.is_empty() || rest.starts_with('.')
        })
    })
}

/// A person's label can contain characters that would be a path or a device on some systems.
pub fn safe_name(label: &str) -> String {
    let normal = ComposingNormalizerBorrowed::new_nfc().normalize(js_trim(label));
    let cut: String = normal
        .chars()
        .take(60)
        .map(|part| if forbidden(part) { '_' } else { part })
        .collect();
    let clean = cut.trim_end_matches(['.', ' ']);
    if is_device(clean) {
        format!("_{clean}")
    } else if clean.is_empty() {
        althar_words::words().main.app.canvases.untitled.to_string()
    } else {
        clean.to_string()
    }
}

/// Source paths must survive unchanged, including when saved on Windows.
pub fn safe_stored_path(path: &str) -> bool {
    path.split('/').all(|part| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.chars().any(forbidden)
            && !is_device(part)
    })
}

/// Reserve the folder with mkdir so concurrent downloads cannot choose the same one.
pub fn reserve_folder(parent: &Path, name: &str) -> std::io::Result<PathBuf> {
    let base = safe_name(name);
    let mut index = 1u32;
    loop {
        let path = parent.join(if index == 1 {
            base.clone()
        } else {
            format!("{base}-{index}")
        });
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut made = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
        match made.create(&path) {
            Ok(()) => return Ok(path),
            Err(failure) if failure.kind() == std::io::ErrorKind::AlreadyExists => index += 1,
            Err(failure) => return Err(failure),
        }
    }
}

fn distinct(label: &str, used: &mut HashSet<String>) -> String {
    let base = safe_name(label);
    let mut name = base.clone();
    let mut index = 2;
    while used.contains(&name.to_lowercase()) {
        name = format!("{base}-{index}");
        index += 1;
    }
    used.insert(name.to_lowercase());
    name
}

/// One board's place in a download: its page's folder name and its file's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardOutput {
    pub board: CanvasBoard,
    pub page: String,
    pub name: String,
}

/// Keep boards in their published order and give each its own file on case-insensitive disks.
pub fn board_outputs(boards: &CanvasBoards) -> Vec<BoardOutput> {
    let mut pages = HashSet::new();
    let mut outputs = Vec::new();
    for page in &boards.pages {
        let folder = distinct(&page.name, &mut pages);
        let mut names = HashSet::new();
        for board in &page.boards {
            outputs.push(BoardOutput {
                board: board.clone(),
                page: folder.clone(),
                name: format!("{}.png", distinct(&board.name, &mut names)),
            });
        }
    }
    outputs
}

/// Where a version's print document is served, under its address.
pub const BOARD_PRINT: &str = ".althar/print.html";

/// The boards of a version whose entry is `canvas.json`, read from the store; `None` where it isn't one or can't be read.
pub fn stored_boards(root: &Path, manifest: &CanvasManifest) -> Option<CanvasBoards> {
    if manifest.entry != BOARDS_ENTRY {
        return None;
    }
    let entry = manifest
        .files
        .iter()
        .find(|file| file.path == manifest.entry)?;
    if !is_digest(&entry.sha256) || entry.size_f64() > CANVAS_LIMITS.text as f64 {
        return None;
    }
    let bytes = std::fs::read(artifact_path(root, &entry.sha256)).ok()?;
    if bytes.len() as u64 > CANVAS_LIMITS.text {
        return None;
    }
    let paths: HashSet<&str> = manifest
        .files
        .iter()
        .filter(|file| is_digest(&file.sha256))
        .map(|file| file.path.as_str())
        .collect();
    read_boards(&String::from_utf8_lossy(&bytes), &|path| {
        paths.contains(path)
            && !is_reserved_canvas_path(path)
            && path
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..")
    })
    .ok()
}

/// The canvas and version a print document is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasRef {
    pub canvas_id: String,
    pub version: u32,
}

/// The print document for the address asked: every board, or the one `?board=` names; `None` for anything else.
pub fn board_print_at(
    root: &Path,
    manifest: &CanvasManifest,
    host: &str,
    version: u32,
    address: &str,
) -> Option<String> {
    let index = Url::parse(address)
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == "board")
        .map(|(_, value)| value.into_owned());
    // `/^\d{1,3}$/`
    if let Some(index) = &index
        && (index.is_empty() || index.len() > 3 || !index.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let boards = stored_boards(root, manifest)?;
    board_print(
        &CanvasRef {
            canvas_id: format!("cnv_{host}"),
            version,
        },
        &boards,
        index.map(|index| index.parse().unwrap_or(0)),
    )
}

/// The same board viewport is used on paper and in a screenshot.
pub fn board_print(
    target: &CanvasRef,
    boards: &CanvasBoards,
    index: Option<usize>,
) -> Option<String> {
    let all: Vec<&CanvasBoard> = boards.pages.iter().flat_map(|page| &page.boards).collect();
    let chosen: Vec<&CanvasBoard> = match index {
        None => all,
        Some(index) => all.into_iter().skip(index).take(1).collect(),
    };
    if chosen.is_empty() {
        return None;
    }
    let styles: Vec<String> = chosen
        .iter()
        .enumerate()
        .map(|(i, board)| {
            format!(
                "@page board{i} {{ size: {w}px {h}px; margin: 0; }}\n     #board{i} {{ page: board{i}; width: {w}px; height: {h}px; }}",
                w = board.width,
                h = board.height
            )
        })
        .collect();
    let sections: Vec<String> = chosen
        .iter()
        .enumerate()
        .map(|(i, board)| {
            let src = canvas_address(&target.canvas_id, target.version, &board.file);
            let lower = board.file.to_ascii_lowercase();
            let content = if lower.ends_with(".html") || lower.ends_with(".htm") {
                format!("<iframe src=\"{src}\" scrolling=\"no\"></iframe>")
            } else {
                format!("<img src=\"{src}\" alt=\"\">")
            };
            format!("<section id=\"board{i}\">{content}</section>")
        })
        .collect();
    Some(format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><style>
    @page {{ margin: 0; }}
    html, body {{ margin: 0; padding: 0; }}
    section {{ overflow: hidden; }}
    iframe, img {{ display: block; border: 0; width: 100%; height: 100%; }}
    img {{ object-fit: contain; }}
    @media print {{
      section + section {{ break-before: page; }}
      section {{ break-inside: avoid; }}
    }}
    {}
  </style></head><body>{}</body></html>",
        styles.join("\n"),
        sections.join("\n")
    ))
}
