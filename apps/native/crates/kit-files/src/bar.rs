//! `files/FileViewer/Bar`: the viewer's one bar, over whatever it shows (where the person is in the file at its
//! start, how it shows at its end), its zoom and its find.
//!
//! The web portals a view's parts into the bar the viewer holds; here a view hands back its parts with its body
//! (`Viewed`), and the viewer puts them in its bar.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::{IconName, mod_key},
    primitives::{Align, IconButton, IconButtonSize, Placement},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, Role, SharedString, Window, div,
};

use althar_kit::css::El;
use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};

static STYLES: Module = Module::new("files/FileViewer/Bar.module.css");

/// What a view puts in the viewer's bar, and what it shows under it.
pub struct Viewed {
    pub start: Vec<AnyElement>,
    pub end: Vec<AnyElement>,
    pub body: AnyElement,
    /// What follows the body in the viewer, under it.
    pub tail: Vec<AnyElement>,
}

/// The viewer's bar: `first` is what the viewer holds itself, the rest what the view puts in it. With nothing in it,
/// it takes no room.
pub fn bar(
    first: Option<AnyElement>,
    parts: Option<(Vec<AnyElement>, Vec<AnyElement>)>,
) -> Option<El> {
    if first.is_none() && parts.is_none() {
        return None;
    }
    let mut bar = el(&STYLES, "bar");
    if let Some(first) = first {
        bar = bar.element(first);
    }
    if let Some((start, end)) = parts {
        let mut place = el(&STYLES, "place");
        let mut starts = el(&STYLES, "start").tag("span");
        for part in start {
            starts = starts.element(part);
        }
        let mut ends = el(&STYLES, "end").tag("span");
        for part in end {
            ends = ends.element(part);
        }
        place = place.child(starts).child(ends);
        bar = bar.child(place);
    }
    Some(bar)
}

/// The steps a zoom goes by, as a reader's own are.
const STEPS: [f32; 16] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2., 2.5, 3., 4., 5.,
];

/// The step nearer (`1`) or further (`-1`) than `scale`; `scale` itself where there is none.
pub fn zoomed(scale: f32, by: i32) -> f32 {
    if by == 1 {
        STEPS
            .iter()
            .copied()
            .find(|step| *step > scale + 0.01)
            .unwrap_or(scale)
    } else {
        STEPS
            .iter()
            .copied()
            .rev()
            .find(|step| *step < scale - 0.01)
            .unwrap_or(scale)
    }
}

type OnZoom = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type OnFit = Rc<dyn Fn(&mut Window, &mut App)>;

/// How large it shows: nearer, further, and back to fitting the width.
#[derive(IntoElement)]
pub struct Zoom {
    id: gpui_kit::ElementId,
    scale: f32,
    on_zoom: OnZoom,
    on_fit: Option<OnFit>,
    fitted: bool,
}

impl Zoom {
    pub fn new(
        id: impl Into<gpui_kit::ElementId>,
        scale: f32,
        on_zoom: impl Fn(f32, &mut Window, &mut App) + 'static,
    ) -> Zoom {
        Zoom {
            id: id.into(),
            scale,
            on_zoom: Rc::new(on_zoom),
            on_fit: None,
            fitted: false,
        }
    }

    /// Back to fitting the width, and whether it is that now.
    pub fn fit(mut self, fitted: bool, on_fit: impl Fn(&mut Window, &mut App) + 'static) -> Zoom {
        self.fitted = fitted;
        self.on_fit = Some(Rc::new(on_fit));
        self
    }
}

impl RenderOnce for Zoom {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.files.file_viewer;
        let percent = format!("{}%", (self.scale * 100.).round());
        let out = zoomed(self.scale, -1);
        let near = zoomed(self.scale, 1);
        let scale = self.scale;
        let button = |name: &'static str, icon: IconName, label: &'static str, to: f32| {
            let on = self.on_zoom.clone();
            IconButton::new((self.id.clone(), name), icon, label)
                .size(IconButtonSize::Small)
                .tooltip(Some(Placement::Below))
                .disabled(to == scale)
                .on_click(move |_, window, cx| on(to, window, cx))
        };
        let percent_el: AnyElement = match self.on_fit {
            None => el(&STYLES, "percent")
                .tag("span")
                .text(percent)
                .into_any_element(),
            Some(on_fit) => {
                let name = format!("{}, {}", t.fit, percent);
                let (root, pointer) = althar_kit::primitives::Pressable {
                    on_click: Some(Rc::new(move |_, window: &mut Window, cx: &mut App| {
                        on_fit(window, cx)
                    })),
                    pressed: Some(self.fitted),
                    ..althar_kit::primitives::Pressable::new(
                        (self.id.clone(), "fit").into(),
                        name.into(),
                        althar_kit::forced::take(althar_kit::forced::Kind::new("button")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "percent fit")
                    .tag("button")
                    .attr("type", "button")
                    // A button's own words stand in the middle of it.
                    .style("display", "flex")
                    .style("align-items", "center")
                    .style("justify-content", "center")
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .text(percent)
                    .into_any_element()
            }
        };
        el(&STYLES, "group")
            .tag("span")
            .element(button("out", IconName::ZoomOut, t.zoom_out, out))
            .element(percent_el)
            .element(button("in", IconName::ZoomIn, t.zoom_in, near))
    }
}

/// What a search has found so far, as its bar says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Finding {
    pub words: String,
    /// Which match it is on, from 0.
    pub at: usize,
    pub count: usize,
    /// It is still looking.
    pub looking: bool,
    /// There are more than it keeps.
    pub more: bool,
}

type OnWords = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnStep = Rc<dyn Fn(i32, &mut Window, &mut App)>;
/// What hears a press of a button, with nothing said.
pub type OnPlain = Rc<dyn Fn(&mut Window, &mut App)>;

/// The bar's own find: a button that opens into a field, what it found, and the steps through it.
#[derive(IntoElement)]
pub struct Find {
    id: gpui_kit::ElementId,
    open: bool,
    finding: Finding,
    on_open: OnPlain,
    on_words: Option<OnWords>,
    on_step: OnStep,
    on_close: OnPlain,
}

impl Find {
    pub fn new(
        id: impl Into<gpui_kit::ElementId>,
        open: bool,
        finding: Finding,
        on_open: impl Fn(&mut Window, &mut App) + 'static,
        on_step: impl Fn(i32, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Find {
        Find {
            id: id.into(),
            open,
            finding,
            on_open: Rc::new(on_open),
            on_words: None,
            on_step: Rc::new(on_step),
            on_close: Rc::new(on_close),
        }
    }

    pub fn on_words(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Find {
        self.on_words = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Find {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.files.file_viewer;
        if !self.open {
            let on = self.on_open.clone();
            return IconButton::new((self.id.clone(), "find"), IconName::Search, t.find)
                .size(IconButtonSize::Small)
                .kbd(mod_key("F"))
                .tooltip(Some(Placement::Below))
                .tooltip_align(Align::End)
                .on_click(move |_, window, cx| on(window, cx))
                .into_any_element();
        }
        let Finding {
            words: typed,
            at,
            count,
            looking,
            more,
        } = self.finding.clone();
        let said: SharedString = if typed.trim().is_empty() {
            "".into()
        } else if count > 0 {
            t.found((at + 1) as f64, count as f64, looking || more)
                .into()
        } else if looking {
            t.looking.into()
        } else {
            t.none.into()
        };
        let field = crate::field::line(
            el(&STYLES, "field").tag("input"),
            (self.id.clone(), "field"),
            &typed,
            t.find,
            t.find_label,
            crate::field::Line {
                on_change: self.on_words.clone(),
                unchecked: true,
                ..crate::field::Line::default()
            },
            window,
            cx,
        );
        let step =
            |name: &'static str, icon: IconName, label: &'static str, kbd: String, by: i32| {
                let on = self.on_step.clone();
                IconButton::new((self.id.clone(), name), icon, label)
                    .size(IconButtonSize::Small)
                    .kbd(kbd)
                    .tooltip(Some(Placement::Below))
                    .disabled(count == 0)
                    .on_click(move |_, window, cx| on(by, window, cx))
            };
        let close = self.on_close.clone();
        let shift_enter = althar_kit::foundations::chord(&[
            althar_kit::foundations::keys().shift,
            althar_kit::foundations::keys().enter,
        ]);
        el(&STYLES, "find")
            .tag("span")
            .on(div()
                .id((self.id.clone(), "search"))
                .role(Role::Search)
                .aria_label(t.find_label))
            .observed()
            .child(field)
            .child(
                el(&STYLES, "count")
                    .tag("span")
                    .attr("aria-live", "polite")
                    .element(althar_kit::aria::says(
                        (self.id.clone(), "count"),
                        said.clone(),
                    ))
                    .text(said),
            )
            .element(step("previous", IconName::Up, t.previous, shift_enter, -1))
            .element(step(
                "next",
                IconName::Down,
                t.next,
                althar_kit::foundations::keys().enter.to_string(),
                1,
            ))
            .element(
                IconButton::new((self.id.clone(), "close"), IconName::Close, t.close_find)
                    .size(IconButtonSize::Small)
                    .kbd("Esc")
                    .tooltip(Some(Placement::Below))
                    .tooltip_align(Align::End)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
            .into_any_element()
    }
}

#[allow(unused_imports)]
use ParentElement as _;
#[allow(dead_code)]
fn _unused(_: &dyn Fn() -> bool) -> bool {
    false.then_some(1).is_some()
}
