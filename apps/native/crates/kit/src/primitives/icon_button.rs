//! `primitives/IconButton`: a button that shows only a glyph.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, Hsla, IntoElement, ParentElement,
    Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, canvas,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt, HasPopup},
    control::{FOCUS_OFFSET, LINEAR, eased, eased_number, eased_number_over, focus_ring},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    motion::{press_scale, scaled},
    observe::Observe,
    primitives::{
        Align, Placement, Spinner, SpinnerSize, SpinnerTone,
        button::DISABLED_OPACITY,
        pressable::{ClickHandler, Pressable},
        ring,
    },
    slot::{Slottable, Slotted},
    theme::colour,
};

/// What wraps the button to say what it is: its tooltip, given the button and its props.
type Wrap = Box<dyn FnOnce(AnyElement, &IconButtonProps) -> AnyElement>;

/// The ring's radius in a 28-unit box, inside the medium button's edge; its stroke, in the same units.
const RING: f32 = 12.5;
const RING_STROKE: f32 = 1.5;
/// The SVG's `viewBox`: 28 units, drawn at the button's size.
const RING_BOX: f32 = 28.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IconButtonSize {
    Small,
    #[default]
    Medium,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IconButtonTone {
    #[default]
    Default,
    /// The one strong button in a bar, in ink, like send.
    Fill,
    Danger,
}

/// Where an icon button's tooltip opens: `tooltip={false}` for none of its own, where a tooltip or hover card around
/// it says what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum TooltipAt {
    Placed(Placement),
    None(bool),
}

impl Default for TooltipAt {
    fn default() -> TooltipAt {
        TooltipAt::Placed(Placement::Above)
    }
}

impl TooltipAt {
    /// Where it opens, or `None` for no tooltip of its own.
    pub fn placement(self) -> Option<Placement> {
        match self {
            TooltipAt::Placed(placement) => Some(placement),
            TooltipAt::None(_) => None,
        }
    }
}

/// What a story's JSON gives an icon button, beside its handler.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IconButtonProps {
    pub icon: IconName,
    /// Required: an icon alone does not say what the button does. It is the button's name and its tooltip.
    pub label: SharedString,
    /// A shortcut shown in the tooltip; the consumer binds it.
    pub kbd: Option<SharedString>,
    pub tooltip: TooltipAt,
    /// Which of the button's edges the tooltip lines up with: its end, for a button at the end of a row.
    pub tooltip_align: Align,
    /// Its tooltip kept shut, as while it is dragged.
    pub tooltip_shut: bool,
    pub size: IconButtonSize,
    pub tone: IconButtonTone,
    /// Its work is under way: the glyph turns into a spinner, and the button stays pressable.
    pub busy: bool,
    /// How far something it started has come, from 0 to 1: a hairline ring fills round the glyph.
    pub progress: Option<f32>,
    pub disabled: bool,
    /// `aria-pressed`.
    #[serde(rename = "aria-pressed")]
    pub pressed: Option<bool>,
    /// `aria-expanded`.
    #[serde(rename = "aria-expanded")]
    pub expanded: Option<bool>,
}

impl Default for IconButtonProps {
    fn default() -> IconButtonProps {
        IconButtonProps {
            icon: IconName::More,
            label: SharedString::default(),
            kbd: None,
            tooltip: TooltipAt::default(),
            tooltip_align: Align::Start,
            tooltip_shut: false,
            size: IconButtonSize::Medium,
            tone: IconButtonTone::Default,
            busy: false,
            progress: None,
            disabled: false,
            pressed: None,
            expanded: None,
        }
    }
}

/// A button that shows only a glyph: `IconButton::new("dictate", IconName::Mic, "Dictate")`. Its label is its
/// accessible name, and its tooltip on hover or focus. Pressed, it gives to `--scale-press`; busy, its glyph turns
/// into a spinner and it stays pressable; with progress, a hairline ring in cobalt fills round the glyph.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    props: IconButtonProps,
    on_click: Option<ClickHandler>,
    has_popup: Option<HasPopup>,
    tab_index: Option<isize>,
    focus: Option<FocusHandle>,
    /// What wraps it to say what it is, in place of a tooltip of its own: the tooltip, once the kit's is drawn round it.
    tooltip: Option<Wrap>,
    /// What the gallery forces on it, taken as it is made.
    forced: Forced,
    /// What a part wrapping it puts on it ([`Slottable`]).
    slot: Slotted,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl IconButton {
    pub fn new(
        id: impl Into<ElementId>,
        icon: IconName,
        label: impl Into<SharedString>,
    ) -> IconButton {
        let label = label.into();
        IconButton {
            id: id.into(),
            forced: forced::take(Kind::new("button").attr("aria-label", &label)),
            props: IconButtonProps {
                icon,
                label,
                ..IconButtonProps::default()
            },
            on_click: None,
            has_popup: None,
            tab_index: None,
            focus: None,
            tooltip: None,
            slot: Slotted::default(),
            style: StyleRefinement::default(),
        }
    }

    /// From everything a story's JSON gives it.
    pub fn from_props(id: impl Into<ElementId>, props: IconButtonProps) -> IconButton {
        let mut button = IconButton::new(id, props.icon, props.label.clone());
        button.props = props;
        button
    }

    pub fn kbd(mut self, kbd: impl Into<SharedString>) -> IconButton {
        self.props.kbd = Some(kbd.into());
        self
    }

    /// Where its tooltip opens; `None` for none of its own.
    pub fn tooltip(mut self, placement: Option<Placement>) -> IconButton {
        self.props.tooltip = match placement {
            Some(placement) => TooltipAt::Placed(placement),
            None => TooltipAt::None(false),
        };
        self
    }

    pub fn tooltip_align(mut self, align: Align) -> IconButton {
        self.props.tooltip_align = align;
        self
    }

    pub fn tooltip_shut(mut self, shut: bool) -> IconButton {
        self.props.tooltip_shut = shut;
        self
    }

    pub fn size(mut self, size: IconButtonSize) -> IconButton {
        self.props.size = size;
        self
    }

    pub fn tone(mut self, tone: IconButtonTone) -> IconButton {
        self.props.tone = tone;
        self
    }

    pub fn busy(mut self, busy: bool) -> IconButton {
        self.props.busy = busy;
        self
    }

    pub fn progress(mut self, progress: f32) -> IconButton {
        self.props.progress = Some(progress);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> IconButton {
        self.props.disabled = disabled;
        self
    }

    /// `aria-pressed`: a button that stays on or off, drawn pressed while on.
    pub fn pressed(mut self, pressed: bool) -> IconButton {
        self.props.pressed = Some(pressed);
        self
    }

    /// `aria-expanded`: what it opens is open, and it's drawn pressed while it is.
    pub fn expanded(mut self, expanded: bool) -> IconButton {
        self.props.expanded = Some(expanded);
        self
    }

    /// `aria-haspopup`.
    pub fn has_popup(mut self, popup: HasPopup) -> IconButton {
        self.has_popup = Some(popup);
        self
    }

    pub fn tab_index(mut self, index: isize) -> IconButton {
        self.tab_index = Some(index);
        self
    }

    /// Focused through the consumer's handle, as a `ref` lets the web focus it.
    pub fn track_focus(mut self, focus: &FocusHandle) -> IconButton {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> IconButton {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Draws its tooltip round it: what the kit's `Tooltip` makes of the button, its label and its shortcut. Without
    /// it, the button is drawn as it is, as with `tooltip={false}`.
    pub fn with_tooltip(
        mut self,
        wrap: impl FnOnce(AnyElement, &IconButtonProps) -> AnyElement + 'static,
    ) -> IconButton {
        self.tooltip = Some(Box::new(wrap));
        self
    }
}

impl Styled for IconButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Its background and glyph's colour, where the pointer has it.
fn look(tone: IconButtonTone, hovered: bool, active: bool, cx: &App) -> (Hsla, Hsla) {
    let theme = cx.theme().tokens;
    let none = colour(tokens::Rgba::TRANSPARENT);
    match tone {
        IconButtonTone::Default => match (active, hovered) {
            (true, _) => (colour(theme.pressed_paper), colour(theme.t_1)),
            (false, true) => (colour(theme.sunk), colour(theme.t_1)),
            (false, false) => (none, colour(theme.t_3)),
        },
        IconButtonTone::Fill => (
            colour(match (active, hovered) {
                (true, _) => theme.ink_pressed,
                (false, true) => theme.ink_hover,
                (false, false) => theme.ink_fill,
            }),
            colour(theme.on_ink),
        ),
        IconButtonTone::Danger => (
            colour(if hovered {
                theme.danger_hover
            } else {
                theme.danger_dim
            }),
            colour(theme.danger),
        ),
    }
}

/// Put in a slot, as Radix's trigger props itself onto it: what the part says goes on its own root, and the part's
/// handlers are heard after its own.
impl Slottable for IconButton {
    fn slotted(mut self, slotted: Slotted) -> (AnyElement, bool) {
        self.slot = slotted;
        let focusable = !self.props.disabled;
        (self.into_any_element(), focusable)
    }
}

impl RenderOnce for IconButton {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let slot = std::mem::take(&mut self.slot);
        let has_popup = slot.popup.or(self.has_popup);
        let props = self.props;
        let small = props.size == IconButtonSize::Small;
        let disabled = props.disabled;
        let (root, pointer) = Pressable {
            disabled,
            on_click: self.on_click.clone(),
            focus: self.focus.clone(),
            tab_index: self.tab_index,
            pressed: props.pressed,
            expanded: props.expanded,
            slot,
            ..Pressable::new(id.clone(), props.label.clone(), self.forced)
        }
        .build(window, cx);
        // `:hover:not(:disabled)`, `:active:not(:disabled)`, and drawn pressed while `aria-pressed` or
        // `aria-expanded` says so.
        let hovered = pointer.hovered && !disabled;
        let held = pointer.held && !disabled;
        let shown_pressed = held
            || (props.tone == IconButtonTone::Default
                && (props.pressed == Some(true) || props.expanded == Some(true)));
        let (background, ink) = look(props.tone, hovered, shown_pressed, cx);
        let background = eased((id.clone(), "background"), background, window, cx);
        let ink = eased((id.clone(), "color"), ink, window, cx);
        let opacity = eased_number(
            (id.clone(), "opacity"),
            if disabled { DISABLED_OPACITY } else { 1. },
            window,
            cx,
        );
        // `:active:not(:disabled, [aria-disabled='true'])`: busy, it still gives.
        let scale = press_scale(id.clone(), held, window, cx);
        let side = if small { 24. } else { 28. };
        let radius = match (props.tone, small) {
            (IconButtonTone::Fill, _) => 8.,
            (_, true) => 6.,
            (_, false) => 7.,
        };

        let mut button = root
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(side))
            .rounded(px(radius))
            .bg(background)
            .text_color(ink)
            .opacity(opacity);
        button.style().refine(&self.style);

        // How far its work has come: a hairline ring in cobalt, round the glyph, its fill eased over `--fast`
        // linearly as `stroke-dashoffset` is.
        let ring = props.progress.map(|progress| {
            let done = progress.clamp(0., 1.);
            let done =
                eased_number_over((id.clone(), "ring"), done, tokens::FAST, LINEAR, window, cx);
            let theme = cx.theme().tokens;
            let (track, live) = (colour(theme.track), colour(theme.live));
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let unit = f32::from(bounds.size.width) / RING_BOX;
                    let centre = bounds.center();
                    ring::arc(
                        centre,
                        RING * unit,
                        RING_STROKE * unit,
                        1.,
                        false,
                        track,
                        window,
                    );
                    ring::arc(
                        centre,
                        RING * unit,
                        RING_STROKE * unit,
                        done,
                        true,
                        live,
                        window,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        });
        let glyph = if props.busy {
            Spinner::new((id.clone(), "spinner"))
                .size(SpinnerSize::Small)
                .tone(match props.tone {
                    IconButtonTone::Fill => SpinnerTone::OnFill,
                    _ => SpinnerTone::Live,
                })
                .into_any_element()
        } else {
            Icon::new(props.icon)
                .size(if small { 11. } else { 14. })
                .into_any_element()
        };
        let button = button
            .children(ring)
            .child(glyph)
            .when(pointer.focus_visible, |button| {
                button.child(focus_ring(radius, FOCUS_OFFSET, cx))
            })
            .aria(Aria {
                disabled,
                has_popup,
                ..Aria::default()
            })
            .observe();
        let button = scaled(button, scale).into_any_element();
        match (props.tooltip.placement(), self.tooltip) {
            (Some(_), Some(wrap)) => wrap(button, &props),
            _ => button,
        }
    }
}
