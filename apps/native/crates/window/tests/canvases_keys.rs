//! A canvas of boards' keys on its panel, in a window in small: they stay its own as one version's view gives way to
//! another's.
#![cfg(feature = "views")]

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_window::features::browser::host::{
    CanvasAt, CanvasHand, CanvasPlace, CanvasPointed, HearsCanvas, PageHost, ShownBefore,
    set_page_host,
};
use althar_window::features::browser::opener::Links;
use althar_window::features::canvases::model::{BoardPart, BoardsKey, OpenCanvas, Pin};
use althar_window::features::canvases::view::CanvasScreen;
use althar_window::shared::cards::run_of::RunOpen;
use althar_window::views::live::Live;
use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement, Render,
    Styled as _, Task, TestAppContext, Window, div, px, size,
};
use serde_json::json;

const CANVAS: &str = "cnv_0123456789abcdef0123456789abcdef";

/// The keys asked of the boards, and the views made, each with its version and its focus.
#[derive(Default)]
struct Made {
    asked: RefCell<Vec<BoardsKey>>,
    views: RefCell<Vec<(u32, FocusHandle)>>,
}

/// A page in small: nothing but something to focus.
struct Page(FocusHandle);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Page>) -> impl IntoElement {
        div().id("page").size_full().track_focus(&self.0)
    }
}

struct Hand(Rc<Made>);

impl CanvasHand for Hand {
    fn reload(&self, _: &mut App) {}
    fn pins(&self, _: &[Pin], _: &mut App) {}
    fn find(&self, _: &BoardPart, _: &mut App) -> Task<Option<Box<CanvasPointed>>> {
        Task::ready(None)
    }
    fn clear(&self, _: &mut App) {}
    fn asked(&self, asked: BoardsKey, _: &mut App) {
        self.0.asked.borrow_mut().push(asked);
    }
}

struct Host(Rc<Made>);

impl PageHost for Host {
    fn links(&self) -> Links {
        Links::Outside
    }

    fn beside(&self, _: &str, _: &str, _: Option<&RunOpen>, _: &mut App) -> bool {
        false
    }

    fn outside(&self, _: &str, _: &mut App) {}

    fn canvas(
        &self,
        at: CanvasAt,
        _: ShownBefore,
        _: HearsCanvas,
        cx: &mut App,
    ) -> Option<CanvasPlace> {
        let focus = cx.focus_handle();
        self.0.views.borrow_mut().push((at.version, focus.clone()));
        Some(CanvasPlace {
            view: cx.new(|_| Page(focus)).into(),
            hand: Rc::new(Hand(self.0.clone())),
        })
    }
}

fn version(number: u32) -> serde_json::Value {
    json!({
        "number": number, "base": null, "title": "Directions", "kind": "boards", "entry": "canvas.json",
        "manifest": number.to_string().repeat(64), "entrySha256": "e".repeat(64), "note": null,
        "files": 1, "bytes": 120,
        "by": { "role": "lead", "taskId": "task_1", "taskTitle": "Gift a class" }, "at": "2026-09-29T12:00:00.000Z",
    })
}

#[gpui_kit::test]
fn a_canvas_keys_stay_its_own_as_its_view_gives_way_to_another_version(cx: &mut TestAppContext) {
    cx.update(althar_kit::init);
    let made = Rc::new(Made::default());
    let opened = support::opened();
    let held = json!({
        "summary": {
            "id": CANVAS, "projectId": "proj_1", "name": "gift", "group": null, "latest": version(2),
            "versions": 2, "openComments": 0, "archived": false, "seen": 2,
        },
        "versions": [version(1), version(2)],
        "comments": [],
    });
    opened.calls.answer("GetCanvas", move |_| Ok(held.clone()));
    opened.calls.answer("ReadCanvasText", |_| {
        Ok(json!({ "path": "canvas.json", "text": "{}", "bytes": 2 }))
    });
    opened.calls.accept("SeeCanvas");
    cx.update(|cx| set_page_host(Rc::new(Host(made.clone())), cx));
    let live = cx.update(|cx| Live::new(opened.workspace.clone(), cx));
    let open = OpenCanvas {
        canvas_id: CANVAS.into(),
        version: None,
        follow: true,
    };
    let (_, cx) = cx.add_window_view(|_, cx| CanvasScreen::new(live, open, None, |_, _| {}, cx));
    cx.simulate_resize(size(px(600.), px(500.)));
    let draw = |cx: &mut gpui_kit::VisualTestContext| {
        for _ in 0..3 {
            opened.runtime.run();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
    };
    draw(cx);
    let shown = || made.views.borrow().last().map(|(version, _)| *version);
    assert_eq!(shown(), Some(2));

    // The person is in the page.
    let page = made.views.borrow()[0].1.clone();
    cx.update(|window, cx| window.focus(&page, cx));
    draw(cx);
    cx.simulate_keystrokes("[");
    draw(cx);
    assert_eq!(shown(), Some(1));
    cx.simulate_keystrokes("h ]");
    draw(cx);
    assert_eq!(*made.asked.borrow(), [BoardsKey::Hand]);
    assert_eq!(shown(), Some(2));
}
