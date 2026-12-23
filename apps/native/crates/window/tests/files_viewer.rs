//! A file opened in the window's viewer, wherever the thread has one: handed back by a turn, sent with a message, changed
//! by the task, or named in what its lead says (`shared/files/viewer.test.tsx`). The logic of it is here: which files
//! the window shows, where its viewer reads one from, and the app each kind has. What the thread's cards, the diff and
//! the panel draw of them is their views' to show once those are ported.

mod support;

use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_contract::{CanvasKind, ErrorCode, ErrorCodeNotFound, FileSide};
use althar_window::shared::files::address::{FileAsked, file_url};
use althar_window::shared::files::own_app::{OwnApp, viewed_in};
use althar_window::shared::files::shown::{
    ArtifactKind, artifact_kind, has_own_app, shows_file, shows_file_on, viewed_canvas, viewed_file,
};
use althar_window::shared::words::Platform;
use serde_json::json;

use support::{ThroughCalls, opened};

#[test]
fn are_those_the_viewer_does_a_phones_photo_only_where_the_system_can_draw_it() {
    assert!(shows_file("report.pdf"));
    assert!(!shows_file("build.zip"));
    assert!(shows_file_on("photo.heic", Platform::Mac));
    let photo = viewed_file(FileAsked {
        thread_id: "th1".into(),
        path: "a/photo.heic".into(),
        ..Default::default()
    });
    assert_eq!(photo.name, "photo.heic");
    assert_eq!(
        photo.url,
        file_url(&FileAsked {
            thread_id: "th1".into(),
            path: "a/photo.heic".into(),
            jpeg: true,
            ..Default::default()
        })
    );
    assert_eq!(photo.url, "althar-file://thread/th1/a%2Fphoto.heic?as=jpeg");
    assert!(!shows_file_on("photo.heic", Platform::Linux));
    assert!(shows_file_on("photo.png", Platform::Linux));
}

#[test]
fn tells_an_artifact_that_is_a_file_from_one_that_is_a_picture() {
    assert_eq!(
        artifact_kind(CanvasKind::Picture, Some("plan.pdf")),
        ArtifactKind::File
    );
    assert_eq!(
        artifact_kind(CanvasKind::Picture, Some("plan.png")),
        ArtifactKind::Canvas(CanvasKind::Picture)
    );
    assert_eq!(
        artifact_kind(CanvasKind::Picture, None),
        ArtifactKind::Canvas(CanvasKind::Picture)
    );
    assert_eq!(
        artifact_kind(CanvasKind::Markdown, Some("plan.md")),
        ArtifactKind::Canvas(CanvasKind::Markdown)
    );
    assert_eq!(viewed_canvas("cnv_1", 2, "q3/plan.pdf").name, "plan.pdf");
    assert_eq!(
        viewed_canvas("cnv_1", 2, "q3/plan.heic").url,
        "althar-file://canvas/cnv_1/2/q3%2Fplan.heic?as=jpeg"
    );
}

#[test]
fn keeps_a_plain_card_for_a_kind_the_window_doesnt_show() {
    assert!(!shows_file("/w/kestrel/build.zip"));
}

#[test]
fn opens_a_drawing_in_the_editor_as_a_browser_is_the_app_it_has() {
    assert!(shows_file("/w/kestrel/art/logo.svg"));
    assert!(!has_own_app("/w/kestrel/art/logo.svg"));
    assert!(has_own_app("/w/kestrel/art/logo.avif"));
}

#[test]
fn opens_beside_the_thread_by_althars_copy_of_it_which_no_app_opens() {
    let sent = viewed_file(FileAsked {
        thread_id: "th1".into(),
        path: "file_0123".into(),
        name: Some("sketch.png".into()),
        side: Some(FileSide::Sent),
        ..Default::default()
    });
    assert_eq!(sent.name, "sketch.png");
    assert!(
        sent.url.contains("side=sent") && sent.url.contains("name=sketch.png"),
        "{}",
        sent.url
    );
}

#[test]
fn opens_from_a_worker_too_with_no_app_here_to_open_it_in() {
    let opened = opened();
    let app = OwnApp::new(opened.workspace.clone(), Some("th1"), true, &opened.scope).map(Rc::new);
    assert!(app.is_none());
    assert!(viewed_in(app.as_ref(), "/w/kestrel/art/logo.avif").is_none());
}

#[test]
fn opens_beside_the_thread_as_what_it_is_from_its_card_and_in_its_own_app() {
    let opened = opened();
    opened
        .calls
        .answer_with::<althar_contract::calls::OpenCode>(true);
    let app = OwnApp::new(opened.workspace.clone(), Some("th1"), false, &opened.scope).unwrap();
    app.open("/w/kestrel/art/logo.avif");
    opened.runtime.run();
    let made = opened.calls.made_of("OpenCode");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["threadId"], json!("th1"));
    assert_eq!(made[0]["editor"], json!("app"));
    assert_eq!(made[0]["path"], json!("/w/kestrel/art/logo.avif"));
}

#[test]
fn says_where_its_own_app_didnt_open_until_it_is_asked_for_again() {
    let opened = opened();
    let path = "/w/kestrel/art/logo.avif";
    opened
        .calls
        .answer_with::<althar_contract::calls::OpenCode>(false);
    let app = OwnApp::new(opened.workspace.clone(), Some("th1"), false, &opened.scope).map(Rc::new);
    let app = app.unwrap();
    // As its viewer asks, where it can't show it.
    (viewed_in(Some(&app), path).unwrap().opens)();
    opened.runtime.run();
    assert!(app.unopened(path), "No app on this computer opened it.");
    assert_eq!(
        viewed_in(Some(&app), path).map(|viewed| viewed.unopened),
        Some(true)
    );
    opened
        .calls
        .answer_with::<althar_contract::calls::OpenCode>(true);
    app.open(path);
    assert!(
        !app.unopened(path),
        "asked again, it says nothing until answered"
    );
    opened.runtime.run();
    assert!(!app.unopened(path));
    // And once more it didn't, in the panel too.
    opened
        .calls
        .answer_with::<althar_contract::calls::OpenCode>(false);
    app.open(path);
    opened.runtime.run();
    assert_eq!(
        viewed_in(Some(&app), path).map(|viewed| viewed.unopened),
        Some(true)
    );
}

#[test]
fn is_none_in_a_window_on_another_computers_workspace_nor_without_a_thread_and_one_that_wont_open_throws_nothing()
 {
    let opened = opened();
    assert!(OwnApp::new(opened.workspace.clone(), None, false, &opened.scope).is_none());
    let app = OwnApp::new(opened.workspace.clone(), Some("th1"), false, &opened.scope).unwrap();
    assert!(!app.opens("logo.svg"));
    // An open that fails (a call the workspace doesn't answer).
    opened.calls.refuse(
        "OpenCode",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    app.open("a.pdf");
    opened.runtime.run();
    assert!(app.unopened("a.pdf"));
    assert!(!app.unopened("b.pdf"));
    // A window on another computer's workspace has none.
    let there = Rc::new(Workspace::new(
        "wsp_elsewhere",
        opened.runtime.at_once(althar_store::sync::Driver::open(
            althar_store::testing::FakeWorkspace::new(),
            opened.runtime.runtime(),
            Default::default(),
        )),
        ThroughCalls(opened.calls.clone()),
        opened.calls.calls(),
        opened.runtime.runtime(),
    ));
    assert_ne!(there.id, HERE);
    assert!(OwnApp::new(there, Some("th1"), false, &opened.scope).is_none());
}
