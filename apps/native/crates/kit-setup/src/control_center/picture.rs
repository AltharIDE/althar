//! A module that is a picture ([`ControlPicture`]), and the Dock the app's icon will be seen in ([`DockPreview`]).

use std::{rc::Rc, time::Instant};

use althar_kit::{
    ActiveTheme,
    control::{FOCUS_OFFSET, edge, focus_ring, shadows},
    forced::{self, Forced, Kind},
    motion::{Transform, moved, now, scaled},
    observe::Observe,
    primitives::{ClickHandler, Pressable},
    theme::colour,
};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, IntoElement, ParentElement, Refineable,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, div, linear_gradient,
    prelude::FluentBuilder as _, px, relative,
};

use super::{
    modules::{ControlPlace, Span, module_look, placed, sheet},
    remembered,
};

/// How long the picture's pop runs, on `--ease-fold`.
const POP: std::time::Duration = std::time::Duration::from_millis(360);

/// When a keyed thing last changed, kept across frames: what it is and since when, `None` while it hasn't.
struct Since<T> {
    was: T,
    since: Option<Instant>,
    times: usize,
}

/// Since when `key` has been what it is: from its first showing where `from_start`, as a CSS animation runs as its
/// element appears; otherwise from its first change. With how many changes it has had.
fn since<T: PartialEq + Clone + 'static>(
    id: impl Into<ElementId>,
    key: &T,
    from_start: bool,
    window: &mut Window,
    cx: &mut App,
) -> (Option<Instant>, usize) {
    let now = now(cx);
    let state = window.use_keyed_state(id, cx, |_, _| Since {
        was: key.clone(),
        since: from_start.then_some(now),
        times: 0,
    });
    if &state.read(cx).was != key {
        state.update(cx, |state, _| {
            state.was = key.clone();
            state.since = Some(now);
            state.times += 1;
        });
    }
    let state = state.read(cx);
    (state.since, state.times)
}

/// A module that is a picture, small, over its title and what it shows, with a small pop when that changes (and as it
/// first shows). Opens out when pressed. Its name is its title and what the picture shows.
#[derive(IntoElement)]
pub struct ControlPicture {
    id: ElementId,
    title: SharedString,
    name: SharedString,
    picture: AnyElement,
    place: Option<ControlPlace>,
    on_click: Option<ClickHandler>,
    forced: Forced,
    style: StyleRefinement,
}

impl ControlPicture {
    /// `name` is what the picture shows, under the title: Cobalt, Round the notch. It changes when the picture does.
    /// The picture is small, at its own size and no taller than 36px.
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        name: impl Into<SharedString>,
        picture: impl IntoElement,
    ) -> ControlPicture {
        ControlPicture {
            id: id.into(),
            title: title.into(),
            name: name.into(),
            picture: picture.into_any_element(),
            place: None,
            on_click: None,
            forced: forced::take(Kind::new("button")),
            style: StyleRefinement::default(),
        }
    }

    /// Where it sits in the grid. Without it, across two columns.
    pub fn place(mut self, place: ControlPlace) -> ControlPicture {
        self.place = Some(place);
        self
    }

    /// Opens it out.
    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlPicture {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl Styled for ControlPicture {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlPicture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let theme = cx.theme().tokens;
        // Back from what it opened, focus comes back to it, as to a module.
        let (focus, mark) = remembered(&id, &self.title, window, cx);
        let on_click = self.on_click;
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(
                move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                    mark();
                    if let Some(on) = &on_click {
                        on(event, window, cx);
                    }
                },
            )),
            focus: Some(focus),
            ..Pressable::new(
                id.clone(),
                format!("{} {}", self.title, self.name).into(),
                self.forced,
            )
        }
        .build(window, cx);
        let (background, scale) = module_look(&id, pointer.hovered, pointer.held, window, cx);

        // `@keyframes pop`, from 0.4 and 0.9 over 360ms on `--ease-fold`, run again by a new name (`key={name}`);
        // none with less motion.
        let (popped, _) = since((id.clone(), "pop"), &self.name, true, window, cx);
        let elapsed = popped.map(|popped| now(cx).saturating_duration_since(popped));
        let pop = match elapsed {
            Some(elapsed) if elapsed < POP && !cx.reduce_motion() => {
                window.request_animation_frame();
                let progress = tokens::EASE_FOLD.sample(elapsed.as_secs_f32() / POP.as_secs_f32());
                Transform {
                    scale: 0.9 + 0.1 * progress,
                    opacity: 0.4 + 0.6 * progress,
                    ..Transform::NONE
                }
            }
            _ => Transform::NONE,
        };

        let mut module = placed(
            sheet(root.relative().flex().flex_col(), background, cx),
            self.place,
            Span::Two,
        )
        .items_center()
        .justify_center()
        .gap(px(1.))
        .pt(px(12.))
        .pb(px(11.))
        .px(px(6.))
        .text_center();
        module.style().refine(&self.style);
        let module = module
            .child(moved(
                div()
                    .flex()
                    .items_center()
                    .h(px(36.))
                    .mb(px(7.))
                    .child(self.picture),
                pop,
            ))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(relative(1.3))
                    .text_color(colour(theme.t_1))
                    .child(self.title),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .line_height(relative(1.3))
                    .text_color(colour(theme.t_3))
                    .child(self.name),
            )
            .when(pointer.focus_visible, |module| {
                module.child(focus_ring(15., FOCUS_OFFSET, cx))
            })
            .observe();
        scaled(module, scale)
    }
}

/// How long the icon's bounce runs.
const BOUNCE: std::time::Duration = std::time::Duration::from_millis(900);

/// `@keyframes bounce`: where the icon is, in its own heights up, at each keyframe, each step between them on
/// `cubic-bezier(0.3, 0, 0.2, 1)` as an animation's timing function eases each.
const BOUNCES: [(f32, f32); 6] = [
    (0., 0.),
    (0.22, -0.38),
    (0.44, 0.),
    (0.62, -0.14),
    (0.8, 0.),
    (1., 0.),
];

const BOUNCE_EASE: tokens::Easing =
    tokens::Easing::CubicBezier(tokens::CubicBezier::new(0.3, 0., 0.2, 1.));

/// Where the bouncing icon is, `share` of the way through its bounce, in its own heights.
pub(crate) fn bounced(share: f32) -> f32 {
    let share = share.clamp(0., 1.);
    for pair in BOUNCES.windows(2) {
        let ((from_at, from), (to_at, to)) = (pair[0], pair[1]);
        if share <= to_at {
            let local = (share - from_at) / (to_at - from_at);
            return from + (to - from) * BOUNCE_EASE.sample(local);
        }
    }
    0.
}

/// The app's icon in a Dock among others drawn plain, on a desk: where it will be seen. It bounces when it changes,
/// not as it first shows. Only a picture: nothing of it is read out.
#[derive(IntoElement)]
pub struct DockPreview {
    id: ElementId,
    name: SharedString,
    picture: AnyElement,
    size: f32,
    style: StyleRefinement,
}

impl DockPreview {
    /// `name` is what is in the Dock, which bounces it when it changes; `picture` is it as the Dock shows it.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        picture: impl IntoElement,
    ) -> DockPreview {
        DockPreview {
            id: id.into(),
            name: name.into(),
            picture: picture.into_any_element(),
            size: 52.,
            style: StyleRefinement::default(),
        }
    }

    /// How large each app in it is, in px.
    pub fn size(mut self, size: f32) -> DockPreview {
        self.size = size;
        self
    }
}

impl Styled for DockPreview {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for DockPreview {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let size = self.size;
        let (bounced_at, bounces) =
            since((self.id.clone(), "bounce"), &self.name, false, window, cx);
        let dy = match bounced_at {
            Some(at) if bounces > 0 && !cx.reduce_motion() => {
                let elapsed = now(cx).saturating_duration_since(at);
                match elapsed < BOUNCE {
                    true => {
                        window.request_animation_frame();
                        bounced(elapsed.as_secs_f32() / BOUNCE.as_secs_f32()) * size
                    }
                    false => 0.,
                }
            }
            _ => 0.,
        };
        // The other apps in it: plain squircles, no one's icon (`.ghost::before`).
        let ghost = |bin: bool| {
            let inset = 0.098;
            let side = size * (1. - 2. * inset);
            div().relative().flex_none().size(px(size)).child(
                div()
                    .absolute()
                    .top(relative(inset))
                    .left(relative(inset))
                    .size(px(side))
                    .rounded(px(side * 0.225))
                    .bg(linear_gradient(
                        180.,
                        gpui_kit::linear_color_stop(colour(theme.paper), 0.),
                        gpui_kit::linear_color_stop(colour(theme.n_4), 1.),
                    ))
                    .shadow(vec![edge(1., colour(theme.line))])
                    .when(bin, |ghost| ghost.opacity(0.6)),
            )
        };
        let mut lift = shadows(theme.frost_ring);
        lift.extend(shadows(theme.lift_2));
        let mut desk = div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(118.))
            .rounded(px(11.))
            .bg(linear_gradient(
                165.,
                gpui_kit::linear_color_stop(colour(theme.n_4), 0.),
                gpui_kit::linear_color_stop(colour(theme.n_5), 1.),
            ))
            .shadow(vec![edge(1., colour(theme.line_2))]);
        desk.style().refine(&self.style);
        desk.child(
            div()
                .flex()
                .items_end()
                .gap(px(4.))
                .px(px(7.))
                .py(px(5.))
                .rounded(px(20.))
                .bg(colour(theme.frost_sheet))
                .shadow(lift)
                .child(ghost(false))
                .child(ghost(false))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .size(px(size))
                        .child(moved(
                            div().size_full().child(self.picture),
                            Transform::by(0., dy),
                        ))
                        .child(
                            div()
                                .absolute()
                                .left(relative(0.5))
                                .bottom(px(-3.))
                                .ml(px(-2.))
                                .size(px(4.))
                                .rounded(px(99.))
                                .bg(colour(theme.t_2)),
                        ),
                )
                .child(ghost(false))
                .child(
                    div()
                        .self_stretch()
                        .w(px(1.))
                        .mx(px(3.))
                        .my(px(6.))
                        .bg(colour(theme.line_2)),
                )
                .child(ghost(true)),
        )
    }
}
