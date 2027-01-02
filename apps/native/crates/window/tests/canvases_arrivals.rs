//! A canvas its agent opens beside the conversation, as it arrives (`arrivals.ts`).

use althar_contract::ThreadItem;
use althar_window::features::canvases::arrivals::Arrivals;
use althar_window::features::canvases::model::OpenCanvas;
use serde_json::{Value, json};

fn item(id: &str, kind: &str, content: Value) -> ThreadItem {
    serde_json::from_value(json!({
        "id": id, "threadId": "thr_1", "turnId": null, "kind": kind, "content": content,
        "createdAt": "2026-09-29T12:00:00.000Z", "sequence": 1,
    }))
    .unwrap_or_else(|why| panic!("{id}: {why}"))
}

fn canvas(id: &str, action: &str, version: u32, open: bool) -> ThreadItem {
    let content = json!({
        "canvasId": format!("cnv_{id}"), "name": id, "title": id, "canvasKind": "html", "action": action,
        "version": version, "note": null, "open": open,
    });
    item(id, "canvas", content)
}

fn opened(id: &str, version: Option<u32>) -> Option<OpenCanvas> {
    Some(OpenCanvas {
        canvas_id: format!("cnv_{id}"),
        version,
        follow: version.is_none(),
    })
}

#[test]
fn opens_the_newest_that_arrives_and_nothing_the_thread_held() {
    let mut arrivals = Arrivals::default();
    let mut items = vec![canvas("a", "published", 1, true)];
    assert_eq!(arrivals.heard(&items), None);
    items.push(canvas("b", "published", 1, true));
    items.push(canvas("c", "opened", 3, true));
    // One published without asking to open leaves what is open.
    items.push(canvas("d", "published", 1, false));
    assert_eq!(arrivals.heard(&items), opened("c", Some(3)));
    assert_eq!(arrivals.heard(&items), None);
    items.push(canvas("e", "published", 2, true));
    assert_eq!(arrivals.heard(&items), opened("e", None));
}

#[test]
fn an_earlier_page_read_opens_nothing() {
    let mut arrivals = Arrivals::default();
    let held = canvas("late", "published", 1, true);
    assert_eq!(arrivals.heard(std::slice::from_ref(&held)), None);
    let items = [canvas("early", "published", 1, true), held];
    assert_eq!(arrivals.heard(&items), None);
}

#[test]
fn shown_again_what_came_meanwhile_opens_nothing() {
    let mut arrivals = Arrivals::default();
    assert_eq!(arrivals.heard(&[]), None);
    arrivals.restart();
    let items = [canvas("a", "published", 1, true)];
    assert_eq!(arrivals.heard(&items), None);
}
