//! A canvas beside a conversation, its view model (the renderer's `canvasHost.test.tsx`, its cases of which version
//! shows, what is read of it, its comments and its pins; how it is drawn is the view's).
mod support;

use althar_client::Failed;
use althar_contract::{ApiError, CanvasDetail, ErrorCode, ErrorCodeNotFound};
use althar_window::features::canvases::draft_versions::DraftVersions;
use althar_window::features::canvases::model::{
    BoardPart, BoardsKey, CanvasModel, Drawn, OpenCanvas, comments_shown, keep_shown, number_of,
    pins_of, shown_before, shown_version,
};
use althar_window::shared::composer::comments::{CanvasSpot, CommentOn, GatheredComment};
use althar_window::shared::composer::picked::{Picked, Rect};
use althar_window::shared::conversation::Composing;
use althar_window::state::Saved;
use serde_json::{Value, json};
use support::{Opened, opened};

const CANVAS: &str = "cnv_0123456789abcdef0123456789abcdef";
const DOCUMENT: &str = "# Sign in\n\nThe button says Continue.\n";

fn version(number: u32, kind: &str, entry: &str) -> Value {
    json!({
        "number": number, "base": if number == 1 { Value::Null } else { json!(number - 1) }, "title": "Sign-in flow",
        "kind": kind, "entry": entry, "manifest": number.to_string().repeat(64), "entrySha256": "e".repeat(64),
        "note": null, "files": 1, "bytes": 120,
        "by": { "role": "lead", "taskId": "task_1", "taskTitle": "Redesign sign-in" }, "at": "2026-09-29T12:00:00.000Z",
    })
}

fn detail(versions: &[Value], comments: Value, seen: Option<u32>) -> Value {
    json!({
        "summary": {
            "id": CANVAS, "projectId": "proj_1", "name": "sign-in-flow", "group": null,
            "latest": versions.last().cloned().unwrap_or_else(|| version(1, "markdown", "README.md")),
            "versions": versions.len(), "openComments": 0, "archived": false, "seen": seen,
        },
        "versions": versions,
        "comments": comments,
    })
}

fn documents(count: u32) -> Vec<Value> {
    (1..=count)
        .map(|number| version(number, "markdown", "README.md"))
        .collect()
}

fn decoded(detail: Value) -> CanvasDetail {
    serde_json::from_value(detail).expect("a canvas")
}

fn at(version: Option<u32>, follow: bool) -> OpenCanvas {
    OpenCanvas {
        canvas_id: CANVAS.into(),
        version,
        follow,
    }
}

fn mount(opened: &Opened, held: Value, open: OpenCanvas) -> CanvasModel {
    opened.calls.answer("GetCanvas", move |_| Ok(held.clone()));
    opened.calls.answer("ReadCanvasText", |asked| {
        let text = format!("{DOCUMENT}{}", asked["version"]);
        Ok(json!({ "path": "README.md", "text": text, "bytes": text.len() }))
    });
    opened.calls.accept("SeeCanvas");
    let mut model = CanvasModel::new(opened.workspace.clone(), open, &opened.scope);
    opened.runtime.run();
    model.refresh();
    opened.runtime.run();
    model
}

#[test]
fn the_version_shown_is_the_latest_where_it_follows_or_names_none_and_the_one_named_otherwise() {
    let held = decoded(detail(&documents(3), json!([]), None));
    let shown = |open| shown_version(&held, &open).map(number_of);
    assert_eq!(shown(at(None, false)), Some(3));
    assert_eq!(shown(at(Some(1), true)), Some(3));
    assert_eq!(shown(at(Some(2), false)), Some(2));
    assert_eq!(shown(at(Some(9), false)), Some(3), "one it no longer has");
    let none = decoded(detail(&[], json!([]), None));
    assert_eq!(shown_version(&none, &at(Some(1), false)), None);
}

#[test]
fn an_older_version_stays_steps_and_says_a_newer_one_is_out() {
    let opened = opened();
    let mut model = mount(
        &opened,
        detail(&documents(3), json!([]), None),
        at(Some(2), false),
    );
    assert_eq!(model.drawn(), Some(Drawn::Markdown(format!("{DOCUMENT}2"))));
    assert_eq!((model.latest(), model.newer()), (3, Some(3)));
    model.step(1);
    assert!(model.loading(), "the next one's words are on their way");
    opened.runtime.run();
    assert_eq!(model.drawn(), Some(Drawn::Markdown(format!("{DOCUMENT}3"))));
    assert_eq!(model.newer(), None);
    model.step(1);
    assert_eq!(number_of(&model.version().unwrap()), 3, "no further");
    model.show(1);
    model.step(-1);
    assert_eq!(number_of(&model.version().unwrap()), 1);
}

#[test]
fn only_what_is_drawn_from_its_words_reads_them() {
    for (kind, entry, drawn, reads) in [
        ("html", "index.html", Drawn::Page, 0),
        ("picture", "shot.png", Drawn::Picture, 0),
        ("picture", "report.pdf", Drawn::File, 0),
        (
            "mermaid",
            "flow.mmd",
            Drawn::Markdown(format!("```mermaid\n{DOCUMENT}1\n```")),
            1,
        ),
        ("svg", "a.svg", Drawn::Svg(format!("{DOCUMENT}1")), 1),
        (
            "boards",
            "canvas.json",
            Drawn::Boards(format!("{DOCUMENT}1")),
            1,
        ),
    ] {
        let opened = opened();
        let held = detail(&[version(1, kind, entry)], json!([]), None);
        let model = mount(&opened, held, at(None, true));
        assert_eq!(model.drawn(), Some(drawn), "{kind}");
        assert_eq!(
            opened.calls.made_of("ReadCanvasText").len(),
            reads,
            "{kind}"
        );
    }
}

#[test]
fn why_it_cant_be_read_is_said_of_the_canvas_or_of_its_words() {
    let opened = opened();
    let refused = || ErrorCode::NotFound(ErrorCodeNotFound::default());
    opened.calls.refuse("GetCanvas", refused());
    let mut model = CanvasModel::new(opened.workspace.clone(), at(None, true), &opened.scope);
    assert!(model.loading());
    opened.runtime.run();
    model.refresh();
    assert!(model.failed().is_some() && !model.loading());
    assert_eq!(opened.calls.made_of("ReadCanvasText").len(), 0);
}

#[test]
fn what_is_looked_at_is_seen_once_and_not_again_where_it_was() {
    let opened = opened();
    let model = mount(
        &opened,
        detail(&documents(2), json!([]), Some(1)),
        at(None, true),
    );
    model.see();
    assert_eq!(
        model.summary().unwrap().seen.map(|seen| seen.get()),
        Some(2.0),
        "at once"
    );
    model.see();
    opened.runtime.run();
    let told = opened.calls.made_of("SeeCanvas");
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["version"], 2);

    let seen = support::opened();
    let model = mount(
        &seen,
        detail(&documents(2), json!([]), Some(2)),
        at(None, true),
    );
    model.see();
    seen.runtime.run();
    assert_eq!(seen.calls.made_of("SeeCanvas").len(), 0);
}

fn on_part(id: &str, board: &str, resolved: Value) -> Value {
    json!({
        "id": id, "version": 1, "body": "Say why", "at": "2026-09-29T12:00:00.000Z", "resolved": resolved,
        "anchor": { "kind": "element", "selector": "#go", "label": "button", "text": "Go", "page": "Page 1", "board": board },
    })
}

#[test]
fn comments_list_the_open_ones_first_and_those_on_boards_are_pins_the_drafts_after() {
    let answered = json!({ "at": "2026-09-30T12:00:00.000Z", "byVersion": 2, "note": "Done" });
    let whole = json!({ "id": "c2", "version": 1, "body": "Good", "at": "2026-09-29T12:00:00.000Z", "resolved": null,
        "anchor": { "kind": "whole" } });
    let held = decoded(detail(
        &documents(1),
        json!([
            on_part("c1", "Start", answered),
            whole,
            on_part("c3", "Done", Value::Null)
        ]),
        None,
    ));
    let sent = comments_shown(&held);
    let ids: Vec<&str> = sent.iter().map(|one| &*one.id).collect();
    assert_eq!(ids, ["c2", "c3", "c1"]);
    assert_eq!(sent[2].answer.as_deref(), Some("Done"));

    let draft = |id: &str, canvas: &str| {
        GatheredComment::new(
            id,
            "Bigger",
            CommentOn::Canvas(CanvasSpot {
                canvas_id: canvas.into(),
                name: "sign-in-flow".into(),
                title: "Sign-in flow".into(),
                version: 1.0,
                anchor: sent[1].anchor.clone(),
                picked: None,
            }),
        )
    };
    let (pins, numbers) = pins_of(
        &sent,
        &[draft("d1", CANVAS), draft("d2", "cnv_other")],
        CANVAS,
    );
    let said: Vec<(u32, &str, bool, bool)> = (pins.iter())
        .map(|pin| (pin.n, &*pin.part.board, pin.answered, pin.draft))
        .collect();
    assert_eq!(
        said,
        [
            (1, "Done", false, false),
            (2, "Start", true, false),
            (3, "Done", false, true)
        ]
    );
    assert_eq!(numbers.get("d1"), Some(&3));
    assert_eq!(numbers.get("c2"), None, "on the whole of it, no pin");
    assert_eq!(
        pins[0].part,
        BoardPart {
            page: "Page 1".into(),
            board: "Done".into(),
            selector: "#go".into()
        }
    );
}

#[test]
fn a_comment_on_all_of_it_is_on_the_version_shown() {
    let opened = opened();
    let model = mount(
        &opened,
        detail(&documents(2), json!([]), None),
        at(Some(1), false),
    );
    let comment = model.whole_comment("Shorter").expect("a comment");
    let CommentOn::Canvas(spot) = &comment.on else {
        panic!("on the canvas");
    };
    assert_eq!((&*spot.canvas_id, spot.version), (CANVAS, 1.0));
    assert_eq!(comment.note, "Shorter");
}

#[test]
fn a_comment_on_a_part_stays_on_the_version_it_was_pointed_at_on() {
    let opened = opened();
    let held = detail(
        &[
            version(1, "boards", "canvas.json"),
            version(2, "boards", "canvas.json"),
        ],
        json!([]),
        None,
    );
    let model = mount(&opened, held, at(None, true));
    let picked = Picked {
        selector: "#go".into(),
        label: "button".into(),
        text: "Go".into(),
        rect: Rect {
            x: 100.,
            y: 100.,
            width: 200.,
            height: 100.,
        },
        font: "Inter 13px".into(),
        colour: "rgb(0, 0, 0)".into(),
        background: "rgb(255, 0, 0)".into(),
        page: (400., 300.),
    };
    let part = BoardPart {
        page: "Main".into(),
        board: "Start".into(),
        selector: "#go".into(),
    };
    assert_eq!(model.title_of(1).as_deref(), Some("Sign-in flow"));
    assert_eq!(model.title_of(9), None);
    // Pointed at on the first, while the second shows.
    let on = model.part_comment(&part, &picked, &(1, "Sign-in flow".into()));
    let Some(CommentOn::Canvas(spot)) = on else {
        panic!("a comment on the canvas: {on:?}");
    };
    assert_eq!((spot.version, spot.canvas_id.as_str()), (1., CANVAS));
    assert_eq!(spot.picked.as_ref(), Some(&picked));
    let comment = GatheredComment::new("c1", "Say Continue", CommentOn::Canvas(spot));
    let (pins, numbers) = pins_of(&[], &[comment], CANVAS);
    assert_eq!(numbers.get("c1"), Some(&1));
    assert_eq!((pins[0].part.clone(), pins[0].draft), (part, true));
}

#[test]
fn a_draft_comment_whose_version_or_canvas_is_gone_is_marked_as_on_an_earlier_one() {
    let opened = opened();
    opened.calls.answer("GetCanvas", |asked| {
        if asked["canvasId"] == CANVAS {
            Ok(detail(&documents(2), json!([]), None))
        } else {
            let gone = ErrorCode::NotFound(ErrorCodeNotFound::default());
            Err(Failed::of(ApiError::coded(gone, "Refused.")))
        }
    });
    let comments = Composing::of(&Saved::in_memory(), &opened.scope).comments;
    for (id, canvas_id, version) in [
        ("here", CANVAS, 2.),
        ("older", CANVAS, 7.),
        ("lost", "cnv_gone", 1.),
    ] {
        comments.gather(
            "draft",
            GatheredComment::new(
                id,
                "Say what happens.",
                CommentOn::Canvas(CanvasSpot {
                    canvas_id: canvas_id.into(),
                    name: "sign-in-flow".into(),
                    title: "Sign-in flow".into(),
                    version,
                    anchor: althar_contract::CanvasAnchor::Whole(Default::default()),
                    picked: None,
                }),
            ),
        );
    }
    let mut versions =
        DraftVersions::new(opened.workspace.clone(), &comments, "draft", &opened.scope);
    versions.check();
    opened.runtime.run();
    versions.check();
    let marked: Vec<(String, bool)> = (comments.comments_of("draft").into_iter())
        .map(|one| (one.id, one.earlier))
        .collect();
    assert_eq!(
        marked,
        [
            ("here".to_owned(), false),
            ("older".to_owned(), true),
            ("lost".to_owned(), true)
        ]
    );
}

#[test]
fn a_canvas_of_boards_is_shown_again_as_it_last_was_but_for_its_zoom() {
    assert!(shown_before("cnv_boards").is_empty());
    keep_shown(
        "cnv_boards",
        &json!({ "view": "one", "page": 1, "board": { "page": 1, "board": 2 }, "zoom": 0.4, "tool": "hand" }),
    );
    assert_eq!(
        Value::Object(shown_before("cnv_boards")),
        json!({ "view": "one", "page": 1, "board": { "page": 1, "board": 2 }, "tool": "hand" })
    );
    assert!(shown_before("cnv_other").is_empty());
}

#[test]
fn the_keys_of_boards_are_their_tools_and_their_zoom_as_their_ground_takes_them() {
    let asked = |key, shift| BoardsKey::of(key, shift);
    assert_eq!(asked("v", false), Some(BoardsKey::Point));
    assert_eq!(asked("H", true), Some(BoardsKey::Hand));
    assert_eq!(asked("u", false), Some(BoardsKey::Use));
    assert_eq!(asked("!", false), Some(BoardsKey::Fit));
    assert_eq!(asked("1", true), Some(BoardsKey::Fit));
    assert_eq!(asked(")", false), Some(BoardsKey::Actual));
    assert_eq!(asked("0", true), Some(BoardsKey::Actual));
    assert_eq!(asked("=", false), Some(BoardsKey::In));
    assert_eq!(asked("+", true), Some(BoardsKey::In));
    assert_eq!(asked("-", false), Some(BoardsKey::Out));
    assert_eq!(asked("_", true), Some(BoardsKey::Out));
    assert_eq!((asked("1", false), asked("[", false)), (None, None));
}
