//! The workbench of what is as wide as a page: a web page or a canvas beside a conversation (`ThreadHost.tsx`), which starts
//! at half the window, and is as wide as the person last drew it.

use std::rc::Rc;

use althar_kit_thread::part::Held;
use althar_kit_thread::workbench::Workbench;
use gpui_kit::{
    AnyElement, AnyView, App, IntoElement, ParentElement as _, Styled as _, Window, div,
};

use super::bench::{BenchWidth, PAGE_BENCH};
use crate::model::Scope;
use crate::state::Saved;

pub struct PageBench(Rc<BenchWidth>);

impl PageBench {
    pub fn new(saved: Saved, scope: &Scope) -> PageBench {
        PageBench(Rc::new(BenchWidth::new(saved, PAGE_BENCH, 1280., scope)))
    }

    /// Its width, for what is as wide as a page and is laid over something: a canvas, a file as what it is.
    pub fn width(&self) -> &Rc<BenchWidth> {
        &self.0
    }

    /// `beside` on its workbench, and how wide that is.
    pub fn drawn(&self, id: &'static str, beside: &AnyView, window: &Window) -> (f32, AnyElement) {
        let bench = &self.0;
        bench.resized(f64::from(f32::from(window.viewport_size().width)));
        let width = bench.width(None) as f32;
        let hears = |then: fn(&BenchWidth, f64)| {
            let bench = bench.clone();
            move |width: f32, window: &mut Window, _: &mut App| {
                then(&bench, f64::from(width));
                window.refresh();
            }
        };
        let resets = bench.clone();
        let held = div().size_full().child(beside.clone()).into_any_element();
        let drawn = Workbench::new(id, width, bench.min() as f32, bench.max(None) as f32)
            .held([Held::Any(held)])
            .on_width(hears(|bench, width| bench.set(width)))
            .on_commit(hears(|bench, width| bench.keep(width)))
            .on_reset(move |window, _| {
                resets.reset();
                window.refresh();
            });
        (width, drawn.into_any_element())
    }
}
