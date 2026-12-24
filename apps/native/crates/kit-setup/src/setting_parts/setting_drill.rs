//! `SettingDrill`: what a settings page keeps, opened: the page's sections give way to it, in place, under its name
//! and a round way back, as Computers opens a computer. Nothing opens beside it or over it.

use std::rc::Rc;

use althar_kit::{css::el, primitives::HeadingLevel};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled as _, Window, canvas,
};

use super::PARTS;
use crate::{control_center::ControlDetail, said::Said};

/// `.drill`'s `scroll-margin-top`: how far under the page's top it comes to stand.
const KEPT_CLEAR: f32 = 28.;

type Back = Rc<dyn Fn(&mut Window, &mut App)>;

/// A thing a page keeps, opened in place of the page.
///
/// It is the Control Center's [`ControlDetail`] round its body. It comes into view as it opens, and its title takes the
/// focus where that was lost.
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
    takes_focus: bool,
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
            takes_focus: false,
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

    /// It stands in place of what was pressed to open it, which is gone with the focus still on it: its title takes
    /// the focus as it opens, whatever held it.
    pub fn takes_focus(mut self) -> SettingDrill {
        self.takes_focus = true;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> SettingDrill {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for SettingDrill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let opened = window.use_keyed_state((id.clone(), "drilled"), cx, |_, _| false);
        let first = !*opened.read(cx);
        if first {
            opened.update(cx, |opened, _| *opened = true);
        }
        // Opened from low on a long page: what opened comes to where the eye is, once it is known where that is.
        let brings = (super::page_scroll().filter(|_| first)).map(|scroll| {
            canvas(
                move |bounds, window, _| {
                    super::in_settings_page::into_view(&scroll, bounds, KEPT_CLEAR);
                    window.on_next_frame(|window, _| window.refresh());
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0()
        });
        let mut drill = el(&PARTS, "drill").id(id.clone());
        if let Some(brings) = brings {
            drill = drill.style("position", "relative").element(brings);
        }
        let mut detail = ControlDetail::new(id, self.title)
            .back(self.back)
            .heading_level(self.heading_level)
            .takes_focus(self.takes_focus);
        if let Some(on_back) = self.on_back {
            detail = detail.on_back(move |_, window, cx| on_back(window, cx));
        }
        if let Some(aside) = self.aside {
            detail = detail.aside_said(aside);
        }
        drill.element(detail.child(el(&PARTS, "drillBody").element(self.body)))
    }
}
