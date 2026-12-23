//! Where Althar shows in another app: `EdgeScene`, a slice of the top of a Mac's screen with what Althar would put
//! there; `EdgePlaces`, each place as the screen would look, to choose between; `EdgeHere`, the one place a system
//! leaves, beside where that is in words.
//!
//! The scene's wallpaper (a `radial-gradient` with a `color-mix(in oklab)` in it) is drawn as an SVG picture under
//! the scene's `El`, inside the corners its CSS rounds: the engine draws no radial gradient, and GPUI clips nothing
//! round (`overflow: hidden` with a `border-radius`). The scene measures itself as the web's `ResizeObserver`
//! does, and draws its stage at that share of its own size from the frame after. A place's radio, which the web
//! lays over its whole card from inside its label (`position: absolute` in the nearest placed box), is the card's
//! own child here: GPUI places an absolute element in its parent.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    control::{Pointer, focus_handle},
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::picture::{Picture, css},
    observe::Observe as _,
    primitives::roving::{Orientation, step},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, Hsla, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, RenderOnce, Rgba, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, accesskit, canvas, div,
    prelude::FluentBuilder as _, px,
};

use super::STYLES;

/// The stage's scale until the scene has measured itself, as the web's first render has it.
const UNMEASURED: f32 = 0.6;

/// What stands in a slot of the scene: words, or anything GPUI draws.
enum Piece {
    Words(SharedString),
    Element(AnyElement),
}

/// A slice of the top of a Mac's screen, the wallpaper in Althar's light and the menu bar across it, drawn at its own
/// size and scaled to whatever holds it: a picture of what Althar would put there. The consumer gives what goes in
/// it, the real island or mark and its sheet; nothing in it can be pressed.
#[derive(IntoElement)]
pub struct EdgeScene {
    id: ElementId,
    notch: bool,
    top: Option<AnyElement>,
    menu_item: Option<Vec<Piece>>,
    sheet: Option<AnyElement>,
    time: SharedString,
    width: f32,
    height: f32,
    classes: Vec<(&'static Module, &'static str)>,
}

impl EdgeScene {
    pub fn new(id: impl Into<ElementId>) -> EdgeScene {
        EdgeScene {
            id: id.into(),
            notch: false,
            top: None,
            menu_item: None,
            sheet: None,
            time: "14:32".into(),
            width: 560.,
            height: 300.,
            classes: Vec::new(),
        }
    }

    /// A notch in the middle of the menu bar, for the island to go round.
    pub fn notch(mut self, notch: bool) -> EdgeScene {
        self.notch = notch;
        self
    }

    /// At the top: the island round the notch, in the middle.
    pub fn top(mut self, top: impl IntoElement) -> EdgeScene {
        self.top = Some(top.into_any_element());
        self
    }

    /// In the menu bar, at its end beside the clock: Althar's mark. Each call adds one more thing to it, in a row.
    pub fn menu_item(mut self, item: impl IntoElement) -> EdgeScene {
        self.menu_item
            .get_or_insert_default()
            .push(Piece::Element(item.into_any_element()));
        self
    }

    /// Words in the menu bar's item, as its own text.
    pub fn menu_item_words(mut self, words: impl Into<SharedString>) -> EdgeScene {
        self.menu_item
            .get_or_insert_default()
            .push(Piece::Words(words.into()));
        self
    }

    /// What opens from it, hung under the top in the middle, or under the menu item at the end.
    pub fn sheet(mut self, sheet: impl IntoElement) -> EdgeScene {
        self.sheet = Some(sheet.into_any_element());
        self
    }

    /// The clock in the menu bar.
    pub fn time(mut self, time: impl Into<SharedString>) -> EdgeScene {
        self.time = time.into();
        self
    }

    /// How wide the slice of screen is drawn, before it is scaled to fit.
    pub fn width(mut self, width: f32) -> EdgeScene {
        self.width = width;
        self
    }

    pub fn height(mut self, height: f32) -> EdgeScene {
        self.height = height;
        self
    }

    /// Adds a class of the consumer's module, as a `className` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> EdgeScene {
        self.classes.push((module, class));
        self
    }
}

/// A colour's channels in OKLab, from sRGB.
fn oklab(colour: Rgba) -> [f32; 3] {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (linear(colour.r), linear(colour.g), linear(colour.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// sRGB from OKLab.
fn from_oklab([l, a, b]: [f32; 3]) -> Rgba {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let encoded = |c: f32| {
        let c = c.clamp(0., 1.);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        }
    };
    Rgba {
        r: encoded(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        g: encoded(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_),
        b: encoded(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
        a: 1.,
    }
}

/// `color-mix(in oklab, a share, b)`.
fn mix_oklab(a: Hsla, share: f32, b: Rgba) -> Hsla {
    let (from, to) = (oklab(a.to_rgb()), oklab(b));
    from_oklab([
        from[0] * share + to[0] * (1. - share),
        from[1] * share + to[1] * (1. - share),
        from[2] * share + to[2] * (1. - share),
    ])
    .into()
}

/// `.scene`'s `radial-gradient(120% 110% at 50% 125%, …)` over a box `width` by `height`: an ellipse of those shares
/// of the box round that point, inside the box's corners, each rounded by `corners` (top left, top right, bottom
/// right, bottom left).
fn wallpaper(width: f32, height: f32, corners: [f32; 4], cx: &App) -> String {
    let live = colour(cx.theme().tokens.live);
    let warm = Rgba {
        r: 1.,
        g: 210. / 255.,
        b: 176. / 255.,
        a: 1.,
    };
    let [tl, tr, br, bl] = corners.map(|corner| corner.min(width / 2.).min(height / 2.));
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#,
            r#"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" "#,
            r#"gradientTransform="translate({cx} {cy}) scale({rx} {ry})">"#,
            r#"<stop offset="0" stop-color="{from}"/><stop offset="0.38" stop-color="{live}"/>"#,
            r##"<stop offset="0.82" stop-color="#151a3d"/></radialGradient></defs>"##,
            r#"<path fill="url(#g)" d="M{tl} 0 H{right_tr} A{tr} {tr} 0 0 1 {w} {tr} V{bottom_br} "#,
            r#"A{br} {br} 0 0 1 {right_br} {h} H{bl} A{bl} {bl} 0 0 1 0 {bottom_bl} V{tl} "#,
            r#"A{tl} {tl} 0 0 1 {tl} 0 Z"/></svg>"#
        ),
        w = width,
        h = height,
        cx = 0.5 * width,
        cy = 1.25 * height,
        rx = 1.2 * width,
        ry = 1.1 * height,
        from = css(mix_oklab(live, 0.7, warm)),
        live = css(live),
        tl = tl,
        tr = tr,
        br = br,
        bl = bl,
        right_tr = width - tr,
        bottom_br = height - br,
        right_br = width - br,
        bottom_bl = height - bl,
    )
}

/// Which side a sheet hangs from: under the menu bar's item where there is one, else from the middle.
fn hung(has_menu_item: bool) -> &'static str {
    if has_menu_item {
        "hung hungEnd"
    } else {
        "hung hungMiddle"
    }
}

/// `transform: scale()` of a stage `width` wide in a frame measured `measured` wide.
fn scale(measured: Option<f32>, width: f32) -> f32 {
    measured.map_or(UNMEASURED, |measured| measured / width)
}

impl RenderOnce for EdgeScene {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let measured = window
            .use_keyed_state((self.id.clone(), "width"), cx, |_, _| {
                Rc::new(Cell::new(None::<f32>))
            })
            .read(cx)
            .clone();
        let scale = scale(measured.get(), self.width);
        let has_menu_item = self.menu_item.is_some();
        let span = |class: &'static str| el(&STYLES, class).tag("span");

        let mut bar = el(&STYLES, "menuBar").child(span("apple")).child(
            span("menuWords")
                // A product's name.
                .child(El::new().tag("b").text("Xcode"))
                .text(words().kit.setup.edge_scene.menus),
        );
        if self.notch {
            bar = bar.child(span("notch"));
        }
        let mut end = span("menuEnd");
        if let Some(pieces) = self.menu_item {
            end = end.child(
                pieces
                    .into_iter()
                    .fold(span("menuItem"), |item, piece| match piece {
                        Piece::Words(words) => item.text(words),
                        Piece::Element(element) => item.element(element),
                    }),
            );
        }
        bar = bar.child(end.child(El::new().tag("span").text(self.time)));

        let mut stage = el(&STYLES, "stage")
            .attr("inert", "")
            .style("width", format!("{}px", self.width))
            .style("height", format!("{}px", self.height))
            .style("transform", format!("scale({scale})"))
            .child(bar);
        if let Some(top) = self.top {
            stage = stage.child(el(&STYLES, "top").element(top));
        }
        if let Some(sheet) = self.sheet {
            stage = stage.child(el(&STYLES, hung(has_menu_item)).element(sheet));
        }

        let width = self.width;
        // The frame's corners as its CSS rounds them where it stands (a card's picture is square, a lone one round
        // at its top): known once it is dressed, and drawn into the wallpaper, as GPUI clips nothing round.
        let corners = Rc::new(Cell::new([0.; 4]));
        let dressed = corners.clone();
        let frame = self
            .classes
            .iter()
            .fold(el(&STYLES, "scene"), |frame, (module, class)| {
                frame.class(module, class)
            });
        frame
            .attr("aria-hidden", "true")
            .style("aspect-ratio", format!("{} / {}", self.width, self.height))
            .on(div().id(self.id.clone()))
            .finish(move |mut frame| {
                let rem = px(16.);
                let radii = &frame.style().corner_radii;
                let of = |corner: Option<gpui_kit::AbsoluteLength>| {
                    corner.map_or(0., |corner| f32::from(corner.to_pixels(rem)))
                };
                dressed.set([
                    of(radii.top_left),
                    of(radii.top_right),
                    of(radii.bottom_right),
                    of(radii.bottom_left),
                ]);
                frame.into_any_element()
            })
            // The wallpaper, drawn at the frame's own size, and where the frame is now: the stage is drawn to it.
            .element(
                canvas(
                    move |bounds, window, cx| {
                        let now = f32::from(bounds.size.width);
                        let before = measured.replace(Some(now));
                        if before.is_none_or(|before| {
                            (before / width - now / width).abs() > f32::EPSILON
                        }) {
                            althar_kit::css::measured_anew(before, now, window);
                        }
                        let mut picture = div()
                            .w(bounds.size.width)
                            .h(bounds.size.height)
                            .child(Picture::new(wallpaper(
                                now,
                                f32::from(bounds.size.height),
                                corners.get(),
                                cx,
                            )))
                            .into_any_element();
                        picture.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                        picture
                    },
                    |_, mut picture, window, cx| picture.paint(window, cx),
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(stage)
    }
}

/// One place to choose: its value, its words, and what the screen would look like (an [`EdgeScene`]).
pub struct EdgePlaceOption {
    pub value: SharedString,
    pub title: SharedString,
    pub note: Option<SharedString>,
    pub picture: AnyElement,
}

impl EdgePlaceOption {
    pub fn new(
        value: impl Into<SharedString>,
        title: impl Into<SharedString>,
        picture: impl IntoElement,
    ) -> EdgePlaceOption {
        EdgePlaceOption {
            value: value.into(),
            title: title.into(),
            note: None,
            picture: picture.into_any_element(),
        }
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> EdgePlaceOption {
        self.note = Some(note.into());
        self
    }
}

type OnPlace = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
/// Chooses the place at an index.
type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Where Althar shows while you are in another app, each place as the screen would look with it there. Each is a
/// radio named by its words; pressing anywhere on its card chooses it, and arrows move between them, as the
/// browser's own radios do. The picture sits beside the radio, not inside it, since what it draws may hold buttons
/// of its own.
#[derive(IntoElement)]
pub struct EdgePlaces {
    id: ElementId,
    label: SharedString,
    options: Vec<EdgePlaceOption>,
    value: Option<SharedString>,
    on_change: Option<OnPlace>,
    classes: Vec<(&'static Module, &'static str)>,
}

impl EdgePlaces {
    /// The places `options` under `label`, what is being chosen, with `value` chosen.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        options: Vec<EdgePlaceOption>,
        value: Option<SharedString>,
    ) -> EdgePlaces {
        EdgePlaces {
            id: id.into(),
            label: label.into(),
            options,
            value,
            on_change: None,
            classes: Vec::new(),
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> EdgePlaces {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Adds a class of the consumer's module, as a `className` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> EdgePlaces {
        self.classes.push((module, class));
        self
    }
}

/// A radio's name, as a browser reads it from its label: the title, then the note.
fn place_name(title: &SharedString, note: Option<&SharedString>) -> SharedString {
    match note {
        Some(note) => format!("{title} {note}").into(),
        None => title.clone(),
    }
}

/// Where an arrow moves from `at` among `count` radios of one name: any arrow, round from the last to the first,
/// choosing as it goes, as a browser's radios do.
fn arrow(key: &str, at: usize, count: usize) -> Option<usize> {
    [Orientation::Horizontal, Orientation::Vertical]
        .into_iter()
        .find_map(|orientation| step(key, orientation, at, count))
        .filter(|(_, chooses)| *chooses)
        .map(|(next, _)| next)
}

impl RenderOnce for EdgePlaces {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let sub = |value: &SharedString, part: &'static str| {
            ElementId::from((id.clone(), SharedString::from(format!("{part}-{value}"))))
        };
        let focuses: Vec<FocusHandle> = self
            .options
            .iter()
            .map(|option| focus_handle(&sub(&option.value, "radio"), window, cx))
            .collect();
        let values: Vec<SharedString> = self
            .options
            .iter()
            .map(|option| option.value.clone())
            .collect();
        let checked = self
            .value
            .as_ref()
            .and_then(|value| values.iter().position(|one| one == value));
        let choose: Choose = {
            let (values, current, on_change) =
                (values.clone(), self.value.clone(), self.on_change.clone());
            Rc::new(move |index, window, cx| {
                if current.as_ref() == Some(&values[index]) {
                    return;
                }
                if let Some(on) = &on_change {
                    on(values[index].clone(), window, cx);
                }
                window.refresh();
            })
        };
        let count = self.options.len();
        let root = self.classes.iter().fold(
            el(&STYLES, "places").on(div()
                .id(id.clone())
                .role(Role::RadioGroup)
                .aria_label(self.label.clone())),
            |root, (module, class)| root.class(module, class),
        );
        let mut places = root.finish(|group| group.observe().into_any_element());
        for (index, option) in self.options.into_iter().enumerate() {
            let radio_id = sub(&option.value, "radio");
            let is_checked = checked == Some(index);
            let focus = focuses[index].clone();
            let forced = forced::take(Kind::new("input").attr("type", "radio"));
            let pointer = Pointer::read(&radio_id, &focus, forced, window, cx);
            // One stop in the tab order: the chosen one, or each where none is, as radios of one name are.
            let stop = is_checked || checked.is_none();
            let (pressed, keys, all) = (choose.clone(), choose.clone(), focuses.clone());
            let host = div()
                .id(radio_id.clone())
                .role(Role::RadioButton)
                .aria_label(place_name(&option.title, option.note.as_ref()))
                .aria_toggled(if is_checked {
                    accesskit::Toggled::True
                } else {
                    accesskit::Toggled::False
                })
                .track_focus(&focus.tab_stop(stop))
                .on_click(move |_, window, cx| pressed(index, window, cx))
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let modifiers = event.keystroke.modifiers;
                    // Tab leaves the group; from the window's last stop it leaves the window's parts, as a
                    // browser's Tab leaves the page, rather than coming back round to the radio it left.
                    if event.keystroke.key == "tab"
                        && !(modifiers.control || modifiers.platform || modifiers.alt)
                    {
                        match modifiers.shift {
                            true => window.focus_prev(cx),
                            false => window.focus_next(cx),
                        }
                        if all.iter().any(|focus| focus.is_focused(window)) {
                            window.blur(cx);
                        }
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    if modifiers.modified() {
                        return;
                    }
                    if let Some(next) = arrow(&event.keystroke.key, index, count) {
                        all[next].focus(window, cx);
                        keys(next, window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            let host = Pointer::track(&radio_id, host, window, cx);
            let input = el(&STYLES, "input")
                .tag("input")
                .attr("type", "radio")
                .id(radio_id)
                .pointer(pointer)
                .state(State::Checked, is_checked)
                .on(host)
                .finish(|radio| radio.aria(Aria::default()).observe().into_any_element());
            places = places.child(
                el(&STYLES, "place")
                    .id(sub(&option.value, "place"))
                    .element(option.picture)
                    // The web's `<input>` is the label's first child, laid over the whole card (`inset: 0` of
                    // `.place`, the nearest placed box). GPUI places an absolute element in its parent, so it
                    // stands here, in the card itself, in a label of its own, as a radio is found in one.
                    .child(
                        el(&STYLES, "")
                            .tag("label")
                            .style("position", "absolute")
                            .style("inset", "0")
                            .child(input),
                    )
                    .child(
                        el(&STYLES, "placeWords")
                            .tag("label")
                            .child(
                                el(&STYLES, "placeTitle")
                                    .tag("span")
                                    .child(
                                        el(&STYLES, "radio")
                                            .tag("span")
                                            .attr("aria-hidden", "true"),
                                    )
                                    .text(option.title),
                            )
                            .when_some(option.note, |words, note| {
                                words.child(el(&STYLES, "placeNote").tag("span").text(note))
                            }),
                    ),
            );
        }
        places
    }
}

/// Where Althar shows on a system that leaves nothing to choose: as the screen looks with it there, and where that
/// is, in words.
#[derive(IntoElement)]
pub struct EdgeHere {
    title: SharedString,
    note: Option<SharedString>,
    why: Option<SharedString>,
    picture: AnyElement,
    classes: Vec<(&'static Module, &'static str)>,
}

impl EdgeHere {
    /// Where it shows (`title`: In the system tray), and what the screen looks like with it there: an
    /// [`EdgeScene`], or an `EdgeMini`, larger.
    pub fn new(title: impl Into<SharedString>, picture: impl IntoElement) -> EdgeHere {
        EdgeHere {
            title: title.into(),
            note: None,
            why: None,
            picture: picture.into_any_element(),
            classes: Vec::new(),
        }
    }

    /// How to reach what it shows.
    pub fn note(mut self, note: impl Into<SharedString>) -> EdgeHere {
        self.note = Some(note.into());
        self
    }

    /// Why it is there and not elsewhere, or what the system may do with it.
    pub fn why(mut self, why: impl Into<SharedString>) -> EdgeHere {
        self.why = Some(why.into());
        self
    }

    /// Adds a class of the consumer's module, as a `className` does.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> EdgeHere {
        self.classes.push((module, class));
        self
    }
}

impl RenderOnce for EdgeHere {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let root = self
            .classes
            .iter()
            .fold(el(&STYLES, "here"), |root, (module, class)| {
                root.class(module, class)
            });
        root.child(el(&STYLES, "herePicture").element(self.picture))
            .child(
                el(&STYLES, "hereWords")
                    .child(el(&STYLES, "hereTitle").tag("span").text(self.title))
                    .when_some(self.note, |words, note| {
                        words.child(el(&STYLES, "hereNote").tag("span").text(note))
                    })
                    .when_some(self.why, |words, why| {
                        words.child(el(&STYLES, "hereWhy").tag("span").text(why))
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "hangs a sheet from the middle with no menu bar item to hang from, and keeps its scale where sizes can't be
    /// watched" (`PreferencesEdges.test.tsx`).
    #[test]
    fn a_sheet_hangs_from_the_middle_with_no_menu_item_and_the_scale_stays_unmeasured() {
        assert_eq!(hung(false), "hung hungMiddle");
        assert_eq!(hung(true), "hung hungEnd");
        assert_eq!(scale(None, 560.), 0.6);
        assert_eq!(scale(Some(280.), 560.), 0.5);
    }

    #[test]
    fn a_radio_is_named_by_its_title_then_its_note() {
        let (title, note) = (
            SharedString::from("Round the notch"),
            SharedString::from("Point at it to see what needs you."),
        );
        assert_eq!(
            place_name(&title, Some(&note)).as_ref(),
            "Round the notch Point at it to see what needs you."
        );
        assert_eq!(place_name(&title, None).as_ref(), "Round the notch");
    }

    #[test]
    fn any_arrow_moves_round_the_places() {
        assert_eq!(arrow("right", 1, 2), Some(0));
        assert_eq!(arrow("down", 0, 2), Some(1));
        assert_eq!(arrow("up", 0, 2), Some(1));
        assert_eq!(arrow("left", 1, 2), Some(0));
        assert_eq!(arrow("home", 1, 2), None);
        assert_eq!(arrow("a", 0, 2), None);
    }

    #[test]
    fn the_wallpaper_mixes_toward_the_warm_end() {
        let live: Hsla = Rgba {
            r: 0.2,
            g: 0.36,
            b: 0.92,
            a: 1.,
        }
        .into();
        let all = mix_oklab(
            live,
            1.,
            Rgba {
                r: 1.,
                g: 0.8,
                b: 0.7,
                a: 1.,
            },
        )
        .to_rgb();
        assert!((all.b - 0.92).abs() < 0.002);
    }
}
