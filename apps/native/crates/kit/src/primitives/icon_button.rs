//! `primitives/IconButton`: a button that shows only a glyph.

use std::{cell::RefCell, rc::Rc};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    RenderOnce, SharedString, StyleRefinement, Styled, Window, canvas, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt, HasPopup},
    control::{LINEAR, eased_number_over, focus_handle},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    observe::Observe,
    primitives::{
        Align, OpenWith, Opening, Placement, Spinner, SpinnerSize, SpinnerTone,
        hover_card::named_by_tooltip,
        pressable::{ClickHandler, Pressable},
        ring,
    },
    slot::{Slottable, Slotted},
    theme::colour,
};

static STYLES: Module = Module::new("primitives/IconButton/IconButton.module.css");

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
    /// The key its own tooltip is kept under, where its consumer names one ([`Tipped`]).
    pub(super) tip: Option<ElementId>,
    /// What the gallery forces on it, taken as it is made.
    forced: Forced,
    floating: bool,
    /// What a part wrapping it puts on it ([`Slottable`]).
    slot: Slotted,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
    /// The consumer's own classes and attributes on the root ([`IconButton::dressed`]).
    dress: Option<Box<dyn FnOnce(El) -> El>>,
    /// `aria-disabled` alone ([`IconButton::unavailable`]).
    unavailable: bool,
    /// What is drawn for its icon, where its consumer's CSS moves the glyph itself (`.close svg`).
    glyph: Option<AnyElement>,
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
            floating: false,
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
            tip: None,
            slot: Slotted::default(),
            style: StyleRefinement::default(),
            dress: None,
            unavailable: false,
            glyph: None,
        }
    }

    /// The classes and attributes its consumer gives its root, as a `className` does: the consumer's own rules place it,
    /// fade it and move it, on the button itself.
    pub fn dressed(mut self, dress: impl FnOnce(El) -> El + 'static) -> IconButton {
        self.dress = Some(Box::new(dress));
        self
    }

    /// Its icon as its consumer draws it: the same glyph, where a rule of the consumer's turns or scales the
    /// `<svg>` itself, which the button's own module can't say. Busy, the spinner still takes its place.
    pub fn glyph(mut self, glyph: impl IntoElement) -> IconButton {
        self.glyph = Some(glyph.into_any_element());
        self
    }

    /// It floats over what scrolls under it: pointed at, it alone is, and nothing under it shows itself pointed at.
    pub fn floating(mut self) -> IconButton {
        self.floating = true;
        self
    }

    /// `type="submit"`: it sends the form it is in, by its own `on_click`. A story's selector finds it by it.
    pub fn submit(mut self) -> IconButton {
        self.forced = self
            .forced
            .or(forced::take(Kind::new("button").attr("type", "submit")));
        self
    }

    /// What the gallery forces on it: a consumer's rule may hang on it (`.tab:has(.close:focus-visible)`).
    pub fn forced(&self) -> Forced {
        self.forced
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
    /// Said to be disabled (`aria-disabled`), and not so: it is reached, pointed at and drawn as any other, and its tooltip
    /// says why it does nothing, which its consumer sees to.
    pub fn unavailable(mut self, unavailable: bool) -> IconButton {
        self.unavailable = unavailable;
        self
    }

    pub fn pressed(mut self, pressed: bool) -> IconButton {
        self.props.pressed = Some(pressed);
        self
    }

    /// `aria-expanded`: what it opens is open, and it's drawn pressed while it is.
    pub fn expanded(mut self, expanded: bool) -> IconButton {
        self.props.expanded = Some(expanded);
        self
    }

    /// What describes it (`aria-describedby`), where that isn't its name.
    pub fn description(mut self, description: impl Into<SharedString>) -> IconButton {
        self.slot.description = Some(description.into());
        self
    }

    /// Its name: its label.
    pub fn name(&self) -> SharedString {
        self.props.label.clone()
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

    /// Draws a tooltip made by its consumer round it, in place of its own.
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
        // What it opens says whether it is open, as the web's trigger does.
        let state = (slot.expanded).map(|open| if open { "open" } else { "closed" });
        let props = self.props;
        // Its focus opens its tooltip too, so the two share it.
        let tip: ElementId = (id.clone(), "tip").into();
        let focus = self
            .focus
            .unwrap_or_else(|| focus_handle(&(tip.clone(), "button").into(), window, cx));
        let small = props.size == IconButtonSize::Small;
        let disabled = props.disabled;
        let (root, pointer) = Pressable {
            disabled,
            on_click: self.on_click.clone(),
            focus: Some(focus.clone()),
            tab_index: self.tab_index,
            pressed: props.pressed,
            expanded: props.expanded,
            slot,
            ..Pressable::new(id.clone(), props.label.clone(), self.forced)
        }
        .build(window, cx);
        // The kit's `:hover:not(:disabled)` outranks a class of its consumer's: what that fills and inks it with at rest
        // goes while it is pointed at.
        if (pointer.hovered || pointer.held) && !disabled {
            self.style.background = None;
            self.style.text.color = None;
        }

        // How far its work has come: a hairline ring in cobalt, round the glyph. The module draws the `svg`'s box;
        // the arcs are drawn here, their fill eased over `--fast` linearly as `stroke-dashoffset` is, from the top
        // as the `rotate(-90deg)` starts them.
        let ring = props.progress.map(|progress| {
            let done = progress.clamp(0., 1.);
            let done =
                eased_number_over((id.clone(), "ring"), done, tokens::FAST, LINEAR, window, cx);
            let theme = cx.theme().tokens;
            let (track, live) = (colour(theme.track), colour(theme.live));
            el(&STYLES, "ring").tag("svg").element(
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
                .size_full(),
            )
        });
        let glyph = if props.busy {
            Spinner::new((id.clone(), "spinner"))
                .size(SpinnerSize::Small)
                .tone(match props.tone {
                    IconButtonTone::Fill => SpinnerTone::OnFill,
                    _ => SpinnerTone::Live,
                })
                .into_any_element()
        } else if let Some(glyph) = self.glyph.take() {
            glyph
        } else {
            Icon::new(props.icon)
                .size(if small { 11. } else { 14. })
                .into_any_element()
        };

        let described: Rc<RefCell<Option<SharedString>>> = Rc::default();
        let told = described.clone();
        let dress = self
            .dress
            .take()
            .unwrap_or_else(|| Box::new(|button| button));
        let button = dress(el(&STYLES, "button").tag("button"))
            .class(&STYLES, if small { "small" } else { "medium" })
            .class(
                &STYLES,
                match props.tone {
                    IconButtonTone::Default => "default",
                    IconButtonTone::Fill => "fill",
                    IconButtonTone::Danger => "danger",
                },
            )
            .when(self.unavailable, |button| {
                button.attr("aria-disabled", "true")
            })
            .when_some(state, |button, state| button.attr("data-state", state))
            .when(props.busy, |button| button.attr("aria-busy", "true"))
            .when_some(props.pressed, |button, on| {
                button.attr("aria-pressed", if on { "true" } else { "false" })
            })
            .when_some(props.expanded, |button, on| {
                button.attr("aria-expanded", if on { "true" } else { "false" })
            })
            .id(id.clone())
            .pointer(pointer)
            .disabled(disabled)
            .on(match self.floating {
                true => root.block_mouse_except_scroll(),
                false => root,
            })
            .finish(move |button| {
                // What a tooltip of its own says of it while it shows (`aria-describedby`), told it as it is drawn.
                let button = match told.borrow_mut().take() {
                    Some(said) => {
                        gpui_kit::StatefulInteractiveElement::aria_description(button, said)
                    }
                    None => button,
                };
                button
                    .aria(Aria {
                        disabled: disabled || self.unavailable,
                        has_popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .refine(&self.style)
            .children(ring)
            .element(glyph)
            .into_any_element();
        match (props.tooltip.placement(), self.tooltip) {
            (Some(_), Some(wrap)) => wrap(button, &props),
            (Some(_), None) => {
                let button = OpenWith(Box::new(move |opening: Opening| {
                    *described.borrow_mut() = opening.description;
                    (button, true)
                }));
                named_by_tooltip(self.tip.unwrap_or(tip), button, &props, &focus)
            }
            (None, _) => button,
        }
    }
}
