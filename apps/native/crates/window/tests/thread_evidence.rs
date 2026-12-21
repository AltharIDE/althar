//! `tests/renderer/shared/thread/evidence.test.tsx`, ported where it checks what `pieceOf` gives.
//!
//! Not ported: the other twelve cases draw `TaskView` or read `outcomeOf`/`splitStory` (`shared/tasks/outcome`, the tasks
//! porter's, and the task screen's): keeping the whole collection in Outputs, what a lead last checked, a change as it is
//! now, #476 as built, what it is as its pull request does, under the lead's report, taking what the task built, ending
//! the thread with the report, a step under way, work that changed nothing in git, the first six of 76 pictures, and a
//! report on an earlier page.

use althar_contract::Evidence;
use althar_window::shared::thread::evidence::{EvidenceKind, Form, piece_of};
use serde_json::{Value, json};

const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn piece(over: Value) -> Evidence {
    let mut base = json!({ "kind": "note", "caption": "A note", "picture": null, "command": null, "exit": null, "text": null, "dropped": 0 });
    for (key, value) in over.as_object().unwrap() {
        base[key] = value.clone();
    }
    serde_json::from_value(base).unwrap()
}

fn picture() -> Value {
    json!({ "digest": DIGEST, "mediaType": "image/png", "bytes": 2048, "width": 1440, "height": 900, "name": "evidence.png", "unkept": null })
}

fn shot() -> Evidence {
    piece(
        json!({ "kind": "screenshot", "caption": "The Evidence section under the step", "picture": picture() }),
    )
}

fn run() -> Evidence {
    piece(
        json!({ "kind": "test_run", "caption": "The kit’s tests", "command": "bun run test", "exit": 0, "text": "Tests  4 passed (4)\n", "dropped": 3 }),
    )
}

#[test]
fn evidence_as_the_window_draws_it_says_each_kind_of_piece_as_the_kit_names_it() {
    let kinds: Vec<EvidenceKind> = [
        "screenshot",
        "recording",
        "command",
        "test_run",
        "response",
        "log",
        "note",
    ]
    .iter()
    .map(|kind| {
        let over = if *kind == "note" {
            json!({ "kind": kind })
        } else {
            json!({ "kind": kind, "text": "printed" })
        };
        piece_of(&piece(over), kind).kind
    })
    .collect();
    assert_eq!(
        kinds,
        [
            EvidenceKind::Screenshot,
            EvidenceKind::Recording,
            EvidenceKind::Command,
            EvidenceKind::TestRun,
            EvidenceKind::Response,
            EvidenceKind::Log,
            EvidenceKind::Note,
        ]
    );
}

#[test]
fn evidence_as_the_window_draws_it_draws_a_screenshot_by_its_digest_a_run_by_what_it_printed_and_a_note_as_said()
 {
    let drawn = piece_of(&shot(), "s");
    assert_eq!(
        (drawn.id.as_str(), drawn.kind, drawn.caption.as_str()),
        (
            "s",
            EvidenceKind::Screenshot,
            "The Evidence section under the step"
        )
    );
    let Form::Picture { shot } = drawn.form else {
        panic!("a picture")
    };
    assert_eq!(shot.name, "evidence.png");
    assert_eq!(shot.alt, "The Evidence section under the step");
    assert!(!shot.animated);
    assert_eq!(
        shot.shot.src,
        Some(format!("althar-picture://shot/{DIGEST}"))
    );
    assert_eq!(
        shot.shot.thumb,
        Some(format!("althar-picture://shot/{DIGEST}?w=1120"))
    );
    assert_eq!(shot.shot.meta.as_deref(), Some("1440 × 900 · 2 KB"));
    assert_eq!(
        (shot.shot.width, shot.shot.height, shot.shot.status),
        (Some(1440.0), Some(900.0), None)
    );

    let drawn = piece_of(&run(), "r");
    assert_eq!(
        (drawn.id.as_str(), drawn.kind, drawn.caption.as_str()),
        ("r", EvidenceKind::TestRun, "The kit’s tests")
    );
    assert_eq!(
        drawn.form,
        Form::Output {
            lines: vec!["Tests  4 passed (4)".into()],
            earlier: None,
            omitted: Some(3.0),
            command: Some("bun run test".into()),
            exit: Some(0.0),
        }
    );
    // A response has no command, and still opens to what it said; a note is said as it is.
    let response = piece_of(
        &piece(json!({ "kind": "response", "caption": "422", "text": "{}" })),
        "x",
    );
    assert!(matches!(&response.form, Form::Output { lines, .. } if lines == &["{}"]));
    let note = piece_of(
        &piece(json!({ "caption": "A typo", "text": "Nothing to show." })),
        "n",
    );
    assert_eq!(
        (note.id.as_str(), note.kind, note.caption.as_str()),
        ("n", EvidenceKind::Note, "A typo")
    );
    assert_eq!(
        note.form,
        Form::Note {
            text: Some("Nothing to show.".into())
        }
    );
    // One Althar couldn't keep says why.
    let mut big = picture();
    big["digest"] = Value::Null;
    big["unkept"] = json!("too_large");
    let big = piece_of(
        &piece(json!({ "kind": "screenshot", "caption": "Big", "picture": big })),
        "b",
    );
    let Form::Picture { shot } = big.form else {
        panic!("a picture")
    };
    assert_eq!(
        shot.shot.status,
        Some(althar_window::shared::items::handed::ShotStatus::Failed)
    );
    assert_eq!(
        shot.shot.meta.as_deref(),
        Some("Not kept: larger than 20 MB")
    );
}
