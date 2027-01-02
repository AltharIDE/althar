//! `setup/Storage`: where Althar keeps its data, and how big each place is (About › Storage), a module each on one
//! panel: the task folders, the profile and the logs, each with its path under its name and, at its end, its share of
//! the whole once every size is in, and its size. What a place can do shows over its end on hover or focus: copy its
//! path, and open it in the system's file manager. The place that can be freed leads, with the way to free it in sight.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    foundations::IconName,
    observe::Observe as _,
    primitives::{Button, ButtonSize, ButtonVariant, CopyButton, CopyText, Field, HeadingLevel},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, accesskit::Live, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::preferences::SettingGroup;
use crate::setting_parts::{SettingItem, SettingItems};

static STYLES: Module = Module::new("setup/Storage/Storage.module.css");

/// The line of `.path`'s `<input>`: Chromium's `line-height: normal` for the mono face at 11px.
const PATH_LINE: f32 = 15.39;

/// What measuring a place has come to.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum StorageFigure {
    Measuring,
    #[serde(rename_all = "camelCase")]
    Done {
        bytes: f64,
        #[serde(default)]
        approximate: bool,
        #[serde(default)]
        unreadable: u32,
    },
    Missing,
    Failed,
}

/// A place Althar keeps data in.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoragePlaceRow {
    pub id: SharedString,
    pub title: SharedString,
    /// Its picture, on its round: a folder unless said.
    #[serde(default)]
    pub icon: Option<IconName>,
    pub path: SharedString,
    /// The path as the person reads it under its name, such as from ~; the path itself where left out.
    #[serde(default)]
    pub shown: Option<SharedString>,
    pub figure: StorageFigure,
    /// Why it couldn't be opened, after a Show that failed.
    #[serde(default)]
    pub problem: Option<SharedString>,
}

/// Bytes as words: 12 KB, 640 MB, 2.3 GB.
pub fn storage_size(bytes: f64) -> String {
    words().kit.setup.storage.size(bytes)
}

type Id = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type Write = Rc<dyn Fn(&str, &mut App) -> Result<(), ()>>;

/// The place that can be freed, and where it is freed.
struct FreeUp {
    id: SharedString,
    on_free_up: Do,
}

/// Where Althar keeps its data and how big each place is.
#[derive(IntoElement)]
pub struct Storage {
    id: ElementId,
    places: Vec<StoragePlaceRow>,
    free_up: Option<FreeUp>,
    copy: Option<Write>,
    /// What Show says, by the system's own file manager.
    show: Option<&'static str>,
    heading_level: HeadingLevel,
    on_show: Option<Id>,
    on_measure_again: Option<Do>,
}

impl Storage {
    pub fn new(id: impl Into<ElementId>, places: Vec<StoragePlaceRow>) -> Storage {
        Storage {
            id: id.into(),
            places,
            free_up: None,
            copy: None,
            show: None,
            heading_level: HeadingLevel::H2,
            on_show: None,
            on_measure_again: None,
        }
    }

    /// The place that can be freed, by id: it leads, with Free up space.
    pub fn free_up(
        mut self,
        id: impl Into<SharedString>,
        on_free_up: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Storage {
        self.free_up = Some(FreeUp {
            id: id.into(),
            on_free_up: Rc::new(on_free_up),
        });
        self
    }

    /// What Copy path writes to the clipboard with, in place of GPUI's; `Err` where it refuses.
    pub fn copy(mut self, write: impl Fn(&str, &mut App) -> Result<(), ()> + 'static) -> Storage {
        self.copy = Some(Rc::new(write));
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> Storage {
        self.heading_level = level;
        self
    }

    /// What Show says, where the file manager has a name of its own: Finder, Explorer.
    pub fn show_words(mut self, words: &'static str) -> Storage {
        self.show = Some(words);
        self
    }

    pub fn on_show(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Storage {
        self.on_show = Some(Rc::new(on));
        self
    }

    pub fn on_measure_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Storage {
        self.on_measure_again = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Storage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.storage;
        let id = self.id;
        // The place whose path the clipboard refused: its path, to select.
        let refused =
            window.use_keyed_state((id.clone(), "refused"), cx, |_, _| None::<SharedString>);
        let measuring = self
            .places
            .iter()
            .any(|place| place.figure == StorageFigure::Measuring);
        // A share only once every size is in, and whole: a part, or a lower bound, never shows as a share.
        let sizes: Vec<Option<f64>> = self
            .places
            .iter()
            .map(|place| match place.figure {
                StorageFigure::Done {
                    bytes,
                    approximate: false,
                    unreadable: 0,
                } => Some(bytes),
                _ => None,
            })
            .collect();
        let whole = match sizes.iter().all(Option::is_some) {
            true => sizes.iter().flatten().sum::<f64>(),
            false => 0.,
        };
        // The place that can be freed leads; the rest keep their order.
        let mut ordered = self.places;
        if let Some(free) = &self.free_up {
            ordered.sort_by_key(|place| place.id != free.id);
        }
        let on_measure = self.on_measure_again;
        let measure = Button::new((id.clone(), "measure"), t.measure_again)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .icon(IconName::Reload)
            .disabled(measuring)
            .on_click(move |_, window, cx| {
                if let Some(on) = &on_measure {
                    on(window, cx)
                }
            });
        let mut items = SettingItems::new((id.clone(), "places"))
            .class(&STYLES, "places")
            .label(t.title);
        for place in ordered {
            let lead = self
                .free_up
                .as_ref()
                .is_some_and(|free| free.id == place.id);
            let unreadable = match place.figure {
                StorageFigure::Done { unreadable, .. } => unreadable,
                _ => 0,
            };
            let is_refused = refused.read(cx).as_ref() == Some(&place.id);
            let said = place.problem.is_some() || is_refused || unreadable > 0;
            let item_id: ElementId = (id.clone(), place.id.clone()).into();
            let mut item = SettingItem::new(item_id.clone(), place.title.clone())
                .class(&STYLES, "place")
                .icon(place.icon.unwrap_or(IconName::Folder))
                .aside(
                    El::new()
                        .tag("span")
                        .child(
                            el(&STYLES, "end")
                                .tag("span")
                                .when(whole > 0., |end| match place.figure {
                                    StorageFigure::Done { bytes, .. } => end.child(
                                        el(&STYLES, "share")
                                            .tag("span")
                                            .text(t.share(bytes / whole)),
                                    ),
                                    _ => end,
                                })
                                .child(figure(&place.figure, &item_id)),
                        )
                        .into_any_element(),
                );
            if !place.path.is_empty() {
                item = item
                    .detail(place.shown.clone().unwrap_or(place.path.clone()))
                    .mono(true);
            }
            // Copy path and Show, over the end.
            let (path, title) = (place.path.clone(), place.title.clone());
            let mut copy = CopyButton::new((item_id.clone(), "copy"), path.clone())
                .ghost(true)
                .text(CopyText {
                    copy: Some(t.copy_path(&title).into()),
                    ..CopyText::default()
                });
            if let Some(write) = self.copy.clone() {
                let (refused, place_id) = (refused.clone(), place.id.clone());
                copy = copy.write(move |text, cx| {
                    let done = write(text, cx);
                    let now = done.is_err().then(|| place_id.clone());
                    refused.update(cx, |refused, cx| {
                        match now {
                            Some(_) => *refused = now.clone(),
                            None if refused.as_ref() == Some(&place_id) => *refused = None,
                            None => {}
                        }
                        cx.notify();
                    });
                    done
                });
            }
            let on_show = self.on_show.clone();
            let show_id = place.id.clone();
            let show_words = self.show.unwrap_or(t.show);
            let show_title: SharedString = match path.is_empty() {
                true => show_words.into(),
                false => format!("{show_words}: {path}").into(),
            };
            let show = Button::new((item_id.clone(), "show"), "")
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .icon(IconName::Folder)
                .class(&STYLES, "show")
                // The web hides the empty label (`.show > span:empty`) and its gap: 30px wide, not 36.
                .w(px(30.))
                .disabled(place.figure == StorageFigure::Missing)
                .aria_label(t.show_label(show_words, &title))
                .title(show_title.clone())
                .description(show_title)
                .on_click(move |_, window, cx| {
                    if let Some(on) = &on_show {
                        on(&show_id, window, cx)
                    }
                });
            item = item.actions(
                // 2px of `.itemActions`' gap, and the 2px the web's copy button keeps beside itself.
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .when(!path.is_empty(), |actions| actions.child(copy))
                    .child(show),
            );
            // Nothing to free where the folder isn't there.
            let free = self
                .free_up
                .as_ref()
                .filter(|_| lead && place.figure != StorageFigure::Missing);
            if let Some(free) = free {
                let on_free_up = free.on_free_up.clone();
                item = item.control(
                    Button::new((item_id.clone(), "free"), t.free_up)
                        .size(ButtonSize::Small)
                        .trailing_icon(IconName::Arrow)
                        .on_click(move |_, window, cx| on_free_up(window, cx)),
                );
            }
            if said {
                let mut words_said = el(&STYLES, "said").tag("span");
                if unreadable > 0 {
                    words_said = words_said.child(
                        el(&STYLES, "fine")
                            .tag("span")
                            .text(t.unreadable(f64::from(unreadable))),
                    );
                }
                if let Some(problem) = &place.problem {
                    words_said = words_said.child(
                        el(&STYLES, "problem")
                            .tag("span")
                            .on(div().id((item_id.clone(), "problem")).role(Role::Alert))
                            .finish(|alert| {
                                alert
                                    .aria(live(Live::Assertive))
                                    .observe()
                                    .into_any_element()
                            })
                            .text(t.couldnt_open(problem)),
                    );
                }
                // The clipboard refused it: the path, to copy by hand.
                if is_refused && !place.path.is_empty() {
                    // Focus goes to it once, as it comes: not again each time it is drawn.
                    let asked = window
                        .use_keyed_state((item_id.clone(), "path-asked"), cx, |_, _| {
                            Rc::new(Cell::new(true))
                        })
                        .read(cx)
                        .clone();
                    words_said = words_said.child(el(&STYLES, "path").tag("input").styling({
                        let mut field = Field::new((item_id.clone(), "path"))
                            .default_value(place.path.to_string())
                            .aria_label(t.path_of(&title))
                            .read_only(true)
                            .focus_when(asked)
                            .selects_on_focus();
                        // The web's is a bare `<input readOnly>` under `.path`, not the kit's field: no frame but
                        // the class's border, and as tall as its line, Chromium's for the mono face at the
                        // class's 11px, with the class's padding and border.
                        let style = field.style();
                        style.size.height = Some(gpui_kit::px(PATH_LINE + 6. + 2.).into());
                        style.box_shadow = Some(Vec::new());
                        field
                    }));
                }
                item = item.opened(true).open(words_said);
            }
            items = items.item(item);
        }
        SettingGroup::new(id, t.title)
            .heading_level(self.heading_level)
            .action(measure)
            .child(items)
    }
}

fn live(live: Live) -> Aria {
    Aria {
        live: Some(live),
        ..Aria::default()
    }
}

/// A place's size, or why it has none.
fn figure(figure: &StorageFigure, id: &ElementId) -> El {
    let t = &words().kit.setup.storage;
    let quiet = |text: &'static str| el(&STYLES, "figure quiet").tag("span").text(text);
    match *figure {
        StorageFigure::Measuring => el(&STYLES, "figure quiet")
            .tag("span")
            .on(div().id((id.clone(), "measuring")).role(Role::Status))
            .finish(|status| status.aria(live(Live::Polite)).observe().into_any_element())
            .text(t.measuring),
        StorageFigure::Missing => quiet(t.missing),
        StorageFigure::Failed => quiet(t.failed),
        StorageFigure::Done {
            bytes,
            approximate,
            unreadable,
        } => {
            let size = t.size(bytes);
            // What ran out of time, or couldn't all be read, is a lower bound either way: its words before the size,
            // smaller.
            let bound = approximate || unreadable > 0;
            let said = match bound {
                true => t.approximate(&size),
                false => size.clone(),
            };
            let at = match bound {
                true => said.rfind(&size).unwrap_or(0),
                false => 0,
            };
            let figure = el(&STYLES, "figure").tag("span");
            match bound && at > 0 {
                true => figure
                    .child(El::new().tag("small").text(said[..at].to_string()))
                    .text(size),
                false => figure.text(said),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! What `Storage.stories.tsx` plays that the gallery's plays don't read.

    use super::*;
    use crate::harness::*;

    /// `CopyRefused`.
    #[test]
    fn a_path_the_clipboard_refused_is_chosen_whole_to_copy_by_hand() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let place = serde_json::json!({
                "id": "profile",
                "title": "Profile",
                "path": "/home/me/.local/share/althar",
                "figure": { "state": "measuring" },
            });
            let places = vec![serde_json::from_value::<StoragePlaceRow>(place).unwrap()];
            Storage::new("storage", places)
                .copy(|_, _| Err(()))
                .into_any_element()
        });
        // From the keys: the button the last Tab comes to before Show is the one that copies.
        for _ in 0..6 {
            keys("tab", cx);
            keys("enter", cx);
            if named(cx, Role::TextInput, "Path, Profile").is_some() {
                break;
            }
        }
        for _ in 0..4 {
            frame(cx);
        }
        assert!(named(cx, Role::TextInput, "Path, Profile").is_some());
        cx.simulate_keystrokes("secondary-c");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref(), Some("/home/me/.local/share/althar"));
    }
}
