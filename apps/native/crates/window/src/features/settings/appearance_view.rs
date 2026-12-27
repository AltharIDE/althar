//! Appearance's sections under the theme (`AppearanceSection.tsx`, `EdgePicture.tsx`). In other apps: where what needs
//! the person shows while they work elsewhere, as the screen would look, each place a picture to choose where a Mac's
//! notch leaves a choice, and otherwise where it is, in words beside the picture; with nothing under way the pictures
//! show a busy moment, which the section says at its end. App icon, where there is a Dock: the Dock as it will look, over
//! the icons to choose from.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use althar_kit::css::{Module, el};
use althar_kit::foundations::{EdgeSpot, Logo, ProjectInk};
use althar_kit::primitives::{AppPicture, ChoiceOption, Choices, ChoicesLayout};
use althar_kit_home::{
    Brief, EdgeSheet, EdgeSheetProps, EdgeTone, EdgeWork, Island, IslandProps, NeedLine,
    NeedLineProps, NotchSize, ProjectRef,
};
use althar_kit_setup::control_center::DockPreview;
use althar_kit_setup::edge_mini::EdgeMini;
use althar_kit_setup::{EdgeHere, EdgePlaceOption, EdgePlaces, EdgeScene, SettingGroup};
use althar_words::types::EdgeSpotText;
use althar_words::words;
use gpui_kit::{AnyElement, Image, ImageFormat, IntoElement, ParentElement, SharedString};

use super::app_icon::AppIconModel;
use super::edge_place::{EdgePlaceModel, Spot};
use super::sections_view::failed;
use crate::features::edge::view::kit_project;
use crate::features::home::glance::EdgeGlance;
use crate::host::{AppIconChoice, EdgePlace};
use crate::shared::tasks::waiting::kind_words;

static STYLES: Module =
    Module::new("renderer/features/settings/appearance/AppearanceSection.module.css");

/// A call as the pictures draw it.
struct Line {
    id: SharedString,
    kind: SharedString,
    project: ProjectRef,
    title: SharedString,
    command: Option<SharedString>,
    brief: Option<SharedString>,
}

/// What waits on the person and how much is in progress, for the pictures.
struct Glance {
    waiting: u32,
    needs: Vec<Line>,
    work: EdgeWork,
    /// Nothing is under way: a moment that has some, so there is something to see.
    example: bool,
}

impl Glance {
    fn of(home: Option<EdgeGlance>) -> Glance {
        let Some(home) = home.filter(|home| !home.needs.is_empty() || home.work.in_progress > 0)
        else {
            return Glance::example();
        };
        Glance {
            waiting: home.waiting as u32,
            work: EdgeWork {
                in_progress: home.work.in_progress as u32,
                held: Some(home.work.held as u32),
            },
            needs: (home.needs.into_iter())
                .filter_map(|need| {
                    Some(Line {
                        project: kit_project(&need.project)?,
                        id: need.id.into(),
                        kind: need.kind.into(),
                        title: need.title.into(),
                        command: need.command.map(Into::into),
                        brief: need.brief.map(Into::into),
                    })
                })
                .collect(),
            example: false,
        }
    }

    fn example() -> Glance {
        let t = &words().app.settings.edge_example;
        let project = |seed: &'static str, ink, name: &'static str| ProjectRef {
            seed: seed.into(),
            ink,
            name: name.into(),
        };
        Glance {
            waiting: 2,
            work: EdgeWork {
                in_progress: 3,
                held: Some(1),
            },
            needs: vec![
                Line {
                    id: "e1".into(),
                    kind: kind_words::permission().into(),
                    project: project("kestrel", ProjectInk::Ochre, "Kestrel"),
                    title: t.publish.into(),
                    command: Some("npm publish --access public".into()),
                    brief: None,
                },
                Line {
                    id: "e2".into(),
                    kind: kind_words::ready().into(),
                    project: project("halyard", ProjectInk::Teal, "Halyard"),
                    title: t.retry.into(),
                    command: None,
                    brief: Some(t.brief.into()),
                },
            ],
            example: true,
        }
    }

    fn sheet(&self, tone: EdgeTone) -> EdgeSheet {
        let name = if tone == EdgeTone::Ink {
            "island"
        } else {
            "menu"
        };
        EdgeSheet::new(
            SharedString::from(format!("edge-picture-{name}")),
            EdgeSheetProps {
                waiting: self.waiting,
                work: self.work,
                tone,
            },
        )
        .needs(self.needs.iter().map(|need| {
            let mut line = NeedLine::new(
                SharedString::from(format!("edge-picture-{name}-{}", need.id)),
                NeedLineProps {
                    kind: need.kind.clone(),
                    project: need.project.clone(),
                    task: None,
                    title: need.title.clone(),
                    command: need.command.clone(),
                    answer: None,
                    focus_on_mount: false,
                },
            );
            if let Some(brief) = &need.brief {
                line = line.brief(Brief::Words(brief.clone()));
            }
            line.into_any_element()
        }))
    }

    /// Round the notch: the island open, as pointing at it opens it.
    fn island(&self) -> EdgeScene {
        let props = IslandProps {
            notch: NotchSize {
                width: 180.,
                height: 32.,
            },
            waiting: self.waiting,
            open: Some(true),
            ..IslandProps::default()
        };
        EdgeScene::new("edge-island")
            .notch(true)
            .top(Island::new("edge-picture", props).sheet(self.sheet(EdgeTone::Ink)))
    }

    /// In the menu bar: the mark with its count, and its sheet open under it.
    fn menu(&self) -> EdgeScene {
        let mut scene = EdgeScene::new("edge-menu").menu_item(Logo::new().size(12.));
        if self.waiting > 0 {
            scene = scene.menu_item_words(self.waiting.to_string());
        }
        scene.sheet(self.sheet(EdgeTone::Paper))
    }
}

/// How tall a place's picture is where there are two to choose between.
const CHOSEN_BETWEEN: f32 = 260.;

fn said(spot: Spot) -> (EdgeSpot, &'static EdgeSpotText) {
    let t = &words().app.shared.edge.spots;
    match spot {
        Spot::Island => (EdgeSpot::Island, &t.island),
        Spot::MenuBesideNotch => (EdgeSpot::MenuBesideNotch, &t.menu_beside_notch),
        Spot::MenuBar => (EdgeSpot::MenuBar, &t.menu_bar),
        Spot::WindowsTray => (EdgeSpot::WindowsTray, &t.windows_tray),
        Spot::LinuxTray => (EdgeSpot::LinuxTray, &t.linux_tray),
        Spot::WindowOnly => (EdgeSpot::WindowOnly, &t.window_only),
    }
}

/// Where Althar shows while the person is in another app: the places to choose between, or where it is, as the screen
/// would look. None until the computer says what it has: a place drawn then would be a guess.
pub fn in_other_apps(model: &Rc<EdgePlaceModel>, home: Option<EdgeGlance>) -> Option<AnyElement> {
    let spot = model.spot()?;
    let t = &words().app.settings.setting;
    let glance = Glance::of(home);
    let (drawn, here) = said(spot);
    let mut group = SettingGroup::new("in-other-apps", t.edge).note(t.edge_note);
    if glance.example {
        group = group.action(el(&STYLES, "example").tag("span").text(t.examples));
    }
    group = if spot.choosing() {
        let places = &words().app.shared.edge.places;
        let options = vec![
            EdgePlaceOption::new(
                "island",
                places.island.title,
                glance.island().height(CHOSEN_BETWEEN),
            )
            .note(places.island.note),
            EdgePlaceOption::new(
                "menu",
                places.menu.title,
                glance.menu().height(CHOSEN_BETWEEN),
            )
            .note(places.menu.note),
        ];
        let value = match spot {
            Spot::MenuBesideNotch => "menu",
            _ => "island",
        };
        let choosing = model.clone();
        group.child(
            EdgePlaces::new("edge-places", t.edge, options, Some(value.into())).on_change(
                move |place, _, _| {
                    choosing.choose(match place.as_ref() {
                        "menu" => EdgePlace::Menu,
                        _ => EdgePlace::Island,
                    });
                },
            ),
        )
    } else {
        // A Mac's menu bar as it would be, the sheet open; elsewhere the system's edge, larger.
        let picture = match spot {
            Spot::MenuBar => glance.menu().into_any_element(),
            _ => EdgeMini::new(drawn).scale(2.6).into_any_element(),
        };
        let mut place = EdgeHere::new(here.title, picture)
            .class(&STYLES, "here")
            .note(here.note);
        if let Some(why) = here.why {
            place = place.why(why);
        }
        group.child(place)
    };
    Some(
        group
            .children(failed("edge-failed", model.failed(), t.failed))
            .into_any_element(),
    )
}

/// How wide the app's icon is in a tile (`.picture`) and in the Dock over them (`.dockIcon`).
const IN_A_TILE: f32 = 56.;
const IN_THE_DOCK: f32 = 52.;

/// An icon by the name Settings shows it under.
fn icon_title(id: &str) -> &'static str {
    let t = &words().app.shared.app_icons;
    match id {
        "cobalt-dark" => t.cobalt_dark,
        "paper" => t.paper,
        "ink" => t.ink,
        "solid" => t.solid,
        "solid-dark" => t.solid_dark,
        "first-snow" => t.first_snow,
        "silent-night" => t.silent_night,
        "jumper" => t.jumper,
        "fireside" => t.fireside,
        "cranberry" => t.cranberry,
        "spruce" => t.spruce,
        _ => t.cobalt,
    }
}

/// An icon's picture, `side` px wide, read once.
fn icon_picture(icon: &AppIconChoice, side: f32) -> AppPicture {
    thread_local! {
        static PICTURES: RefCell<HashMap<&'static str, Arc<Image>>> = RefCell::default();
    }
    let picture = PICTURES.with_borrow_mut(|pictures| {
        (pictures.entry(icon.id))
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Png, icon.picture.to_vec())))
            .clone()
    });
    AppPicture::new(side, move |window, cx| {
        picture.clone().use_render_image(window, cx)
    })
}

/// The app's icon, where there is a Dock to show it in: the Dock as it will look, and the icons to choose from under it.
pub fn app_icon(model: &Rc<AppIconModel>) -> Option<AnyElement> {
    let (offered, chosen) = model.now();
    let chosen = chosen?;
    let t = &words().app.settings.setting;
    let options = (offered.iter())
        .map(|icon| {
            ChoiceOption::new(icon.id, icon_title(icon.id)).picture(icon_picture(icon, IN_A_TILE))
        })
        .collect();
    let choosing = model.clone();
    let icons = el(&STYLES, "icons")
        .child(
            el(&STYLES, "dock").element(
                DockPreview::new(
                    chosen.id.to_string(),
                    icon_picture(&chosen, IN_THE_DOCK).lifted(),
                )
                .icon(),
            ),
        )
        .element(
            Choices::new("app-icon", options, Some(chosen.id.into()))
                .label(t.icon)
                .layout(ChoicesLayout::Tiles)
                .class(&STYLES, "iconChoices")
                .on_change(move |icon, _, _| choosing.choose(&icon)),
        );
    Some(
        SettingGroup::new("app-icon-group", t.icon)
            .note(words().app.settings.appearance.icon_more)
            .child(icons)
            .children(failed("icon-failed", model.failed(), t.icon_failed))
            .into_any_element(),
    )
}
