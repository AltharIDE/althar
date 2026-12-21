//! `primitives/Segmented`: a few choices side by side, one of them on (Radix's `RadioGroup`, horizontal, looping).
//!
//! One stop in the tab order, the chosen option (or the first); the arrows move and choose, passing over the
//! disabled, and go round; Home and End go to either end without choosing; Space chooses; Enter does nothing. The
//! selection is one piece behind the options, which slides to the chosen one over `--slide` on `--ease-slide` only
//! when the person chose, and with less motion not at all; a first drawing, a value that arrives or a change of size
//! simply places it. An option may carry a dot (something new there, something waiting on you, work in motion), which
//! grows in as its room opens beside the label and shrinks away as it closes; one there as the switch is first drawn
//! is simply there.

use std::{cell::Cell, rc::Rc, time::Instant};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, KeyUpEvent, ParentElement, Pixels, Refineable, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, canvas,
    div, fill, point, prelude::FluentBuilder as _, px, size,
};
use serde::Deserialize;

use crate::primitives::handlers::{Make, On};
use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{
        FOCUS_OFFSET, Pointer, eased_number_over, eased_over, focus_handle, focus_ring, shadows,
    },
    forced::{self, Kind},
    foundations::{Icon, IconName},
    motion::scaled,
    observe::Observe,
    primitives::{
        Kbd, Tooltip, control_name,
        overlay::{OpenWith, Opening},
        roving::{Orientation, Roving},
    },
    theme::colour,
};

/// A dot after an option's label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Dot {
    /// Something new there.
    New,
    /// Something there waits on you: violet.
    Yours,
    /// Work there in motion: cobalt.
    Live,
}

/// A tooltip on an option: more of its name, and a shortcut it doesn't show.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct OptionTip {
    pub label: SharedString,
    #[serde(default)]
    pub kbd: Option<SharedString>,
}

/// One of the choices.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentedOption {
    pub value: SharedString,
    pub label: SharedString,
    /// Drawn in place of the label, which stays its name.
    #[serde(default)]
    pub icon: Option<IconName>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub kbd: Option<SharedString>,
    #[serde(default)]
    pub tooltip: Option<OptionTip>,
    #[serde(default)]
    pub dot: Option<Dot>,
    /// What the dot means, for assistive technology.
    #[serde(default)]
    pub dot_label: Option<SharedString>,
}

impl SegmentedOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> SegmentedOption {
        SegmentedOption {
            value: value.into(),
            label: label.into(),
            icon: None,
            disabled: false,
            kbd: None,
            tooltip: None,
            dot: None,
            dot_label: None,
        }
    }
}

/// What a story's JSON gives a segmented control, beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SegmentedProps {
    /// What is being chosen.
    pub label: Option<SharedString>,
    pub options: Vec<SegmentedOption>,
    /// The one on; `None` for none yet.
    pub value: Option<SharedString>,
}

type OnChange = On<SharedString>;

/// A few choices side by side, one of them on: `Segmented::new("view", options, Some("board".into()))`.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    props: SegmentedProps,
    on_change: Option<OnChange>,
    /// An option's padding on either side, where a consumer's module sets its own (`.efforts [role='radio']`).
    inline_padding: f32,
    style: StyleRefinement,
}

impl Segmented {
    pub fn new(
        id: impl Into<ElementId>,
        options: Vec<SegmentedOption>,
        value: Option<SharedString>,
    ) -> Segmented {
        Segmented {
            id: id.into(),
            props: SegmentedProps {
                label: None,
                options,
                value,
            },
            on_change: None,
            inline_padding: 9.,
            style: StyleRefinement::default(),
        }
    }

    /// An option's padding on either side in place of its own 9 px, as a consumer's module sets it on the options.
    pub fn option_padding(mut self, inline: f32) -> Segmented {
        self.inline_padding = inline;
        self
    }

    pub fn props(mut self, props: SegmentedProps) -> Segmented {
        self.props = props;
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Segmented {
        self.props.label = Some(label.into());
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Segmented {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl Styled for Segmented {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A slide of the selection under way: from and to, as (left, width) in the group, and since when.
type Sliding = ((f32, f32), (f32, f32), Instant);

/// What the switch keeps across frames.
#[derive(Default)]
struct SegmentedKept {
    /// The person chose: the next move of the selection slides.
    chose: bool,
    /// The selection is sliding: the options' words change colour with it.
    sliding: bool,
    /// Where the selection was drawn last.
    at: Option<(f32, f32)>,
    moving: Option<Sliding>,
}

impl SegmentedKept {
    /// Where the selection is drawn now, going to `to`, which it slides to if the person chose.
    fn draw(&mut self, to: (f32, f32), now: Instant, reduced: bool) -> ((f32, f32), bool) {
        let chose = std::mem::take(&mut self.chose);
        let going = self.moving.map_or(self.at, |(_, to, _)| Some(to));
        if going != Some(to) {
            match (self.at, chose && !reduced) {
                (Some(from), true) => {
                    self.moving = Some((from, to, now));
                    self.sliding = true;
                }
                _ => {
                    self.moving = None;
                    self.sliding = false;
                }
            }
        }
        let at = match self.moving {
            Some((from, to, since)) => {
                let elapsed = now.saturating_duration_since(since);
                if elapsed >= tokens::SLIDE {
                    self.moving = None;
                    self.sliding = false;
                    to
                } else {
                    let t = tokens::EASE_SLIDE
                        .sample(elapsed.as_secs_f32() / tokens::SLIDE.as_secs_f32());
                    (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
                }
            }
            None => to,
        };
        self.at = Some(at);
        (at, self.moving.is_some())
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let theme = cx.theme().tokens;
        let kept = window.use_keyed_state((id.clone(), "segmented"), cx, |_, _| {
            SegmentedKept::default()
        });
        let options = self.props.options;
        let value = self.props.value;
        let focuses: Vec<FocusHandle> = options
            .iter()
            .map(|option| {
                focus_handle(
                    &(id.clone(), format!("option-{}", option.value)).into(),
                    window,
                    cx,
                )
            })
            .collect();
        let enabled: Vec<usize> = (0..options.len())
            .filter(|index| !options[*index].disabled)
            .collect();
        let checked = value
            .as_ref()
            .and_then(|value| options.iter().position(|option| option.value == *value));
        // One stop in the tab order: the chosen one, or the first that can be.
        let stop = checked
            .filter(|index| !options[*index].disabled)
            .or(enabled.first().copied());
        let sliding = kept.read(cx).sliding;
        let measured: Vec<Rc<Cell<Option<Bounds<Pixels>>>>> =
            options.iter().map(|_| Rc::new(Cell::new(None))).collect();

        let choose: On<usize> = {
            let (kept, on_change) = (kept.clone(), self.on_change.clone());
            let values: Vec<SharedString> =
                options.iter().map(|option| option.value.clone()).collect();
            let current = value.clone();
            Rc::new(move |index, window, cx| {
                if current.as_ref() == Some(&values[index]) {
                    return;
                }
                kept.update(cx, |kept, _| kept.chose = true);
                if let Some(on) = &on_change {
                    on(values[index].clone(), window, cx);
                }
                window.refresh();
            })
        };
        let group = Roving {
            focuses: focuses.clone(),
            enabled,
            choose,
            orientation: Orientation::Horizontal,
        };

        let mut children: Vec<AnyElement> = Vec::new();
        // The selection, behind the options: drawn, as it is painted, where the chosen one was laid out this frame.
        if let Some(checked) = checked {
            let (kept, target) = (kept.clone(), measured[checked].clone());
            let (on, lift) = (colour(theme.segment_on), shadows(theme.lift));
            children.push(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, cx| {
                        let Some(spot) = target.get() else {
                            window.request_animation_frame();
                            return;
                        };
                        let to = (
                            f32::from(spot.origin.x - bounds.origin.x),
                            f32::from(spot.size.width),
                        );
                        let (now, reduced) = (cx.background_executor().now(), cx.reduce_motion());
                        let ((left, width), moving) =
                            kept.update(cx, |kept, _| kept.draw(to, now, reduced));
                        if moving {
                            window.request_animation_frame();
                        }
                        let spot = Bounds::new(
                            point(bounds.origin.x + px(left), bounds.origin.y + px(2.)),
                            size(px(width), px(26.)),
                        );
                        window.paint_drop_shadows(spot, px(6.).into(), &lift);
                        window.paint_quad(fill(spot, on).corner_radii(px(6.)));
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .into_any_element(),
            );
        }

        for (index, option) in options.into_iter().enumerate() {
            let tip = option.tooltip.clone();
            let part = Part {
                id: (id.clone(), format!("option-{}", option.value)).into(),
                index,
                option,
                focus: focuses[index].clone(),
                checked: checked == Some(index),
                tab_stop: stop == Some(index),
                sliding,
                group: group.clone(),
                measure: measured[index].clone(),
                inline_padding: self.inline_padding,
            };
            match tip {
                None => children.push(part.make(None, window, cx)),
                Some(tip) => {
                    let tip_id: ElementId = (id.clone(), format!("tip-{index}")).into();
                    let opener = OpenWith(Box::new(move |opening: Opening| {
                        (
                            Made(Box::new(move |window, cx| {
                                part.make(Some(opening), window, cx)
                            }))
                            .into_any_element(),
                            true,
                        )
                    }));
                    let mut tooltip =
                        Tooltip::new(tip_id, opener, tip.label).focus(&focuses[index]);
                    if let Some(kbd) = tip.kbd {
                        tooltip = tooltip.kbd(kbd);
                    }
                    children.push(tooltip.into_any_element());
                }
            }
        }

        let (name, description) = control_name(self.props.label.clone());
        let mut group = div()
            .id(id.clone())
            .role(Role::RadioGroup)
            // Its own label, or the row's round it, as `useControlName` names it.
            .when_some(name, |group, label| group.aria_label(label))
            .when_some(description, |group, note| group.aria_description(note))
            .relative()
            .flex()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .bg(colour(theme.segment_track))
            .children(children);
        group.style().refine(&self.style);
        group.observe()
    }
}

/// One option, as it is made.
struct Part {
    id: ElementId,
    index: usize,
    option: SegmentedOption,
    focus: FocusHandle,
    checked: bool,
    tab_stop: bool,
    sliding: bool,
    group: Roving,
    measure: Rc<Cell<Option<Bounds<Pixels>>>>,
    inline_padding: f32,
}

impl Part {
    /// Makes it, described as a tooltip round it says.
    fn make(self, opening: Option<Opening>, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme().tokens;
        let (id, option, index) = (self.id, self.option, self.index);
        let (checked, disabled) = (self.checked, option.disabled);
        let forced = forced::take(Kind::new("button").role("radio").attr(
            "aria-checked",
            match checked {
                true => "true",
                false => "false",
            },
        ));
        let pointer = Pointer::read(&id, &self.focus, forced, window, cx);
        let ink = match (disabled, checked, pointer.hovered) {
            (true, _, _) => theme.t_4,
            (false, true, _) | (false, false, true) => theme.t_1,
            (false, false, false) => theme.t_3,
        };
        // Moving, the words change colour in time with the slide.
        let (duration, easing) = match self.sliding {
            true => (tokens::SLIDE, tokens::EASE_OUT),
            false => (tokens::FAST, tokens::EASE),
        };
        let ink = eased_over(
            (id.clone(), "ink"),
            colour(ink),
            duration,
            easing,
            window,
            cx,
        );
        let pressed = pointer.held && !disabled;
        let background = eased_over(
            (id.clone(), "background"),
            match pressed {
                true => colour(theme.pressed_paper),
                false => Hsla::transparent_black(),
            },
            duration,
            easing,
            window,
            cx,
        );
        let name = named(&option);
        let handle = self.focus.clone().tab_stop(self.tab_stop && !disabled);
        let part = div()
            .id(id.clone())
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_toggled(match checked {
                true => accesskit::Toggled::True,
                false => accesskit::Toggled::False,
            })
            .when_some(
                opening.and_then(|opening| opening.description),
                |part, description| part.aria_description(description),
            )
            .track_focus(&handle)
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .min_w(px(0.))
            .h(px(26.))
            .rounded(px(6.))
            .text_size(px(11.5))
            .text_color(ink)
            .bg(background)
            .whitespace_nowrap()
            .when(checked, |part| part.font_weight(gpui_kit::FontWeight(550.)))
            .map(|part| match option.icon {
                Some(icon) => part.flex_none().w(px(30.)).child(Icon::new(icon).size(14.)),
                // `flex: 1 1 auto`: each as wide as its words, and the room left shared out evenly.
                None => part
                    .flex_auto()
                    .px(px(self.inline_padding))
                    .child(option.label.clone()),
            })
            .child(DotSlot {
                id: (id.clone(), "dot").into(),
                dot: option.dot,
            })
            .when_some(option.kbd.clone(), |part, kbd| {
                // The chosen one's key: on dark a step brighter, to read on the lighter choice.
                let ink = match checked {
                    true => theme.kbd_ink_chosen(),
                    false => theme.kbd_ink(),
                };
                part.child(Kbd::new(kbd).mr(px(-3.)).text_color(colour(ink)))
            })
            .when(pointer.focus_visible, |part| {
                part.child(focus_ring(6., FOCUS_OFFSET, cx))
            });
        let part = match disabled {
            true => part,
            false => {
                let (group_click, group_key, group_space) =
                    (self.group.clone(), self.group.clone(), self.group);
                Pointer::track(&id, part, window, cx)
                    .on_click(move |event: &ClickEvent, window, cx| {
                        if !matches!(event, ClickEvent::Keyboard(_)) {
                            (group_click.choose)(index, window, cx);
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        group_key.key(index, event, window, cx)
                    })
                    .on_key_up(move |event: &KeyUpEvent, window, cx| {
                        let key = &event.keystroke;
                        if key.key == "space" && !key.modifiers.modified() {
                            (group_space.choose)(index, window, cx);
                            window.prevent_default();
                        }
                    })
            }
        };
        Measure {
            child: part
                .aria(Aria {
                    disabled,
                    ..Aria::default()
                })
                .observe()
                .into_any_element(),
            into: self.measure,
        }
        .into_any_element()
    }
}

/// An option's name, as a browser reads it from what the option holds: its label, the dot's meaning after a comma, and
/// its shortcut, each a word apart (`"Talk , new messages ⌘1"`).
fn named(option: &SegmentedOption) -> SharedString {
    let mut name = option.label.to_string();
    if let Some(dot) = &option.dot_label {
        name.push_str(&format!(" , {dot}"));
    }
    if let Some(kbd) = &option.kbd {
        name.push_str(&format!(" {kbd}"));
    }
    name.into()
}

/// A part made as it is laid out, once what is round it has said what it needs to.
#[derive(IntoElement)]
struct Made(Make);

impl RenderOnce for Made {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

/// An option, its box kept as it is laid out, for the selection behind it.
struct Measure {
    child: AnyElement,
    into: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl gpui_kit::Element for Measure {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui_kit::LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.into.set(Some(bounds));
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// An option's dot, its room opening as it comes and closing as it goes.
#[derive(IntoElement)]
struct DotSlot {
    id: ElementId,
    dot: Option<Dot>,
}

impl RenderOnce for DotSlot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        // A dot of a kind shows as that kind; one gone keeps the last kind while it leaves.
        let last = window.use_keyed_state((self.id.clone(), "kind"), cx, |_, _| self.dot);
        if let Some(dot) = self.dot
            && *last.read(cx) != Some(dot)
        {
            last.update(cx, |last, _| *last = Some(dot));
        }
        let shown = *last.read(cx);
        let target = if self.dot.is_some() { 1. } else { 0. };
        // Drawn with the switch, a dot is simply there: the first value is the target at once.
        let openness = eased_number_over(
            (self.id.clone(), "open"),
            target,
            tokens::SLIDE,
            tokens::EASE_OUT,
            window,
            cx,
        );
        let Some(kind) = shown.filter(|_| openness > 0. || self.dot.is_some()) else {
            // No dot is nothing in the option's row, as the web renders none: out of flow, so it takes no gap.
            return div().absolute().into_any_element();
        };
        let ink = match kind {
            Dot::New => theme.t_3,
            Dot::Yours => theme.signal,
            Dot::Live => theme.live,
        };
        let ink = eased_over(
            (self.id.clone(), "ink"),
            colour(ink),
            tokens::ENTER,
            tokens::EASE_OUT,
            window,
            cx,
        );
        // With less motion its room doesn't open or close, and it doesn't grow: it only fades.
        let reduced = cx.reduce_motion();
        let room = if reduced { target } else { openness };
        let scale = if reduced { 1. } else { 0.5 + 0.5 * openness };
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(5. * room))
            .h(px(5.))
            .ml(px(-7. * (1. - room)))
            .child(scaled(
                div()
                    .size(px(5.))
                    .flex_none()
                    .rounded(px(99.))
                    .bg(ink)
                    .opacity(openness),
                scale,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use althar_tokens as tokens;

    use super::{SegmentedKept, SegmentedOption, named};

    /// Named as the web's are, from what each holds: `"Talk , new messages ⌘1"`, `"Home ⌘3"`.
    #[test]
    fn an_option_is_named_by_what_it_holds() {
        let mut talk = SegmentedOption::new("talk", "Talk");
        talk.dot_label = Some("new messages".into());
        talk.kbd = Some("⌘1".into());
        assert_eq!(named(&talk), "Talk , new messages ⌘1");
        let mut home = SegmentedOption::new("home", "Home");
        home.kbd = Some("⌘3".into());
        assert_eq!(named(&home), "Home ⌘3");
        assert_eq!(named(&SegmentedOption::new("low", "Low")), "Low");
    }

    #[test]
    fn the_selection_slides_only_when_the_person_chose() {
        let start = Instant::now();
        let mut kept = SegmentedKept::default();
        // Placed at first, and placed again when the value arrives from elsewhere.
        assert_eq!(kept.draw((2., 60.), start, false), ((2., 60.), false));
        assert_eq!(kept.draw((64., 40.), start, false), ((64., 40.), false));
        // Chosen: it slides from where it was, and lands.
        kept.chose = true;
        let (at, moving) = kept.draw((2., 60.), start, false);
        assert_eq!(at, (64., 40.));
        assert!(moving && kept.sliding);
        let (partway, _) = kept.draw((2., 60.), start + tokens::SLIDE / 2, false);
        assert!(2. < partway.0 && partway.0 < 64.);
        assert_eq!(
            kept.draw((2., 60.), start + tokens::SLIDE, false),
            ((2., 60.), false)
        );
        assert!(!kept.sliding);
        // With less motion a choice is placed at once.
        kept.chose = true;
        assert_eq!(
            kept.draw((64., 40.), start + Duration::from_secs(1), true),
            ((64., 40.), false)
        );
    }
}
