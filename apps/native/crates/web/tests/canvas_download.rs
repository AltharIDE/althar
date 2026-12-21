//! Ports the pure parts of `apps/desktop/tests/main/canvases/canvasDownload.test.ts`: the names a download writes,
//! the print document of boards, and what one board downloads as.
//!
//! Skipped: nothing. `reserveFolder` is called with `std::fs`, blocking, instead of promises.

use althar_web::canvases::board_download::{
    BOARD_SCALES, BoardFormat, board_file_name, board_formats, draws_at, pixels_of, sized,
};
use althar_web::canvases::boards::{CanvasBoards, ground_download_of, read_boards};
use althar_web::canvases::download_files::{
    CanvasRef, board_outputs, board_print, reserve_folder, safe_name, safe_stored_path,
};
use serde_json::{Value, json};

fn target() -> CanvasRef {
    CanvasRef {
        canvas_id: format!("cnv_{}", "ab".repeat(16)),
        version: 3,
    }
}

#[test]
fn makes_labels_safe_on_every_os_and_keeps_portable_source_paths_as_they_are() {
    assert_eq!(safe_name("  Week / Night:  "), "Week _ Night_");
    assert_eq!(safe_name("..."), "Untitled");
    assert_eq!(safe_name("NuL.txt"), "_NuL.txt");
    assert_eq!(safe_name("COM¹"), "_COM¹");
    assert!(safe_stored_path("assets/last look.png"));
    for path in [
        "",
        "/",
        "../secret",
        "x/../secret",
        "x/./secret",
        "/tmp/secret",
        "x//secret",
        "x/",
        "C:secret",
        "x/NUL.txt",
        "x/name.",
        "x/name ",
        "x/file:stream",
        "x\\y",
        "\\server\\share",
    ] {
        assert!(!safe_stored_path(path), "{path}");
    }
}

#[test]
fn reserves_a_new_folder_even_when_two_downloads_ask_for_the_same_name() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("login")).unwrap();
    std::fs::write(root.path().join("login-2"), "").unwrap();
    let mut paths = vec![
        reserve_folder(root.path(), "login").unwrap(),
        reserve_folder(root.path(), "login").unwrap(),
    ];
    paths.sort();
    assert_eq!(
        paths,
        vec![root.path().join("login-3"), root.path().join("login-4")]
    );
}

fn boards() -> CanvasBoards {
    read_boards(
        &json!({
            "pages": [
                { "name": "Desk/top", "boards": [
                    { "name": "Mockup?", "file": "dark & light.html", "width": 1440, "height": 900 },
                    { "name": "mockup*", "file": "poster.svg", "width": 420, "height": 640 },
                ] },
                { "name": "desk:top", "boards": [{ "name": "COM1", "file": "narrow.html", "width": 390, "height": 844 }] },
            ]
        })
        .to_string(),
        &|_| true,
    )
    .unwrap()
}

#[test]
fn plans_a_png_per_board_with_distinct_page_and_board_names() {
    let outputs = board_outputs(&boards());
    let planned: Vec<(&str, &str, &str)> = outputs
        .iter()
        .map(|o| (o.page.as_str(), o.name.as_str(), o.board.file.as_str()))
        .collect();
    assert_eq!(
        planned,
        vec![
            ("Desk_top", "Mockup_.png", "dark & light.html"),
            ("Desk_top", "mockup_-2.png", "poster.svg"),
            ("desk_top-2", "_COM1.png", "narrow.html"),
        ]
    );
}

#[test]
fn puts_each_board_on_a_named_page_at_its_own_size_and_can_draw_just_one_board() {
    let all = boards();
    let html = board_print(&target(), &all, None).unwrap();
    assert!(html.contains("@page board0 { size: 1440px 900px; margin: 0; }"));
    assert!(html.contains("@page board1 { size: 420px 640px; margin: 0; }"));
    assert!(html.contains("@page board2 { size: 390px 844px; margin: 0; }"));
    assert_eq!(html.matches("<section ").count(), 3);
    assert!(html.contains("break-before: page"));
    assert!(html.contains("/v3/dark%20%26%20light.html"));
    assert!(html.contains("<img "));
    assert_eq!(
        board_print(&target(), &all, Some(1))
            .unwrap()
            .matches("<section ")
            .count(),
        1
    );
    assert_eq!(board_print(&target(), &all, Some(3)), None);
}

#[test]
fn offers_png_jpg_and_pdf_and_an_svg_board_as_its_own_file_too() {
    use BoardFormat::*;
    assert_eq!(board_formats("directions/phone.html"), [Png, Jpg, Pdf]);
    assert_eq!(board_formats("receipt/stamp.png"), [Png, Jpg, Pdf]);
    assert_eq!(board_formats("marks/Mark.SVG"), [Png, Jpg, Pdf, Svg]);
    assert!(sized(Png) && sized(Jpg));
    assert!(!(sized(Pdf) || sized(Svg)));
}

#[test]
fn draws_at_exactly_the_pixels_of_each_scale_as_far_as_the_drawing_window_holds() {
    let (w, h) = (440.0, 956.0);
    let pixels: Vec<(f64, f64)> = BOARD_SCALES
        .iter()
        .map(|s| pixels_of(w, h, *s as f64))
        .collect();
    assert_eq!(
        pixels,
        vec![(440.0, 956.0), (880.0, 1912.0), (1320.0, 2868.0)]
    );
    assert!(BOARD_SCALES.iter().all(|s| draws_at(w, h, *s as f64)));
    assert!(draws_at(6000.0, 4000.0, 2.0));
    assert!(!draws_at(6000.0, 4000.0, 3.0));
    assert!(!draws_at(1440.0, 9000.0, 2.0));
}

#[test]
fn names_the_file_by_the_board_with_its_scale_where_it_is_drawn_larger() {
    use BoardFormat::*;
    assert_eq!(board_file_name("Home", Png, 1), "Home");
    assert_eq!(board_file_name("Home", Png, 3), "Home@3x");
    assert_eq!(board_file_name("Home", Jpg, 2), "Home@2x");
    assert_eq!(board_file_name("Home", Pdf, 1), "Home");
}

#[test]
fn takes_from_the_ground_only_a_board_a_format_and_a_scale_it_offers() {
    let got =
        ground_download_of(&json!({ "page": 1, "board": 0, "format": "jpg", "scale": 3 })).unwrap();
    assert_eq!(
        serde_json::to_value(got).unwrap(),
        json!({ "page": 1, "board": 0, "format": "jpg", "scale": 3 })
    );
    for asked in [
        Value::Null,
        json!({ "page": 0, "board": 0, "format": "gif", "scale": 1 }),
        json!({ "page": 0, "board": 0, "format": "png", "scale": 4 }),
        json!({ "page": 0, "board": 0, "format": "png", "scale": 1.5 }),
        json!({ "page": -1, "board": 0, "format": "png", "scale": 1 }),
        json!({ "page": 0, "board": "0", "format": "png", "scale": 1 }),
    ] {
        assert!(ground_download_of(&asked).is_none(), "{asked}");
    }
}
