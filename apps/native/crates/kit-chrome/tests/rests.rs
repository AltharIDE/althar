//! What stands in the window's bar rests: the whole window is drawn again for as long as any of it moves.

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_kit::primitives::LoadGlance;
use althar_kit_chrome::load_meter::LoadMeter;
use gpui_kit::{
    Context, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window,
    div,
};

struct Bar {
    load: Rc<Cell<f32>>,
    drawn: Rc<Cell<usize>>,
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn.set(self.drawn.get() + 1);
        let load: LoadGlance = serde_json::from_value(serde_json::json!({
            "cpu": self.load.get(), "work": self.load.get() / 2., "memory": 0.42, "workMemory": 0.03,
            "memoryUsed": "13.4 GB", "memoryTotal": "32 GB", "history": [],
        }))
        .expect("a load");
        div().size_full().child(LoadMeter::new("load-meter", load))
    }
}

/// A step that lights eases in, and asks for no frame from then on.
#[gpui_kit::test]
fn the_meter_rests_once_its_steps_have_lit(cx: &mut TestAppContext) {
    cx.update(althar_kit::init);
    let (load, drawn) = (Rc::new(Cell::new(0.1)), Rc::new(Cell::new(0)));
    let (shows, counts) = (load.clone(), drawn.clone());
    let (bar, cx) = cx.add_window_view(|_, _| Bar {
        load: shows,
        drawn: counts,
    });
    let runs = |cx: &mut VisualTestContext, frames: usize| {
        let before = drawn.get();
        for _ in 0..frames {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
            });
            cx.run_until_parked();
        }
        drawn.get() - before
    };
    runs(cx, 60);
    assert_eq!(runs(cx, 30), 0);
    load.set(0.7);
    bar.update(cx, |_, cx| cx.notify());
    assert!(runs(cx, 60) > 5);
    assert_eq!(runs(cx, 30), 0);
}
