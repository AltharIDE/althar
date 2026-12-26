//! What stands in a page's place the first time, while the browser engine it needs comes (Electron has its own engine, and no
//! such wait): a small window in which a page is made out of Althar's light. As the engine downloads, dots leave the light
//! at the page's foot and print the page as a halftone, the cobalt point in the mark's bore last ([`page`]). As it is
//! unpacked they run together into the page's words and buttons, and the light lies down. Then the window opens out
//! into the pane, over the page as it first draws ([`EngineScene::opening`]). Where the engine doesn't come, the light goes,
//! what was printed pales, and why stands over it, with what can be done ([`EngineScene::away`]).
//!
//! What it draws is the download itself, eased between the numbers told ([`althar_kit::engine::Pace`]): nothing in it moves on
//! its own but the light, which drifts as it does on Home, by the scene alone. With less motion nothing travels: dots
//! come up in their places, and the light stands.

mod page;

use std::{cell::Cell, rc::Rc, time::Duration};

use althar_kit::{
    ActiveTheme as _, aria,
    control::shadows,
    css::kept,
    engine::{Away, Coming, Stands},
    fonts,
    foundations::{
        Icon, IconName, Light,
        halftone_mark::{BORE, POINT_RADIUS},
        logo::{LOGO_BORE, LOGO_SECTION},
        loops,
        picture::{Picture, css},
    },
    observe::Observe as _,
    primitives::{Button, ButtonSize, ButtonVariant},
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext as _, BorderStyle, Bounds, ElementId, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div, fill,
    point, prelude::FluentBuilder as _, px, quad, relative, size,
};

use page::{BAR, DOTS, HIGH, MARK_SCALE, Of, SHAPES, TALL, TILE_RADIUS, TILES, Tone, WIDE};

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// How long the window takes to open out into the page.
pub const OPENS: Duration = Duration::from_millis(520);
/// How far into that the drawing has gone: only then does the page come up, so neither is seen through the other.
const DRAWING_GONE: f32 = 0.3;
/// The window's corners, in the drawing's units.
const CORNER: f32 = 13.;
/// What the words, the buttons and the room round them take of the pane's height.
const WORDS_HIGH: f32 = 200.;
/// Narrower than this there is nothing to make out: the words stand alone.
const LEAST_WIDE: f32 = 130.;
/// How faint a dot's place is before the dot is there.
const FAINT: f32 = 0.13;
/// How faint the page is where the engine isn't coming.
const PALE: f32 = 0.3;

/// The scene. See the [module docs](self).
#[derive(Clone, IntoElement)]
pub struct EngineScene {
    id: ElementId,
    shows: Shows,
    reached: f32,
    again: Option<Act>,
    outside: Option<Act>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Coming(Stands),
    /// It is here, and the window opens out: how far, 0 to 1.
    Opening(f32),
    Away(Away),
}

impl EngineScene {
    /// The engine on its way.
    pub fn coming(id: impl Into<ElementId>, stands: Stands) -> EngineScene {
        EngineScene::new(id, Shows::Coming(stands))
    }

    /// The engine is here: the page made, and, from 0 to 1 over [`OPENS`], its window opened out into the pane.
    pub fn opening(id: impl Into<ElementId>, along: f32) -> EngineScene {
        EngineScene::new(id, Shows::Opening(along.clamp(0., 1.)))
    }

    /// The engine isn't here, and why.
    pub fn away(id: impl Into<ElementId>, why: Away) -> EngineScene {
        EngineScene::new(id, Shows::Away(why))
    }

    fn new(id: impl Into<ElementId>, shows: Shows) -> EngineScene {
        EngineScene {
            id: id.into(),
            shows,
            reached: 0.,
            again: None,
            outside: None,
        }
    }

    /// How far it had come, 0 to 2 ([`Coming::along`]), before this first drew it.
    pub fn reached(mut self, along: f32) -> EngineScene {
        self.reached = along;
        self
    }

    /// Asks for it again, where that can work.
    pub fn on_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> EngineScene {
        self.again = Some(Rc::new(on));
        self
    }

    /// Opens the page in the person's own browser instead.
    pub fn on_outside(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> EngineScene {
        self.outside = Some(Rc::new(on));
        self
    }
}

/// The colours the page is drawn in.
#[derive(Clone, Copy)]
struct Inks {
    ink: Hsla,
    quiet: Hsla,
    live: Hsla,
    line: Hsla,
    paper: Hsla,
    tile: Hsla,
}

impl Inks {
    fn of(self, tone: Tone) -> Hsla {
        match tone {
            Tone::Ink => self.ink,
            Tone::Quiet => self.quiet,
            Tone::Live => self.live,
        }
    }
}

/// `a` of the way from one colour to another, as they mix on screen.
fn between(from: Hsla, to: Hsla, a: f32) -> Hsla {
    let (from, to) = (from.to_rgb(), to.to_rgb());
    let mix = |x: f32, y: f32| x + (y - x) * a;
    gpui_kit::Rgba {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
    .into()
}

/// How far the page is made: how much of the engine is here, and how much of that unpacked.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Made {
    printed: f32,
    whole: f32,
}

impl Made {
    fn at(along: f32) -> Made {
        Made {
            printed: along.min(1.),
            whole: (along - 1.).clamp(0., 1.),
        }
    }
}

/// The window's bar and the page in it, in `bounds`.
fn paint(
    bounds: Bounds<Pixels>,
    made: Made,
    strength: f32,
    still: bool,
    inks: Inks,
    window: &mut Window,
) {
    let k = bounds.size.width / px(WIDE);
    let at = |x: f32, y: f32| bounds.origin + point(px(x * k), px((y + BAR) * k));
    let rounded = |x: f32, y: f32, w: f32, h: f32, r: f32, ink: Hsla| {
        fill(
            Bounds::new(at(x, y), size(px(w * k), px(h * k))),
            ink.opacity(strength),
        )
        .corner_radii(px(r * k))
    };
    for n in 0..3 {
        window.paint_quad(rounded(13. + n as f32 * 11., -20.5, 7., 7., 3.5, inks.line));
    }
    window.paint_quad(rounded(WIDE / 2. - 76., -25., 152., 16., 8., inks.line));
    window.paint_quad(rounded(0., -1., WIDE, 1., 0., inks.line));

    // Made whole: a wash under each picture, and the words as they read.
    for (x, y, w, h) in TILES {
        let there = page::whole(made.whole, y);
        if there > 0. {
            window.paint_quad(rounded(x, y, w, h, TILE_RADIUS, inks.tile.opacity(there)));
        }
    }
    for one in &SHAPES {
        let there = page::whole(made.whole, one.y);
        if there > 0. {
            let ink = inks.of(one.tone).opacity(there);
            window.paint_quad(rounded(one.x, one.y, one.w, one.h, one.r, ink));
        }
    }
    for dot in DOTS.iter() {
        let gone = match dot.of {
            Of::Tile => 0.,
            _ => page::whole(made.whole, dot.y),
        };
        if gone >= 1. {
            continue;
        }
        let ink = inks.of(dot.tone);
        let mut round = |x: f32, y: f32, r: f32, ink: Hsla| {
            // The least a dot shows at, so the palest of the mark's tip do in a small window too.
            let r = (r * k).max(0.55) / k;
            window.paint_quad(rounded(x - r, y - r, r * 2., r * 2., r, ink));
        };
        let set = dot.set(made.printed, still);
        // Its place, until it is there.
        if set.is_none_or(|set| set.lit > 0.) {
            round(
                dot.x,
                dot.y,
                (dot.r * 0.5).min(1.1),
                inks.ink.opacity(FAINT),
            );
        }
        if let Some(set) = set {
            let ink = between(ink, inks.live, (set.lit * 1.6).min(1.));
            // They run together as they go: a little larger as the shape comes under them.
            let r = set.r * (1. + 0.25 * gone);
            round(set.x, set.y, r, ink.opacity(set.alpha * (1. - gone)));
        }
    }
}

/// The mark as it is printed whole, its point cobalt.
fn mark(inks: Inks) -> SharedString {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{LOGO_SECTION}{LOGO_BORE}" fill-rule="evenodd" fill="{}"/><circle cx="{}" cy="{}" r="{POINT_RADIUS}" fill="{}"/></svg>"#,
        css(inks.ink),
        BORE.x,
        BORE.y,
        css(inks.live)
    )
    .into()
}

/// The pane's paper with the window open in it, `along` the way from where the window stood, `from`, to all of `pane`:
/// round it the paper still, and in it the page under a paper that goes.
fn open_out(
    pane: Bounds<Pixels>,
    from: Bounds<Pixels>,
    along: f32,
    still: bool,
    inks: Inks,
    window: &mut Window,
) {
    if still {
        window.paint_quad(fill(pane, inks.paper.opacity(1. - along)));
        return;
    }
    let eased = 1. - (1. - along).powi(3);
    let mix = |a: Pixels, b: Pixels| a + (b - a) * eased;
    let open = Bounds::from_corners(
        point(mix(from.left(), pane.left()), mix(from.top(), pane.top())),
        point(
            mix(from.right(), pane.right()),
            mix(from.bottom(), pane.bottom()),
        ),
    );
    let sides = [
        Bounds::from_corners(pane.origin, point(pane.right(), open.top())),
        Bounds::from_corners(point(pane.left(), open.bottom()), pane.bottom_right()),
        Bounds::from_corners(
            point(pane.left(), open.top()),
            point(open.left(), open.bottom()),
        ),
        Bounds::from_corners(
            point(open.right(), open.top()),
            point(pane.right(), open.bottom()),
        ),
    ];
    for side in sides {
        if side.size.width > px(0.) && side.size.height > px(0.) {
            window.paint_quad(fill(side, inks.paper));
        }
    }
    window.paint_quad(quad(
        open,
        px(CORNER * (1. - eased)),
        inks.paper
            .opacity(1. - ((along - DRAWING_GONE) / 0.45).clamp(0., 1.)),
        px(1.),
        inks.line.opacity(1. - eased),
        BorderStyle::Solid,
    ));
}

/// The words under the drawing: what is happening, that it happens once, and how much of it is here.
fn said(stands: &Stands) -> (&'static str, String) {
    let said = &words().app.projects.page_view.engine.coming;
    let (title, first, much) = match stands.coming {
        Coming::Getting { got, total } => {
            let mb = |bytes: u64| (bytes as f64 / 1e6).floor();
            let much = (got > 0).then(|| said.of(mb(got), mb(total)));
            let first = match (stands.stalled, stands.again) {
                (true, _) => said.stalled,
                (_, true) => said.again,
                _ => said.once,
            };
            (said.title, first, much)
        }
        Coming::Checking => (said.setting_up, said.once, None),
        Coming::Unpacking { .. } => {
            let percent = f64::from(((stands.coming.along() - 1.) * 100.).floor());
            (said.setting_up, said.once, Some(said.percent(percent)))
        }
    };
    let line = match much {
        Some(much) => format!("{first} · {much}"),
        None => first.to_owned(),
    };
    (title, line)
}

/// What a screen reader hears as it goes: each quarter of what is happening, and what holds it up.
fn heard(stands: &Stands) -> SharedString {
    let coming = &words().app.projects.page_view.engine.coming;
    let (title, _) = said(stands);
    if stands.stalled {
        return format!("{title}. {}", coming.stalled).into();
    }
    let along = stands.coming.along();
    let share = match stands.coming {
        Coming::Unpacking { .. } => along - 1.,
        Coming::Checking => 0.,
        Coming::Getting { .. } => along,
    };
    match (share * 4.).floor() * 25. {
        quarter if quarter >= 25. => {
            format!("{title}. {}", coming.percent(f64::from(quarter))).into()
        }
        _ => title.into(),
    }
}

/// Why it isn't here: the sign, what happened and what can be done.
fn why(away: Away) -> (IconName, &'static str, &'static str) {
    let said = &words().app.projects.page_view.engine.away;
    match away {
        Away::Network => (IconName::Offline, said.network.title, said.network.line),
        Away::Damaged => (IconName::Problem, said.checksum.title, said.checksum.line),
        Away::Disk => (IconName::Archive, said.disk.title, said.disk.line),
        Away::Start => (IconName::Globe, said.start.title, said.start.line),
        Away::Unsupported => (
            IconName::Computer,
            said.unsupported.title,
            said.unsupported.line,
        ),
    }
}

impl RenderOnce for EngineScene {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // Drawn alone as it moves: the window round it isn't, however long the download takes.
        let from = (self.shows, self.again.is_some(), self.outside.is_some());
        kept((self.id.clone(), "scene"), from, move |window, cx| {
            self.clone().draw(window, cx)
        })
    }
}

impl EngineScene {
    fn draw(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme().tokens;
        let still = cx.reduce_motion();
        let now = cx.background_executor().now();
        let inks = Inks {
            ink: colour(theme.ink_fill),
            quiet: colour(theme.t_3),
            live: colour(theme.live),
            line: colour(theme.line_2),
            paper: colour(theme.paper),
            tile: colour(theme.n_2),
        };
        let id = self.id.clone();
        // Its next frame: read here, so what it tells has this drawn again, and nothing round it.
        // Held in the state and not the state itself, whose own notice would draw the view it is in.
        let next = window
            .use_keyed_state((id.clone(), "next"), cx, |_, cx| {
                cx.new(|_| None::<Task<()>>)
            })
            .read(cx)
            .clone();
        let _ = next.read(cx);
        // How far it had come as last drawn, for where it stops there.
        let before = self.reached;
        let reached = window
            .use_keyed_state((id.clone(), "reached"), cx, |_, _| {
                Rc::new(Cell::new(before))
            })
            .read(cx)
            .clone();
        // Where its window stands, for it to open out from there.
        let stood = window
            .use_keyed_state((id.clone(), "stood"), cx, |_, _| {
                Rc::new(Cell::new(Bounds::<Pixels>::default()))
            })
            .read(cx)
            .clone();
        let (made, strength, opening) = match self.shows {
            Shows::Coming(stands) => {
                let along = stands.pace.at(now);
                reached.set(along);
                if !stands.pace.rests(now) {
                    // By a timer, not the display's frames: it is drawn a few times a second where the download is slow,
                    // and nothing wakes between.
                    let every = page::every(stands.pace.speed(), loops::pace(window));
                    let redraws = next.downgrade();
                    let task = cx.spawn(async move |cx| {
                        cx.background_executor().timer(every).await;
                        let _ = redraws.update(cx, |_, cx| cx.notify());
                    });
                    next.update(cx, |next, _| *next = Some(task));
                }
                (Made::at(along), 1., None)
            }
            Shows::Opening(along) => (
                Made {
                    printed: 1.,
                    whole: 1.,
                },
                (1. - along / DRAWING_GONE).max(0.),
                Some(along),
            ),
            Shows::Away(_) => (Made::at(reached.get()), PALE, None),
        };
        let lies = made.whole > 0.35 || !matches!(self.shows, Shows::Coming(_));
        // Lain down, it is there no more, its grain with it.
        let sunk = window
            .use_keyed_state((id.clone(), "sunk"), cx, |_, _| false)
            .clone();
        let light = (!lies || !*sunk.read(cx)).then(|| {
            if !lies && *sunk.read(cx) {
                sunk.update(cx, |sunk, _| *sunk = false);
            }
            let redraws = next.downgrade();
            Light::new((id.clone(), "light"))
                .height(0.74)
                .sink(lies)
                .on_sunk(move |_, cx| {
                    sunk.update(cx, |sunk, _| *sunk = true);
                    let _ = redraws.update(cx, |_, cx| cx.notify());
                })
        });
        // How much room the pane has, as last laid out, so the words always have theirs.
        let room = window
            .use_keyed_state((id.clone(), "room"), cx, |_, _| {
                Rc::new(Cell::new(None::<Pixels>))
            })
            .read(cx)
            .clone();
        let wide = room.get().map_or(WIDE, |high| {
            ((f32::from(high) - WORDS_HIGH) * WIDE / TALL).min(WIDE)
        });

        let places = stood.clone();
        let drawn = canvas(
            move |bounds, _, _| places.set(bounds),
            move |bounds, (), window, _| paint(bounds, made, strength, still, inks, window),
        )
        .absolute()
        .size_full();
        // What the window's corners and edges are drawn at, whatever its size.
        let card = div()
            .absolute()
            .inset_0()
            .rounded(px(CORNER))
            .bg(inks.paper)
            .shadow(shadows(theme.lift_pop))
            .border_1()
            .border_color(inks.line);
        let mark_whole = page::whole(made.whole, page::MARK.1);
        let mark = (mark_whole > 0.).then(|| {
            let (left, top) = page::on_page(0., 0.);
            let side = 24. * MARK_SCALE;
            div()
                .absolute()
                .left(relative(left / WIDE))
                .top(relative((top + BAR) / TALL))
                .w(relative(side / WIDE))
                .h(relative(side / TALL))
                .opacity(mark_whole * strength)
                .child(Picture::new(mark(inks)))
        });
        let sign = match self.shows {
            Shows::Away(away) => Some(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(56.))
                            .rounded(px(28.))
                            .bg(inks.paper)
                            .border_1()
                            .border_color(inks.line)
                            .shadow(shadows(theme.lift_2))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(colour(theme.t_2))
                            .child(Icon::new(why(away).0).size(24.)),
                    ),
            ),
            _ => None,
        };
        let drawing = div()
            .relative()
            .w_full()
            .max_w(px(wide.max(0.)))
            .aspect_ratio(WIDE / TALL)
            .when(opening.is_none(), |one| {
                one.child(card).child(
                    // The light, at the page's foot, inside its corners.
                    div()
                        .absolute()
                        .left(px(1.))
                        .right(px(1.))
                        .bottom(px(1.))
                        .h(relative((HIGH - 1.) / TALL))
                        .rounded_b(px(CORNER - 1.))
                        .overflow_hidden()
                        .children(light),
                )
            })
            .child(drawn)
            .children(mark)
            .children(sign);

        let (title, line) = match &self.shows {
            Shows::Coming(stands) => {
                let (title, line) = said(stands);
                (title, SharedString::from(line))
            }
            Shows::Opening(_) => (
                words().app.projects.page_view.engine.coming.setting_up,
                words().app.projects.page_view.engine.coming.once.into(),
            ),
            Shows::Away(away) => {
                let (_, title, line) = why(*away);
                (title, line.into())
            }
        };
        let page_view = &words().app.projects.page_view;
        let again = (self
            .again
            .filter(|_| matches!(self.shows, Shows::Away(why) if why != Away::Unsupported)))
        .map(|again| {
            Button::new((id.clone(), "again"), page_view.try_again)
                .size(ButtonSize::Small)
                .on_click(move |_, window, cx| again(window, cx))
                .into_any_element()
        });
        let outside = (self.outside.filter(|_| {
            matches!(
                self.shows,
                Shows::Away(Away::Unsupported | Away::Start | Away::Disk)
            )
        }))
        .map(|outside| {
            Button::new((id.clone(), "outside"), page_view.outside)
                .size(ButtonSize::Small)
                .when(again.is_some(), |one| one.variant(ButtonVariant::Quiet))
                .on_click(move |_, window, cx| outside(window, cx))
                .into_any_element()
        });
        let acts: Vec<AnyElement> = again.into_iter().chain(outside).collect();
        let words = div()
            .opacity(strength_of_words(&self.shows))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .child(
                div()
                    .id((id.clone(), "title"))
                    .role(Role::Label)
                    .aria_value(title)
                    .text_size(px(15.))
                    .line_height(px(21.))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(colour(theme.t_1))
                    .child(title)
                    .observe(),
            )
            .child(
                div()
                    .id((id.clone(), "line"))
                    .role(Role::Label)
                    .aria_value(line.clone())
                    .mt(px(4.))
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    // Each figure is as wide as the next, so the line stands still as they change.
                    .font_features(fonts::features(false, true))
                    .text_color(colour(theme.t_3))
                    .child(line)
                    .observe(),
            )
            .when(!acts.is_empty(), |one| {
                one.child(
                    div()
                        .mt(px(16.))
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.))
                        .children(acts),
                )
            });

        let mut scene = div().id(id.clone()).absolute().inset_0().overflow_hidden();
        // What the page's window opens out over.
        scene = match opening {
            None => scene.bg(inks.paper),
            Some(along) => scene.child(
                canvas(
                    |_, _, _| (),
                    move |pane, (), window, _| {
                        open_out(pane, stood.get(), along, still, inks, window);
                    },
                )
                .absolute()
                .size_full(),
            ),
        };
        let centred = div()
            .relative()
            .size_full()
            .min_h_0()
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(26.))
            // A little above the middle, where the eye looks for it.
            .pb(px(56.))
            .when(wide >= LEAST_WIDE, |one| one.child(drawing))
            .child(words);
        let redraws = next.downgrade();
        let measured = canvas(
            move |bounds, _, cx| {
                if room.replace(Some(bounds.size.height)) != Some(bounds.size.height) {
                    let _ = redraws.update(cx, |_, cx| cx.notify());
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_full();
        let scene = scene.child(measured).child(centred);
        match &self.shows {
            Shows::Coming(stands) => {
                let along = stands.coming.along();
                let share = if along > 1. { along - 1. } else { along };
                scene
                    .child(aria::says((id.clone(), "heard"), heard(stands)))
                    .role(Role::ProgressIndicator)
                    .aria_label(title)
                    // By tenths: a value that changes at each percent is read out at each.
                    .aria_numeric_value(f64::from((share * 10.).floor() * 10.))
                    .aria_min_numeric_value(0.)
                    .aria_max_numeric_value(100.)
                    .observe()
                    .into_any_element()
            }
            Shows::Away(_) => scene
                .child(aria::says(
                    (id.clone(), "heard"),
                    format!("{title}. {line}", line = why_line(&self.shows)),
                ))
                .into_any_element(),
            Shows::Opening(_) => scene.into_any_element(),
        }
    }
}

fn why_line(shows: &Shows) -> &'static str {
    match shows {
        Shows::Away(away) => why(*away).2,
        _ => "",
    }
}

fn strength_of_words(shows: &Shows) -> f32 {
    match shows {
        Shows::Opening(along) => (1. - along * 4.).max(0.),
        _ => 1.,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use althar_kit::engine::Pace;
    use gpui_kit::{VisualTestContext, accesskit};

    use super::*;
    use crate::harness::{app, click, nodes, open};

    const TOTAL: u64 = 126_400_000;

    fn getting(got: u64, now: Instant) -> Stands {
        let coming = Coming::Getting { got, total: TOTAL };
        Stands {
            coming,
            pace: Pace::new(coming.along(), now),
            stalled: false,
            again: false,
        }
    }

    fn values(role: accesskit::Role, cx: &mut VisualTestContext) -> Vec<String> {
        (nodes(cx).into_iter())
            .filter(|node| node.node.role() == role)
            .filter_map(|node| node.node.value().map(str::to_owned))
            .collect()
    }

    /// Each reason it isn't there says its own words and offers what can work: never to try again where that can't.
    #[test]
    fn each_failure_says_what_happened_and_offers_what_can_work() {
        let offers = [
            (Away::Network, vec!["Try again"]),
            (Away::Damaged, vec!["Try again"]),
            (Away::Disk, vec!["Try again", "Open in your browser"]),
            (Away::Start, vec!["Try again", "Open in your browser"]),
            (Away::Unsupported, vec!["Open in your browser"]),
        ];
        let mut signs = Vec::new();
        for (away, wanted) in offers {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                EngineScene::away("engine", away)
                    .on_again(|_, _| ())
                    .on_outside(|_, _| ())
                    .into_any_element()
            });
            let buttons: Vec<String> = (nodes(cx).into_iter())
                .filter(|node| node.node.role() == accesskit::Role::Button)
                .filter_map(|node| node.node.label().map(str::to_owned))
                .collect();
            assert_eq!(buttons, wanted, "{away:?}");
            let (sign, title, line) = why(away);
            let said = values(accesskit::Role::Label, cx);
            assert!(said.iter().any(|one| one == title) && said.iter().any(|one| one == line));
            assert!(!signs.contains(&sign), "{away:?} has a sign of its own");
            signs.push(sign);
        }
    }

    #[test]
    fn try_again_asks_again() {
        let asked = Rc::new(Cell::new(0));
        let asks = asked.clone();
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let asks = asks.clone();
            EngineScene::away("engine", Away::Network)
                .on_again(move |_, _| asks.set(asks.get() + 1))
                .into_any_element()
        });
        let button = (nodes(cx).into_iter())
            .find(|node| node.node.label() == Some("Try again"))
            .expect("the button");
        click(button.bounds.center(), cx);
        assert_eq!(asked.get(), 1);
    }

    /// A screen reader is told each quarter, not each percent, and what holds it up.
    #[test]
    fn it_is_told_at_each_quarter() {
        let now = Instant::now();
        let at = |percent: u64| heard(&getting(TOTAL / 100 * percent, now));
        assert_eq!(at(3), "Getting Althar’s browser");
        assert_eq!(at(3), at(24));
        assert_eq!(at(26), "Getting Althar’s browser. 25%");
        assert_eq!(at(26), at(49));
        let mut stalled = getting(TOTAL / 2, now);
        stalled.stalled = true;
        assert_eq!(
            heard(&stalled),
            "Getting Althar’s browser. Waiting for the network"
        );
    }

    #[test]
    fn its_line_says_how_much_is_here_and_what_it_waits_for() {
        let now = Instant::now();
        assert_eq!(said(&getting(0, now)).1, "Only the first time");
        let mut some = getting(14_000_000, now);
        assert_eq!(said(&some).1, "Only the first time · 14 of 126 MB");
        some.again = true;
        assert_eq!(
            said(&some).1,
            "It arrived damaged, so it’s coming again · 14 of 126 MB"
        );
        some.coming = Coming::Unpacking {
            done: TOTAL / 2,
            total: TOTAL,
        };
        assert_eq!(
            said(&some),
            (
                "Setting up Althar’s browser",
                "Only the first time · 50%".into()
            )
        );
    }

    /// A window with the scene in it, which counts how often it is drawn.
    struct Holder {
        drawn: usize,
        stands: Stands,
    }

    impl gpui_kit::Render for Holder {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            div()
                .size_full()
                .child(EngineScene::coming("engine", self.stands))
        }
    }

    /// The window's own view, which is drawn in every frame.
    struct Shown(gpui_kit::Entity<Holder>);

    impl gpui_kit::Render for Shown {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            self.0.clone().kept()
        }
    }

    /// It is drawn again as it moves, alone; and, come to where it was told, no more.
    #[test]
    fn it_moves_without_what_is_round_it_and_rests_where_it_was_told() {
        let mut app = app();
        // The light stands: its drift has no scene to move it here.
        app.update(|cx| cx.set_reduce_motion(true));
        let (shown, cx) = app.add_window_view(|_, cx| {
            let stands = getting(0, cx.background_executor().now());
            Shown(cx.new(|_| Holder { drawn: 0, stands }))
        });
        let holder = shown.read_with(cx, |shown, _| shown.0.clone());
        let frames = |many: usize, cx: &mut VisualTestContext| {
            for _ in 0..many {
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
                cx.update(|window, cx| window.simulate_next_frame(cx));
            }
        };
        frames(200, cx);
        holder.update(cx, |holder, cx| {
            holder.stands.pace.tell(0.5, cx.background_executor().now());
            holder.drawn = 0;
            cx.notify();
        });
        frames(2, cx);
        let on = holder.read_with(cx, |holder, _| holder.stands);
        let moving = cx.update(|window, _| window.kept_counts().0);
        frames(100, cx);
        let half = cx.update(|window, _| window.kept_counts().0);
        assert!(half > moving + 20, "it moves: {}", half - moving);
        frames(300, cx);
        let now = cx.update(|_, cx| cx.background_executor().now());
        assert!(on.pace.rests(now));
        let rests = cx.update(|window, _| window.kept_counts().0);
        frames(100, cx);
        assert_eq!(cx.update(|window, _| window.kept_counts().0), rests);
        let drawn = holder.read_with(cx, |holder, _| holder.drawn);
        assert_eq!(drawn, 1, "what holds it isn't drawn for it");
    }
}
