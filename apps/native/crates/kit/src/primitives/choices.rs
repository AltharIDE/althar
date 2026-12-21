//! `primitives/Choices`: one of a few choices, each with a line on what it means, stacked. A radio group as Radix's,
//! like Segmented: one tab stop, the arrows move and choose (`loop`), Home and End move. For a setting that is read
//! once and changed rarely; Segmented is for a choice made in passing. As tiles, for a choice better seen than read,
//! such as the app's icon: side by side, a picture over each title, the arrows moving across.
//!
//! On dark the web keeps a dark picture's edge with `filter: var(--icon-edge)` (a faint drop shadow). GPUI has no
//! filter to draw a part through, so a decoded picture ([`ChoiceOption::image`]) has the filter put on its own pixels,
//! once, and kept ([`super::filtered`]); a picture made of parts ([`ChoiceOption::picture`]) is drawn as it is.

use std::{rc::Rc, sync::Arc};

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, KeyUpEvent, ParentElement, Refineable, RenderImage, RenderOnce, Role,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::primitives::handlers::On;
use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{
        FOCUS_OFFSET, Pointer, eased_number_over, eased_over, edge, focus_handle, focus_ring,
    },
    forced::{self, Kind},
    observe::Observe,
    primitives::{
        control_name,
        filtered::FilteredImage,
        roving::{Orientation, Roving},
    },
    text::Line,
    theme::colour,
};

/// A tile's room for its picture, square.
const PICTURE: f32 = 56.;

/// One choice: its value, its title, what choosing it means, and what it looks like (a tile's picture).
pub struct ChoiceOption {
    pub value: SharedString,
    pub title: SharedString,
    /// What choosing it means, under the title.
    pub note: Option<SharedString>,
    /// What the choice looks like, where that says more than words: shown above the title in tiles.
    pub picture: Option<AnyElement>,
    /// A decoded picture (an app's icon), drawn in place of `picture` at its own size, no more than the tile's room,
    /// through the theme's `--icon-edge`.
    pub image: Option<Arc<RenderImage>>,
    pub disabled: bool,
}

impl ChoiceOption {
    pub fn new(value: impl Into<SharedString>, title: impl Into<SharedString>) -> ChoiceOption {
        ChoiceOption {
            value: value.into(),
            title: title.into(),
            note: None,
            picture: None,
            image: None,
            disabled: false,
        }
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> ChoiceOption {
        self.note = Some(note.into());
        self
    }

    pub fn picture(mut self, picture: impl IntoElement) -> ChoiceOption {
        self.picture = Some(picture.into_any_element());
        self
    }

    /// A decoded picture, as an `<img>` the web's tile holds: a pixel to a CSS px, shrunk to the tile's room.
    pub fn image(mut self, image: Arc<RenderImage>) -> ChoiceOption {
        self.image = Some(image);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> ChoiceOption {
        self.disabled = disabled;
        self
    }
}

/// How the choices are laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChoicesLayout {
    /// Stacked, each with its note.
    #[default]
    Stack,
    /// Side by side as tiles, each a picture over its title.
    Tiles,
}

type OnChange = On<SharedString>;

/// One of a few choices.
#[derive(IntoElement)]
pub struct Choices {
    id: ElementId,
    label: Option<SharedString>,
    options: Vec<ChoiceOption>,
    value: Option<SharedString>,
    on_change: Option<OnChange>,
    layout: ChoicesLayout,
    described_by: Option<SharedString>,
    style: StyleRefinement,
}

impl Choices {
    /// `value` is the one chosen, or `None` for none yet.
    pub fn new(
        id: impl Into<ElementId>,
        options: Vec<ChoiceOption>,
        value: Option<SharedString>,
    ) -> Choices {
        Choices {
            id: id.into(),
            label: None,
            options,
            value,
            on_change: None,
            layout: ChoicesLayout::Stack,
            described_by: None,
            style: StyleRefinement::default(),
        }
    }

    /// What is being chosen. Leave it out inside a FormRow, which names it.
    pub fn label(mut self, label: impl Into<SharedString>) -> Choices {
        self.label = Some(label.into());
        self
    }

    pub fn layout(mut self, layout: ChoicesLayout) -> Choices {
        self.layout = layout;
        self
    }

    /// More that describes the group, such as an error under it; joined to what a FormRow gives.
    pub fn described_by(mut self, description: impl Into<SharedString>) -> Choices {
        self.described_by = Some(description.into());
        self
    }

    pub fn on_change(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Choices {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl Styled for Choices {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Choices {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let (name, row_note) = control_name(self.label.clone());
        let description: Vec<SharedString> = row_note
            .into_iter()
            .chain(self.described_by.clone())
            .collect();
        let tiles = self.layout == ChoicesLayout::Tiles;
        let focuses: Vec<FocusHandle> = self
            .options
            .iter()
            .map(|option| {
                focus_handle(
                    &(id.clone(), format!("choice-{}", option.value)).into(),
                    window,
                    cx,
                )
            })
            .collect();
        let enabled: Vec<usize> = (0..self.options.len())
            .filter(|index| !self.options[*index].disabled)
            .collect();
        let checked = self.value.as_ref().and_then(|value| {
            self.options
                .iter()
                .position(|option| option.value == *value)
        });
        // One stop in the tab order: the chosen one, or the first that can be.
        let stop = checked
            .filter(|index| !self.options[*index].disabled)
            .or(enabled.first().copied());
        let choose: On<usize> = {
            let values: Vec<SharedString> = self
                .options
                .iter()
                .map(|option| option.value.clone())
                .collect();
            let (current, on_change) = (self.value.clone(), self.on_change.clone());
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
        let roving = Roving {
            focuses: focuses.clone(),
            enabled,
            choose,
            orientation: if tiles {
                Orientation::Horizontal
            } else {
                Orientation::Vertical
            },
        };
        let options: Vec<AnyElement> = self
            .options
            .into_iter()
            .enumerate()
            .map(|(index, option)| {
                Choice {
                    id: (id.clone(), format!("choice-{}", option.value)).into(),
                    index,
                    checked: checked == Some(index),
                    stop: stop == Some(index),
                    focus: focuses[index].clone(),
                    roving: roving.clone(),
                    tiles,
                    option,
                }
                .make(window, cx)
            })
            .collect();
        let mut group = div()
            .id(id)
            .role(Role::RadioGroup)
            .aria_orientation(if tiles {
                accesskit::Orientation::Horizontal
            } else {
                accesskit::Orientation::Vertical
            })
            .when_some(name, |group, name| group.aria_label(name))
            .when(!description.is_empty(), |group| {
                group.aria_description(SharedString::from(
                    description
                        .iter()
                        .map(|line| line.as_ref())
                        .collect::<Vec<_>>()
                        .join(" "),
                ))
            })
            .flex()
            .when(tiles, |group| group.flex_wrap().gap(px(4.)))
            .when(!tiles, |group| group.flex_col().gap(px(2.)));
        group.style().refine(&self.style);
        group.children(options).observe()
    }
}

/// One choice as it is drawn.
struct Choice {
    id: ElementId,
    index: usize,
    checked: bool,
    stop: bool,
    focus: FocusHandle,
    roving: Roving,
    tiles: bool,
    option: ChoiceOption,
}

impl Choice {
    fn make(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let Choice {
            id,
            index,
            checked,
            stop,
            focus,
            roving,
            tiles,
            option,
        } = self;
        let theme = cx.theme().tokens;
        let disabled = option.disabled;
        let forced = forced::take(
            Kind::new("button")
                .role("radio")
                .attr("aria-checked", if checked { "true" } else { "false" }),
        );
        let pointer = Pointer::read(&id, &focus, forced, window, cx);
        let radius = if tiles { 10. } else { 8. };
        // The chosen one keeps its paper under the pointer.
        let background = match (checked, disabled, pointer.held, pointer.hovered) {
            (true, _, _, _) => theme.paper,
            (false, true, _, _) => tokens::Rgba::TRANSPARENT,
            (false, false, true, _) => theme.pressed_paper,
            (false, false, false, true) => theme.sunk,
            _ => tokens::Rgba::TRANSPARENT,
        };
        let background = eased_over(
            (id.clone(), "background"),
            colour(background),
            tokens::FAST,
            tokens::EASE,
            window,
            cx,
        );
        // Its name, as a browser reads it from what it holds: the title, then the note.
        let name: SharedString = match &option.note {
            Some(note) if !tiles => format!("{} {note}", option.title).into(),
            _ => option.title.clone(),
        };
        let title = div()
            .text_size(px(if tiles { 12. } else { 13. }))
            .when(tiles, |title| title.line_height(Line::Times(1.3)))
            .font_weight(FontWeight(if tiles && !checked { 500. } else { 550. }))
            .text_color(colour(theme.t_1))
            .child(option.title.clone());
        let (choose, keys, space) = (roving.clone(), roving.clone(), roving);
        let part = div()
            .id(id.clone())
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_toggled(if checked {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            })
            .when(!disabled, |part| {
                part.track_focus(&focus.clone().tab_stop(stop))
            })
            .relative()
            .rounded(px(radius))
            .bg(background)
            .when(checked, |part| {
                part.shadow(vec![edge(1., colour(theme.line_3))])
            })
            .when(disabled, |part| part.opacity(0.5))
            .when(!disabled, |part| {
                part.on_click(move |event, window, cx| {
                    if !event.is_keyboard() {
                        (choose.choose)(index, window, cx);
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    keys.key(index, event, window, cx)
                })
                .on_key_up(move |event: &KeyUpEvent, window, cx| {
                    if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                        (space.choose)(index, window, cx);
                    }
                })
            });
        let part = Pointer::track(&id, part, window, cx);
        let picture = match option.image {
            Some(image) => {
                let size = image.size(0);
                let (width, height) = (size.width.0 as f32, size.height.0 as f32);
                // `max-width: 100%; max-height: 100%`: its own size, shrunk to the room and no further.
                let fit = (PICTURE / width).min(PICTURE / height).min(1.);
                Some(
                    FilteredImage {
                        image,
                        filters: theme.icon_edge(),
                        width: width * fit,
                        height: height * fit,
                    }
                    .into_any_element(),
                )
            }
            None => option.picture,
        };
        let part = if tiles {
            part.flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .w(px(88.))
                .pt(px(10.))
                .px(px(6.))
                .pb(px(8.))
                .when_some(picture, |part, picture| {
                    part.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(PICTURE))
                            .child(picture),
                    )
                })
                .child(title.text_center())
        } else {
            // A dot, hollow until it is the one chosen, then filled to a ring round a point of paper.
            let ring = eased_number_over(
                (id.clone(), "dot"),
                if checked { 4. } else { 1.5 },
                tokens::FAST,
                tokens::EASE,
                window,
                cx,
            );
            let ink = eased_over(
                (id.clone(), "dot-ink"),
                colour(if checked { theme.ink_fill } else { theme.t_3 }),
                tokens::FAST,
                tokens::EASE,
                window,
                cx,
            );
            part.flex()
                .flex_col()
                .gap(px(1.))
                .py(px(8.))
                .px(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div().flex_none().w(px(14.)).child(
                                div()
                                    .size(px(12.))
                                    .rounded_full()
                                    .shadow(vec![edge(ring, ink)]),
                            ),
                        )
                        .child(title.min_w(px(0.))),
                )
                .when_some(option.note, |part, note| {
                    part.child(
                        div()
                            .pl(px(24.))
                            .text_size(px(12.))
                            .line_height(Line::Times(1.45))
                            .text_color(colour(theme.t_3))
                            .child(note),
                    )
                })
        };
        part.when(pointer.focus_visible, |part| {
            part.child(focus_ring(radius, FOCUS_OFFSET, cx))
        })
        .aria(Aria {
            disabled,
            ..Aria::default()
        })
        .observe()
        .into_any_element()
    }
}
