//! Ports the pure parts of `apps/desktop/tests/main/canvases/canvases.test.ts`: an HTML canvas's files served only at
//! the address of a version Althar's window opened, from the manifest it named; what a navigation in it may do; a
//! canvas of boards and what the window asks of its ground; the middle button; and the tokens.
//!
//! Skipped (Electron only, or ported elsewhere):
//! - `serve a version while a download holds it and only in its own project`: `startCanvases`' `serveDownload` and the
//!   per-project session protocols are Electron windows and sessions.
//! - `is anything but Althar’s own listeners on this computer`: `reachesAlthar`, ported with `crate::rules`.
//! - `are each checked: only Althar’s windows, a thread’s key and a version whole` and `accepts only download formats
//!   offered for the kind, and checks diagrams and every target field`: `ipc.ts`, Electron's `ipcMain`.
//! - `what a canvas view says is there to be seen` (both): `WebContentsView` events.
//! - In `Althar’s tokens…`, `canvasTokens` is called with its two stylesheets as text; the kit's CSS is not reachable
//!   from the tokens crate, which holds the values as Rust data.

use std::path::{Path, PathBuf};

use althar_web::canvases::address::{BOARDS_GROUND, canvas_address, canvas_host};
use althar_web::canvases::boards::{
    GroundAt, GroundChange, GroundPart, GroundPin, GroundTool, GroundZoom, boards_at,
    ground_change_of, ground_part_of, ground_pins_of,
};
use althar_web::canvases::manifest::{
    CanvasFile, CanvasManifest, artifact_path, file_in, forget_manifests, manifest_bytes,
};
use althar_web::canvases::pan::{Button, Hold, Mouse, MouseKind, Panning};
use althar_web::canvases::serve::{CANVAS_HEADERS, GROUND_PAGE, serve_canvas};
use althar_web::canvases::tokens::canvas_tokens;
use althar_web::canvases::views::{CanvasTarget, Navigation, canvas_navigation, load_address};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const CANVAS: &str = "cnv_c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";
const PROJECT: &str = "proj_b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";
const HOST: &str = "c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";

fn digest(bytes: impl AsRef<[u8]>) -> String {
    Sha256::digest(bytes.as_ref())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A store with a version's files and its manifest, as the runtime keeps them.
struct Store {
    _dir: tempfile::TempDir,
    root: PathBuf,
    manifest: String,
}

fn put(root: &Path, bytes: impl AsRef<[u8]>) -> String {
    let sha = digest(bytes.as_ref());
    std::fs::create_dir_all(root.join(&sha[..2])).unwrap();
    std::fs::write(artifact_path(root, &sha), bytes.as_ref()).unwrap();
    sha
}

fn store() -> Store {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let page = "<h1>Sign in</h1>";
    let css = "h1 { color: green }";
    let files = vec![
        CanvasFile::new(
            "index.html",
            &put(&root, page),
            page.len() as u64,
            "text/html; charset=utf-8",
        ),
        CanvasFile::new(
            "css/site.css",
            &put(&root, css),
            css.len() as u64,
            "text/css; charset=utf-8",
        ),
        CanvasFile::new(
            "docs/index.html",
            &put(&root, "<p>docs</p>"),
            11,
            "text/html; charset=utf-8",
        ),
    ];
    let manifest = put(
        &root,
        manifest_bytes(&CanvasManifest {
            entry: "index.html".into(),
            files,
        }),
    );
    Store {
        _dir: dir,
        root,
        manifest,
    }
}

fn get(root: &Path, opened: &dyn Fn(&str, u32) -> Option<String>, address: &str) -> (u16, String) {
    let answered = serve_canvas(root, opened, &|| ":root{}".into(), "GET", address);
    (
        answered.status,
        String::from_utf8_lossy(&answered.body).into_owned(),
    )
}

#[test]
fn are_served_at_the_address_of_a_version_the_window_opened_with_headers_althar_writes() {
    forget_manifests();
    let store = store();
    let manifest = store.manifest.clone();
    let opened =
        move |host: &str, version: u32| (host == HOST && version == 2).then(|| manifest.clone());
    let tokens = || ":root{}".to_string();
    let serve = |method: &str, path: &str| {
        serve_canvas(
            &store.root,
            &opened,
            &tokens,
            method,
            &canvas_address(CANVAS, 2, path),
        )
    };
    let entry = serve("GET", "");
    assert_eq!(entry.status, 200);
    assert_eq!(
        String::from_utf8(entry.body.clone()).unwrap(),
        "<h1>Sign in</h1>"
    );
    assert_eq!(
        entry.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    for (name, value) in CANVAS_HEADERS {
        assert_eq!(entry.header(name), Some(value));
    }
    assert_eq!(serve("GET", "css/site.css").body, b"h1 { color: green }");
    assert_eq!(serve("GET", "docs").body, b"<p>docs</p>");
    assert_eq!(serve("GET", ".althar/tokens.css").body, b":root{}");
    let head = serve("HEAD", "index.html");
    assert_eq!(head.status, 200);
    assert!(head.body.is_empty());
}

#[test]
fn are_nothing_for_a_version_no_window_opened_a_path_not_in_its_manifest_another_method_or_a_manifest_that_isn_t_its_digest()
 {
    forget_manifests();
    let store = store();
    let broken = put(&store.root, r#"{"entry":1}"#);
    let manifest = store.manifest.clone();
    let opened = move |_: &str, version: u32| match version {
        2 => Some(manifest.clone()),
        3 => Some(broken.clone()),
        _ => None,
    };
    let status = |version: u32, path: &str| {
        get(&store.root, &opened, &canvas_address(CANVAS, version, path)).0
    };
    assert_eq!(status(1, "index.html"), 404);
    assert_eq!(status(2, "secret.txt"), 404);
    assert_eq!(status(3, "index.html"), 404);
    assert_eq!(
        get(
            &store.root,
            &opened,
            &format!("althar-canvas://{HOST}/index.html")
        )
        .0,
        404
    );
    let post = serve_canvas(
        &store.root,
        &opened,
        &|| String::new(),
        "POST",
        &canvas_address(CANVAS, 2, "index.html"),
    );
    assert_eq!(post.status, 405);
    // A manifest file whose bytes aren't its digest is refused, as anything not as the runtime kept it.
    let forged = digest("forged");
    std::fs::create_dir_all(store.root.join(&forged[..2])).unwrap();
    std::fs::write(
        artifact_path(&store.root, &forged),
        manifest_bytes(&CanvasManifest {
            entry: "index.html".into(),
            files: vec![],
        }),
    )
    .unwrap();
    let forged_opened = move |_: &str, _: u32| Some(forged.clone());
    assert_eq!(
        get(
            &store.root,
            &forged_opened,
            &canvas_address(CANVAS, 2, "index.html")
        )
        .0,
        404
    );
}

#[test]
fn find_the_entry_for_a_version_s_root_a_folder_s_index_or_the_path_itself() {
    let manifest = CanvasManifest {
        entry: "a.html".into(),
        files: vec![
            CanvasFile::new("a.html", "a", 1, "t"),
            CanvasFile::new("x/index.html", "b", 1, "t"),
        ],
    };
    assert_eq!(
        file_in(&manifest, "").map(|f| f.path.as_str()),
        Some("a.html")
    );
    assert_eq!(
        file_in(&manifest, "x/").map(|f| f.path.as_str()),
        Some("x/index.html")
    );
    assert!(file_in(&manifest, "y").is_none());
}

#[test]
fn serve_althar_s_print_document_for_a_board_version_and_can_draw_just_one_board() {
    forget_manifests();
    let store = store();
    let board = json!({ "name": "First", "file": "index.html", "width": 1440, "height": 900 });
    let second = json!({ "name": "Second", "file": "index.html", "width": 390, "height": 844 });
    let words = json!({ "boards": [board, second] }).to_string();
    let manifest = put(
        &store.root,
        manifest_bytes(&CanvasManifest {
            entry: "canvas.json".into(),
            files: vec![
                CanvasFile::new(
                    "canvas.json",
                    &put(&store.root, &words),
                    words.len() as u64,
                    "application/json",
                ),
                CanvasFile::new(
                    "index.html",
                    &put(&store.root, "<p>board</p>"),
                    12,
                    "text/html",
                ),
            ],
        }),
    );
    let opened = move |_: &str, version: u32| (version == 2).then(|| manifest.clone());
    let print = canvas_address(CANVAS, 2, ".althar/print.html");
    let (status, both) = get(&store.root, &opened, &print);
    assert_eq!(status, 200);
    assert_eq!(both.matches("<iframe ").count(), 2);
    let (_, one) = get(&store.root, &opened, &format!("{print}?board=1"));
    assert!(one.contains("size: 390px 844px"));
    assert_eq!(
        get(&store.root, &opened, &format!("{print}?board=2")).0,
        404
    );
    assert_eq!(
        get(
            &store.root,
            &opened,
            &canvas_address(CANVAS, 1, ".althar/print.html")
        )
        .0,
        404
    );
}

#[test]
fn goes_on_within_its_own_version_out_to_the_browser_for_a_web_link_and_nowhere_else() {
    let target = CanvasTarget {
        project_id: PROJECT.into(),
        canvas_id: CANVAS.into(),
        version: 2,
        manifest: "f".repeat(64),
        boards: false,
    };
    assert_eq!(
        canvas_navigation(&canvas_address(CANVAS, 2, "b.html"), &target),
        Navigation::Go
    );
    assert_eq!(
        canvas_navigation(&canvas_address(CANVAS, 1, "b.html"), &target),
        Navigation::Refuse
    );
    let other = format!("cnv_{}", "d4".repeat(16));
    assert_eq!(
        canvas_navigation(&canvas_address(&other, 2, "b.html"), &target),
        Navigation::Refuse
    );
    assert_eq!(
        canvas_navigation("https://example.com/", &target),
        Navigation::Outside
    );
    assert_eq!(
        canvas_navigation("file:///etc/passwd", &target),
        Navigation::Refuse
    );
    assert_eq!(
        canvas_navigation("javascript:alert(1)", &target),
        Navigation::Refuse
    );
    assert_eq!(canvas_navigation("nonsense", &target), Navigation::Refuse);
}

#[test]
fn loads_althar_s_own_empty_page_at_its_version_with_no_script_of_its_own_and_reads_its_boards_from_canvas_json()
 {
    forget_manifests();
    let mut target = CanvasTarget {
        project_id: PROJECT.into(),
        canvas_id: CANVAS.into(),
        version: 3,
        manifest: "f".repeat(64),
        boards: false,
    };
    assert_eq!(load_address(&target), canvas_address(CANVAS, 3, ""));
    target.boards = true;
    assert_eq!(
        load_address(&target),
        canvas_address(CANVAS, 3, ".althar/boards.html")
    );
    assert_eq!(BOARDS_GROUND, ".althar/boards.html");
    assert_eq!(canvas_host(CANVAS), HOST);
    assert!(!GROUND_PAGE.contains("<script"));

    let store = store();
    let boards = json!({
        "pages": [{ "name": "Sign in", "boards": [{ "name": "Desktop", "file": "index.html", "width": 1440, "height": 900 }] }]
    })
    .to_string();
    let files = vec![
        CanvasFile::new(
            "canvas.json",
            &put(&store.root, &boards),
            boards.len() as u64,
            "application/json; charset=utf-8",
        ),
        CanvasFile::new(
            "index.html",
            &digest("<h1>Sign in</h1>"),
            16,
            "text/html; charset=utf-8",
        ),
    ];
    let manifest = put(
        &store.root,
        manifest_bytes(&CanvasManifest {
            entry: "canvas.json".into(),
            files,
        }),
    );
    let read = boards_at(&store.root, &manifest).unwrap();
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        json!({ "pages": [{ "name": "Sign in", "boards": [{ "name": "Desktop", "file": "index.html", "width": 1440, "height": 900 }] }] })
    );
    let opened = move |_: &str, _: u32| Some(manifest.clone());
    let (status, ground) = get(
        &store.root,
        &opened,
        &canvas_address(CANVAS, 3, ".althar/boards.html"),
    );
    assert_eq!(status, 200);
    assert_eq!(ground, GROUND_PAGE);
    // A version whose entry isn't canvas.json has no boards.
    assert!(boards_at(&store.root, &self::store().manifest).is_none());
}

#[test]
fn takes_from_the_window_only_a_change_pins_and_a_part_that_are_what_they_should_be() {
    assert_eq!(
        ground_change_of(&json!({ "page": -1, "step": 1, "tool": "hand", "zoom": 0.5 })),
        Some(GroundChange {
            page: Some(-1),
            step: Some(1),
            tool: Some(GroundTool::Hand),
            zoom: Some(GroundZoom::Scale(0.5)),
            ..GroundChange::default()
        })
    );
    assert_eq!(
        ground_change_of(
            &json!({ "view": "one", "board": { "page": 0, "board": 2 }, "zoom": "fit" })
        ),
        Some(GroundChange {
            view: Some(althar_web::canvases::boards::GroundView::One),
            board: Some(GroundAt { page: 0, board: 2 }),
            zoom: Some(GroundZoom::Fit),
            ..GroundChange::default()
        })
    );
    for bad in [
        Value::Null,
        json!({ "tool": "pen" }),
        json!({ "page": -2 }),
        json!({ "step": 2 }),
        json!({ "zoom": 0 }),
        json!({ "zoom": "max" }),
        json!({ "board": { "page": 1 } }),
    ] {
        assert_eq!(ground_change_of(&bad), None, "{bad}");
    }
    assert_eq!(
        ground_pins_of(&json!([{ "n": 2, "page": "A", "board": "B", "selector": "p" }])),
        Some(vec![GroundPin {
            n: 2,
            page: "A".into(),
            board: "B".into(),
            selector: "p".into(),
            answered: false,
            draft: false
        }])
    );
    for bad in [
        json!("x"),
        json!([{ "n": 1, "page": "", "board": "B", "selector": "p" }]),
        json!([{ "n": 1, "page": "A", "board": "B", "selector": "" }]),
    ] {
        assert_eq!(ground_pins_of(&bad), None, "{bad}");
    }
    assert_eq!(
        ground_part_of(&json!({ "page": "A", "board": "B", "selector": "p" })),
        Some(GroundPart {
            page: "A".into(),
            board: "B".into(),
            selector: "p".into()
        })
    );
    assert_eq!(ground_part_of(&json!({ "page": "A", "board": "B" })), None);
}

fn mouse(kind: MouseKind, button: Option<Button>, x: f64, y: f64) -> Mouse {
    Mouse {
        kind,
        button,
        x: 0.0,
        y: 0.0,
        global_x: Some(x),
        global_y: Some(y),
    }
}

#[test]
fn is_kept_from_its_pages_and_moves_the_ground_by_how_far_it_goes_on_the_screen() {
    use Button::*;
    use MouseKind::*;
    let mut pan = Panning::new();
    let said = |take, hold| althar_web::canvases::pan::MiddlePan { take, hold };
    assert_eq!(
        pan.event(&mouse(Move, None, 90.0, 90.0), 1.0),
        said(false, None)
    );
    assert_eq!(
        pan.event(&mouse(Down, Some(Middle), 100.0, 100.0), 1.0),
        said(true, Some(Some(Hold { x: 0.0, y: 0.0 })))
    );
    assert_eq!(
        pan.event(&mouse(Move, Some(Middle), 160.0, 40.0), 2.0),
        said(false, Some(Some(Hold { x: 30.0, y: -30.0 })))
    );
    assert_eq!(
        pan.event(&mouse(Down, Some(Left), 160.0, 40.0), 1.0),
        said(true, None)
    );
    assert_eq!(
        pan.event(&mouse(Up, Some(Middle), 160.0, 40.0), 1.0),
        said(true, Some(None))
    );
    assert_eq!(
        pan.event(&mouse(Down, Some(Left), 160.0, 40.0), 1.0),
        said(false, None)
    );
}

#[test]
fn is_let_go_by_a_move_with_it_no_longer_down() {
    use Button::*;
    use MouseKind::*;
    let mut pan = Panning::new();
    let said = |take, hold| althar_web::canvases::pan::MiddlePan { take, hold };
    pan.event(&mouse(Down, Some(Middle), 100.0, 100.0), 1.0);
    assert_eq!(
        pan.event(&mouse(Move, None, 120.0, 100.0), 1.0),
        said(false, Some(None))
    );
    assert_eq!(
        pan.event(&mouse(Move, Some(Middle), 140.0, 100.0), 1.0),
        said(false, None)
    );
}

#[test]
fn are_the_kit_s_light_set_with_its_dark_one_where_the_scheme_is_dark() {
    let tokens = canvas_tokens(
        ":root { --paper: #fff; }",
        ":root[data-theme='dark'] { --paper: #1c1a17; }",
    );
    assert!(tokens.contains(":root { --paper: #fff; }"));
    assert!(
        tokens.contains("@media (prefers-color-scheme: dark) {\n:root { --paper: #1c1a17; }\n}")
    );
}
