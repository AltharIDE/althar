//! `SettingDrill`: what a settings page keeps, opened: the page's sections give way to it, in place, under its name
//! and a round way back, as Computers opens a computer. Nothing opens beside it or over it.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::IconName,
    observe::ObservePart as _,
    primitives::{Heading, HeadingLevel, IconButton, IconButtonSize},
};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

use super::PARTS;
use crate::said::Said;

/// `ControlCenter.module.css`, whose opened module (`ControlDetail`) the drill is drawn as.
static CONTROL: Module = Module::new("setup/ControlCenter/ControlCenter.module.css");

type Back = Rc<dyn Fn(&mut Window, &mut App)>;

/// A thing a page keeps, opened in place of the page.
///
/// It is the Control Center's `ControlDetail` round its body. Until that part is ported with the rest of the Control
/// Center, its head is drawn here from the same module: the round way back (its chevron turned as `.back svg` turns
/// it, half a turn, so the chevron pointing left), the title and the quiet word at the head's end. The web brings it
/// into view as it opens (`scrollIntoView({ block: 'nearest' })`) and puts focus on its title where focus was lost;
/// neither is done here yet.
#[derive(IntoElement)]
pub struct SettingDrill {
    id: ElementId,
    title: SharedString,
    /// Where the way back goes: the page's name.
    back: SharedString,
    aside: Option<Said>,
    on_back: Option<Back>,
    heading_level: HeadingLevel,
    body: AnyElement,
}

impl SettingDrill {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        back: impl Into<SharedString>,
        body: impl IntoElement,
    ) -> SettingDrill {
        SettingDrill {
            id: id.into(),
            title: title.into(),
            back: back.into(),
            aside: None,
            on_back: None,
            heading_level: HeadingLevel::H2,
            body: body.into_any_element(),
        }
    }

    /// A quiet word at the head's end.
    pub fn aside(mut self, aside: impl Into<Said>) -> SettingDrill {
        self.aside = Some(aside.into());
        self
    }

    pub fn on_back(mut self, on_back: impl Fn(&mut Window, &mut App) + 'static) -> SettingDrill {
        self.on_back = Some(Rc::new(on_back));
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> SettingDrill {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for SettingDrill {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let mut back = IconButton::new((id.clone(), "back"), IconName::ChevronL, self.back)
            .size(IconButtonSize::Small);
        if let Some(on_back) = self.on_back {
            back = back.on_click(move |_, window, cx| on_back(window, cx));
        }
        el(&PARTS, "drill").id(id.clone()).child(
            el(&CONTROL, "detail")
                .on(div().id((id.clone(), "detail")))
                // Named as the web's motion names it, by its class: it grows in as it opens.
                .finish(|detail| detail.part("detail").into_any_element())
                .child(
                    el(&CONTROL, "detailHead")
                        .tag("header")
                        // A `<header>` outside any section or article is a banner, as Chromium's tree has it; on a
                        // settings page it is inside the page's section, and isn't one.
                        .when(!super::in_settings_page(), |head| {
                            head.on(div().id((id.clone(), "head")).role(gpui_kit::Role::Banner))
                                .observed()
                        })
                        .child(el(&CONTROL, "back").tag("button").styling(back))
                        .child(el(&CONTROL, "detailTitle").tag("h2").styling(Heading::new(
                            (id, "title"),
                            self.heading_level,
                            self.title,
                        )))
                        .when_some(self.aside, |head, aside| {
                            head.child(aside.into(el(&CONTROL, "detailAside").tag("span")))
                        }),
                )
                .child(el(&PARTS, "drillBody").element(self.body)),
        )
    }
}
