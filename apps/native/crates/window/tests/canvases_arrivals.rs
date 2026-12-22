//! What of a thread's canvases opens beside it as it arrives (the renderer's `features/canvases/arrivals.ts`).

use althar_contract::ThreadItem;
use althar_window::features::canvases::arrivals::Arrivals;
use althar_window::features::canvases::model::OpenCanvas;
use serde_json::json;

fn canvas(sequence: u32, id: &str, version: u32, action: &str, open: bool) -> ThreadItem {
    serde_json::from_value(json!({
        "agentId": "claude-code", "createdAt": "2026-12-22T10:00:00.000Z", "id": format!("i{sequence}"),
        "kind": "canvas", "sequence": sequence,
        "content": {
            "action": action, "canvasId": id, "canvasKind": "page", "name": id, "note": null, "open": open,
            "title": id, "version": version,
        },
    }))
    .expect("a canvas item")
}

fn open(id: &str, version: Option<u32>, follow: bool) -> Option<OpenCanvas> {
    Some(OpenCanvas {
        canvas_id: id.to_owned(),
        version,
        follow,
    })
}

#[test]
fn opens_the_newest_that_arrives_and_nothing_the_thread_had() {
    let mut arrivals = Arrivals::default();
    let mut items = vec![canvas(4, "limits", 1, "published", true)];
    assert_eq!(arrivals.heard(&items), None, "there when it was first read");
    assert_eq!(arrivals.heard(&items), None);
    items.push(canvas(5, "plan", 1, "published", true));
    items.push(canvas(6, "limits", 2, "published", true));
    assert_eq!(arrivals.heard(&items), open("limits", None, true));
    assert_eq!(arrivals.heard(&items), None, "once");
}

#[test]
fn one_opened_shows_at_the_version_named_and_one_that_asks_for_nothing_opens_nothing() {
    let mut arrivals = Arrivals::default();
    assert_eq!(arrivals.heard(&[]), None);
    let mut items = vec![canvas(1, "limits", 2, "opened", true)];
    assert_eq!(arrivals.heard(&items), open("limits", Some(2), false));
    items.push(canvas(2, "limits", 3, "published", false));
    assert_eq!(arrivals.heard(&items), None);
}

#[test]
fn earlier_ones_read_later_open_nothing_nor_what_came_while_the_person_was_away() {
    let mut arrivals = Arrivals::default();
    let mut items = vec![canvas(8, "limits", 1, "published", true)];
    arrivals.heard(&items);
    items.insert(0, canvas(2, "plan", 1, "published", true));
    assert_eq!(arrivals.heard(&items), None, "an earlier page");
    arrivals.left();
    items.push(canvas(9, "limits", 2, "published", true));
    assert_eq!(arrivals.heard(&items), None, "back");
    items.push(canvas(10, "limits", 3, "published", true));
    assert_eq!(arrivals.heard(&items), open("limits", None, true));
}
