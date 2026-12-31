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
    AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, KeyUpEvent, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, accesskit, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::primitives::handlers::{Make, On};
use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{Pointer, eased_number_over, focus_handle, own_ids},
    css::{Anew, El, Module, el, kept},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    motion,
    observe::{Observe, ObservePart as _},
    primitives::{
        Kbd, Tooltip, control_name,
        overlay::{OpenWith, Opening},
        roving::{Orientation, Roving},
    },
    theme::colour,
};

static STYLES: Module = Module::new("primitives/Segmented/Segmented.module.css");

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
#[derive(Clone, IntoElement)]
pub struct Segmented {
    id: ElementId,
    props: SegmentedProps,
    on_change: Option<OnChange>,
    /// An option's padding on either side, where a consumer's module sets its own (`.efforts [role='radio']`).
    inline_padding: Option<f32>,
    /// The classes a consumer gives it, as `className` does: of the consumer's own module.
    classes: Vec<(&'static Module, &'static str)>,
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
            inline_padding: None,
            classes: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// A class of the consumer's module on the group, as `className` gives it one (`.faces`, `.modes`): its rules
    /// for the group, and for its options by their role (`.efforts [role='radio']`), are the engine's to apply.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> Segmented {
        self.classes.push((module, class));
        self
    }

    /// An option's padding on either side in place of its own 9 px, as a consumer's module sets it on the options.
    pub fn option_padding(mut self, inline: f32) -> Segmented {
        self.inline_padding = Some(inline);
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
    /// The value the selection was last drawn for.
    value: Option<SharedString>,
    /// Where each option was laid out, and the group, as the last frame left them: the selection is placed by them.
    options: Vec<Rc<Cell<Option<Bounds<Pixels>>>>>,
    group: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl SegmentedKept {
    /// Where the selection is drawn now, going to `to`, which it slides to if the person chose; `changed` is
    /// whether the value is another than the last drawn.
    fn draw(
        &mut self,
        to: (f32, f32),
        changed: bool,
        now: Instant,
        reduced: bool,
    ) -> ((f32, f32), bool) {
        let going = self.moving.map_or(self.at, |(_, to, _)| Some(to));
        // The choice is spent when the value it chose arrives, which may be a frame after the press: the value
        // comes back through the consumer. A value that arrives any other way places the selection, a slide under
        // way or not, as the web's `sliding` is whether the person chose this value. Under the same value, a
        // selection already sliding goes on to wherever its option now is, as `.sliding` stays until it lands.
        let slides = match changed {
            true => std::mem::take(&mut self.chose),
            false => self.moving.is_some(),
        };
        if changed || going != Some(to) {
            match (self.at, slides && !reduced) {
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
    /// A part of its own: its selection slides, and its words change colour with it, with nothing around it drawn. Tabs at
    /// the head of a page drew the page again for each frame, as it came in.
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = ElementId::from((self.id.clone(), "part"));
        kept(id, Anew, move |window, cx| self.clone().drawn(window, cx))
    }
}

impl Segmented {
    fn drawn(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id.clone();
        let kept = window.use_keyed_state((id.clone(), "segmented"), cx, |_, _| {
            SegmentedKept::default()
        });
        let mut options = self.props.options;
        if crate::control::fieldset_disabled(cx) {
            options.iter_mut().for_each(|option| option.disabled = true);
        }
        let value = self.props.value;
        let ids = own_ids(&id, "option", options.iter().map(|option| &option.value));
        let focuses: Vec<FocusHandle> = (ids.iter())
            .map(|id| focus_handle(id, window, cx))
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
        let (measured, group_box) = kept.update(cx, |kept, _| {
            kept.options.resize_with(options.len(), Default::default);
            (kept.options.clone(), kept.group.clone())
        });

        // As it was before this value, as the web has the class once a slide is under way: the options the slide starts
        // with ease as they do at rest, and those of a value that comes while it slides, in time with it, even where that
        // value ends the slide.
        let slid = kept.read(cx).sliding;
        // The selection: where the chosen option was laid out (as the last frame left it), and, sliding, how far it
        // has come.
        let spot = checked.and_then(|checked| {
            let (group, option) = (group_box.get()?, measured[checked].get()?);
            // As the web reads them, `offsetLeft` and `offsetWidth`: whole pixels.
            let to = (
                f32::from(option.origin.x - group.origin.x).round(),
                f32::from(option.size.width).round(),
            );
            let (now, reduced) = (motion::now(cx), cx.reduce_motion());
            let (at, moving) = kept.update(cx, |kept, _| {
                let changed = kept.value != value;
                kept.value = value.clone();
                kept.draw(to, changed, now, reduced)
            });
            if moving {
                window.request_animation_frame();
            }
            Some(at)
        });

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

        let mut selection = None;
        // The selection, behind the options. `.indicator`'s `transform` and `width` slide over `--slide`; the engine
        // draws neither a size nor a move by `left` slowly, so the slide is worked out here (`SegmentedKept::draw`,
        // on `--ease-slide`) and the box placed where it is each frame.
        if let Some((left, width)) = spot {
            selection = Some(
                el(&STYLES, "indicator")
                    .id((id.clone(), "indicator"))
                    .style("left", format!("{left}px"))
                    .style("width", format!("{width}px"))
                    .style("transition", "none")
                    .into_any_element()
                    // Its component sizes and places it, where it slides and where it goes at once, as the web's
                    // `width` and `transform` do.
                    .sized_part("indicator"),
            );
        }

        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, option) in options.into_iter().enumerate() {
            let tip = option.tooltip.clone();
            let part = Part {
                id: ids[index].clone(),
                index,
                option,
                focus: focuses[index].clone(),
                checked: checked == Some(index),
                after_selection: selection.is_some(),
                tab_stop: stop == Some(index),
                group: group.clone(),
                measure: measured[index].clone(),
                inline_padding: self.inline_padding,
            };
            match tip {
                None => rows.push(part.make(None, window, cx)),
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
                    rows.push(tooltip.into_any_element());
                }
            }
        }

        let (name, description) = control_name(self.props.label.clone());
        self.classes
            .iter()
            .fold(el(&STYLES, "group"), |group, (module, class)| {
                group.class(module, class)
            })
            .when(slid, |group| group.class(&STYLES, "sliding"))
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::RadioGroup)
                // Its own label, or the row's round it, as `useControlName` names it.
                .when_some(name, |group, label| group.aria_label(label))
                .when_some(description, |group, note| group.aria_description(note)))
            .finish(move |group| {
                Measure {
                    child: group.observe().into_any_element(),
                    into: group_box,
                }
                .into_any_element()
            })
            .refine(&self.style)
            .when_some(selection, |group, selection| group.element(selection))
            .map(|group| {
                rows.into_iter()
                    .fold(group, |group, option| group.element(option))
            })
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
    /// The selection is drawn before it: on the web it is the group's first child, so no option is the
    /// `:first-child` a story forces a state on.
    after_selection: bool,
    group: Roving,
    measure: Rc<Cell<Option<Bounds<Pixels>>>>,
    inline_padding: Option<f32>,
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
        let forced = match self.after_selection {
            true => Forced {
                hover: false,
                pressed: false,
                ..forced
            },
            false => forced,
        };
        let pointer = Pointer::read(&id, &self.focus, forced, window, cx);
        let name = named(&option);
        let handle = self.focus.clone().tab_stop(self.tab_stop && !disabled);
        let host = div()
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
            .track_focus(&handle);
        let host = match disabled {
            true => host,
            false => {
                let (group_click, group_key, group_space) =
                    (self.group.clone(), self.group.clone(), self.group);
                Pointer::track(&id, host, window, cx)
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
        let dot = dot_slot((id.clone(), "dot").into(), option.dot, window, cx);
        let into = self.measure;
        let part = el(&STYLES, "option")
            .tag("button")
            .when(option.icon.is_some(), |part| {
                part.class(&STYLES, "iconOption")
            })
            .attr("role", "radio")
            .attr("aria-checked", if checked { "true" } else { "false" })
            .id(id.clone())
            .pointer(pointer)
            .disabled(disabled)
            .on(host)
            .finish(move |part| {
                Measure {
                    child: part
                        .aria(Aria {
                            disabled,
                            ..Aria::default()
                        })
                        .observe()
                        .into_any_element(),
                    into,
                }
                .into_any_element()
            })
            .map(|part| match option.icon {
                Some(icon) => part.glyph(Icon::new(icon).size(14.)),
                None => part
                    .when_some(self.inline_padding, |part, inline| {
                        part.style("padding-inline", format!("{inline}px"))
                    })
                    .text(option.label.clone()),
            })
            .when_some(dot, |part, dot| part.child(dot))
            .when_some(option.kbd.clone(), |part, kbd| {
                // The chosen one's key: on dark a step brighter, to read on the lighter choice.
                let ink = match checked {
                    true => theme.kbd_ink_chosen(),
                    false => theme.kbd_ink(),
                };
                part.element(Kbd::new(kbd).mr(px(-3.)).text_color(colour(ink)))
            });
        part.into_any_element()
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

/// An element, its box kept as it is laid out, for the selection that lies behind the options. A box that changes
/// asks for another frame, which places the selection where it now is.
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
        if self.into.replace(Some(bounds)) != Some(bounds) {
            window.refresh();
        }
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

/// What an option's dot keeps across frames.
#[derive(Default)]
struct DotKept {
    /// The kind it shows, which a dot that goes keeps while it leaves.
    kind: Option<Dot>,
    /// It has been drawn: one there as the switch is first drawn is simply there.
    drawn: bool,
    /// It came just now: drawn as if it were leaving for a frame, so the module's transitions grow it in as
    /// `@starting-style` does on the web.
    entering: bool,
}

/// An option's dot, if it shows one, its room opening as it comes and closing as it goes. The module draws the dot
/// (its colour, `transform` and `opacity`, which it eases); the engine draws neither a size's transition nor
/// `@starting-style`, so here the slot's `width` and `margin-left` are worked out each frame, and a dot that comes is
/// first drawn as one leaving.
fn dot_slot(id: ElementId, dot: Option<Dot>, window: &mut Window, cx: &mut App) -> Option<El> {
    let kept = window.use_keyed_state((id.clone(), "kind"), cx, |_, _| DotKept::default());
    let (shown, entering) = kept.update(cx, |kept, _| {
        let mut entering = false;
        match dot {
            Some(dot) => {
                if kept.kind != Some(dot) {
                    if kept.kind.is_none() && kept.drawn {
                        kept.entering = true;
                    }
                    kept.kind = Some(dot);
                    entering = kept.entering;
                } else {
                    kept.entering = false;
                }
            }
            None => kept.entering = false,
        }
        kept.drawn = true;
        (kept.kind, entering)
    });
    let target = if dot.is_some() { 1. } else { 0. };
    // Drawn with the switch, a dot is simply there: the first value is the target at once.
    let openness = eased_number_over(
        (id.clone(), "open"),
        target,
        tokens::SLIDE,
        tokens::EASE_OUT,
        window,
        cx,
    );
    if entering {
        window.request_animation_frame();
    }
    let kind = shown.filter(|_| openness > 0. || dot.is_some());
    if kind.is_none() && shown.is_some() {
        kept.update(cx, |kept, _| kept.kind = None);
    }
    let kind = kind?;
    // With less motion its room doesn't open or close: it only fades.
    let room = if cx.reduce_motion() { target } else { openness };
    let coming = dot.is_none() || entering;
    Some(
        el(&STYLES, "dotSlot")
            .tag("span")
            .when(coming, |slot| slot.class(&STYLES, "dotLeaving"))
            .style("width", format!("{}px", 5. * room))
            .style("margin-left", format!("{}px", -7. * (1. - room)))
            .child(
                el(&STYLES, "dot")
                    .tag("span")
                    .when(kind == Dot::Yours, |dot| dot.class(&STYLES, "yours"))
                    .when(kind == Dot::Live, |dot| dot.class(&STYLES, "live")),
            ),
    )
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
        assert_eq!(kept.draw((2., 60.), true, start, false), ((2., 60.), false));
        assert_eq!(
            kept.draw((64., 40.), true, start, false),
            ((64., 40.), false)
        );
        // Chosen: it slides from where it was, and lands.
        kept.chose = true;
        let (at, moving) = kept.draw((2., 60.), true, start, false);
        assert_eq!(at, (64., 40.));
        assert!(moving && kept.sliding);
        let (partway, _) = kept.draw((2., 60.), false, start + tokens::SLIDE / 2, false);
        assert!(2. < partway.0 && partway.0 < 64.);
        assert_eq!(
            kept.draw((2., 60.), false, start + tokens::SLIDE, false),
            ((2., 60.), false)
        );
        assert!(!kept.sliding);
        // With less motion a choice is placed at once.
        kept.chose = true;
        assert_eq!(
            kept.draw((64., 40.), true, start + Duration::from_secs(1), true),
            ((64., 40.), false)
        );
    }

    /// A slide under way goes on where its option moves under the same value, and stops where another value
    /// arrives that the person didn't choose: the selection is placed there (a model's efforts, as the model changes).
    #[test]
    fn a_value_that_arrives_places_a_selection_that_was_sliding() {
        let start = Instant::now();
        let mut kept = SegmentedKept::default();
        kept.draw((2., 60.), true, start, false);
        kept.chose = true;
        assert!(kept.draw((64., 40.), true, start, false).1);
        // Its option moves under the same value: it goes on, to there.
        let (_, moving) = kept.draw((70., 40.), false, start + tokens::SLIDE / 4, false);
        assert!(moving && kept.sliding);
        // Another value arrives: placed, and no longer sliding.
        assert_eq!(
            kept.draw((30., 50.), true, start + tokens::SLIDE / 2, false),
            ((30., 50.), false)
        );
        assert!(!kept.sliding);
    }

    /// Two options of one value are each their own: with the pointer on one it settles, and pressed, each hears its own keys.
    #[cfg(feature = "test-support")]
    #[test]
    fn two_options_of_one_value_settle_with_the_pointer_on_one() {
        use std::{cell::Cell, rc::Rc};

        use gpui_kit::{IntoElement as _, Modifiers};

        use crate::harness::{after, app, nodes, open};

        let mut app = app();
        let draws = Rc::new(Cell::new(0));
        let counted = draws.clone();
        let cx = open(&mut app, move |_, _| {
            counted.set(counted.get() + 1);
            assert!(counted.get() < 100, "drawn for ever");
            let options = [("all", "All"), ("api", "api"), ("api", "the other api")]
                .map(|(value, words)| SegmentedOption::new(value, words));
            super::Segmented::new("ways", options.into(), Some("all".into())).into_any_element()
        });
        let other = (nodes(cx).into_iter())
            .find(|one| one.node.label() == Some("the other api"))
            .expect("the last option");
        cx.simulate_mouse_move(other.bounds.center(), None, Modifiers::none());
        after(Duration::from_secs(1), cx);
        let still = draws.get();
        after(Duration::from_secs(1), cx);
        // The frame asked for here, and none of its own.
        assert!(draws.get() <= still + 1, "{still} and {}", draws.get());
    }

    /// What it is in is drawn as it is chosen, and not as the selection slides there.
    #[cfg(feature = "test-support")]
    #[test]
    fn the_selection_slides_with_nothing_around_it_drawn() {
        use std::{cell::RefCell, rc::Rc};

        use gpui_kit::{IntoElement as _, SharedString};

        use crate::harness::{after, app, click, nodes, open};

        let mut app = app();
        let draws = Rc::new(std::cell::Cell::new(0));
        let value = Rc::new(RefCell::new(SharedString::from("tasks")));
        let (counted, on) = (draws.clone(), value.clone());
        let cx = open(&mut app, move |_, _| {
            let (counted, on) = (counted.clone(), on.clone());
            super::kept("page", (), move |_, _| {
                counted.set(counted.get() + 1);
                let options = [("tasks", "Tasks"), ("settings", "Settings")]
                    .map(|(value, words)| SegmentedOption::new(value, words));
                let (now, on) = (on.borrow().clone(), on.clone());
                super::Segmented::new("rooms", options.into(), Some(now))
                    .on_change(move |to, _, _| *on.borrow_mut() = to)
            })
            .into_any_element()
        });
        after(Duration::from_secs(1), cx);
        let settings = (nodes(cx).into_iter())
            .find(|one| one.node.label() == Some("Settings"))
            .expect("the last option");
        click(settings.bounds.center(), cx);
        assert_eq!(*value.borrow(), "settings");
        let (chosen, parts) = (
            draws.get(),
            cx.update(|window, _| window.kept_counts().0),
        );
        for _ in 0..4 {
            cx.executor().advance_clock(tokens::SLIDE / 8);
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        let slid = cx.update(|window, _| window.kept_counts().0) - parts;
        assert!(slid >= 4, "it slides: drawn {slid} times");
        assert_eq!(draws.get(), chosen, "and what it is in isn't drawn");
    }
}
