//! `primitives/Choices`: one of a few choices, each with a line on what it means, stacked. A radio group as Radix's,
//! like Segmented: one tab stop, the arrows move and choose (`loop`), Home and End move. For a setting that is read
//! once and changed rarely; Segmented is for a choice made in passing. As tiles, for a choice better seen than read,
//! such as the app's icon: side by side, a picture over each title, the arrows moving across.
//!
//! On dark the web keeps a dark picture's edge with `filter: var(--icon-edge)` (a faint drop shadow). GPUI has no
//! filter to draw a part through, so a decoded picture ([`ChoiceOption::image`]) has the filter put on its own pixels,
//! once, and kept ([`super::filtered`]); a picture made of parts ([`ChoiceOption::picture`]) is drawn as it is.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use althar_tokens::{Filter, Shadow};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    KeyUpEvent, ParentElement as _, RenderImage, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::primitives::handlers::On;
use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt as _},
    control::{Pointer, focus_handle, own_ids},
    css::{Module, el},
    forced::{self, Kind},
    observe::Observe,
    primitives::{
        control_name,
        filtered::FilteredImage,
        roving::{Orientation, Roving},
    },
};

static STYLES: Module = Module::new("primitives/Choices/Choices.module.css");

/// A tile's room for its picture, square.
const PICTURE: f32 = 56.;

/// What gives a picture's pixels as it is drawn: none until they are read.
type Pixels = Box<dyn Fn(&mut Window, &mut App) -> Option<Arc<RenderImage>>>;

/// An app's icon in a tile, as the `<img>` the web has there: as large as its room, its shape kept, through the theme's
/// `--icon-edge`. The room is its own from the first, before it is read.
#[derive(IntoElement)]
pub struct AppPicture {
    side: f32,
    pixels: Pixels,
    lifted: bool,
    before: Option<AnyElement>,
}

impl AppPicture {
    pub fn new(
        side: f32,
        pixels: impl Fn(&mut Window, &mut App) -> Option<Arc<RenderImage>> + 'static,
    ) -> AppPicture {
        AppPicture {
            side,
            pixels: Box::new(pixels),
            lifted: false,
            before: None,
        }
    }

    /// What stands in its room until it is read, and for good where it can't be.
    pub fn before(mut self, before: impl IntoElement) -> AppPicture {
        self.before = Some(before.into_any_element());
        self
    }

    /// In a Dock: over the shadow of its own shape (`drop-shadow(0 2px 2px var(--shadow))`), and with no edge.
    pub fn lifted(mut self) -> AppPicture {
        self.lifted = true;
        self
    }
}

/// The shadow of an icon in a Dock, one list for each theme's colour, kept: a picture filtered is known by its list.
fn lift(colour: althar_tokens::Rgba) -> &'static [Filter] {
    thread_local! {
        static LIFTS: RefCell<Vec<(althar_tokens::Rgba, &'static [Filter])>> = const { RefCell::new(Vec::new()) };
    }
    LIFTS.with_borrow_mut(|lifts| {
        if let Some((_, lift)) = lifts.iter().find(|(of, _)| *of == colour) {
            return *lift;
        }
        let lift: &'static [Filter] = Box::leak(Box::new([Filter::DropShadow(Shadow {
            x: 0.,
            y: 2.,
            blur: 2.,
            spread: 0.,
            colour,
            inset: false,
        })]));
        lifts.push((colour, lift));
        lift
    })
}

impl RenderOnce for AppPicture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.theme().tokens;
        let filters = match self.lifted {
            true => lift(tokens.shadow),
            false => tokens.icon_edge(),
        };
        let picture = (self.pixels)(window, cx).map(|image| {
            let size = image.size(0);
            let (width, height) = (size.width.0 as f32, size.height.0 as f32);
            let fit = (self.side / width).min(self.side / height);
            FilteredImage {
                image,
                filters,
                width: width * fit,
                height: height * fit,
            }
            .into_any_element()
        });
        (div().size(px(self.side)).flex().flex_none())
            .items_center()
            .justify_center()
            .children(picture.or(self.before))
    }
}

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
    /// Classes of the module of a part made of it, as a `className` it is given (`.editors`).
    classes: Vec<(&'static Module, &'static str)>,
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
            classes: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// A class of the module of a part made of it, as a `className` it is given: on its root, where that module's
    /// rules for it and for the choices under it (`.editors > *`) reach.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> Choices {
        self.classes.push((module, class));
        self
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
        let ids = own_ids(
            &id,
            "choice",
            self.options.iter().map(|option| &option.value),
        );
        let focuses: Vec<FocusHandle> = (ids.iter())
            .map(|id| focus_handle(id, window, cx))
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
                    id: ids[index].clone(),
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
        let host = div()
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
            });
        // Each choice is a part of its own, drawn from the same module: the engine reads the tree from its root.
        let root = self.classes.iter().fold(
            el(&STYLES, if tiles { "tiles" } else { "group" }),
            |root, (module, class)| root.class(module, class),
        );
        options.into_iter().fold(
            root.on(host)
                .finish(|group| group.observe().into_any_element())
                .refine(&self.style),
            |group, option| group.element(option),
        )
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
        // Its name, as a browser reads it from what it holds: the title, then the note.
        let name: SharedString = match &option.note {
            Some(note) if !tiles => format!("{} {note}", option.title).into(),
            _ => option.title.clone(),
        };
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
        let title = el(&STYLES, "title").tag("span").text(option.title);
        let choice = el(&STYLES, if tiles { "tile" } else { "option" })
            .tag("button")
            .attr("aria-checked", if checked { "true" } else { "false" })
            .id(id)
            .pointer(pointer)
            .disabled(disabled)
            .on(part)
            .finish(move |part| {
                part.aria(Aria {
                    disabled,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            });
        let choice = if tiles {
            choice
                .when_some(picture, |choice, picture| {
                    choice.child(
                        el(&STYLES, "picture")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .element(picture),
                    )
                })
                .child(title)
        } else {
            choice
                .child(el(&STYLES, "dot").tag("span").attr("aria-hidden", "true"))
                .child(title)
                .when_some(option.note, |choice, note| {
                    choice.child(el(&STYLES, "note").tag("span").text(note))
                })
        };
        choice.into_any_element()
    }
}
