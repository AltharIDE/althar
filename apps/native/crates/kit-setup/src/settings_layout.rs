//! `setup/SettingsLayout`: a page of settings, laid out alike wherever there is one.

use althar_kit::{
    css::{Module, el},
    primitives::{Heading, HeadingLevel},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};

use crate::{
    said::Said,
    setting_parts::{InSettingsPage, SettingInfo},
};

static STYLES: Module = Module::new("setup/SettingsLayout/SettingsLayout.module.css");

/// A page of settings, laid out alike wherever there is one (Althar's own, a project's): down the side, the way to
/// each page, a `SettingsNav` and what goes with it; beside it, the page open, on the canvas. A page is its title,
/// with an ⓘ for what it is for, and its sections under it, each a name and its rows on a white panel. Never a lede:
/// hierarchy comes from four sizes of type and space. The side stays in sight while a long page scrolls; on a narrow
/// window it goes over the page.
#[derive(IntoElement)]
pub struct SettingsLayout {
    id: ElementId,
    side: AnyElement,
    banner: Option<AnyElement>,
    /// The page open, by its id: another is a sheet of its own, so nothing half done in one carries over to the next.
    section: SharedString,
    title: SharedString,
    lede: Option<Said>,
    action: Option<AnyElement>,
    body: AnyElement,
    heading_level: HeadingLevel,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl SettingsLayout {
    /// The page `section`, named `title`, with `side` down its side and `body` on it.
    pub fn new(
        id: impl Into<ElementId>,
        section: impl Into<SharedString>,
        title: impl Into<SharedString>,
        side: impl IntoElement,
        body: impl IntoElement,
    ) -> SettingsLayout {
        SettingsLayout {
            id: id.into(),
            side: side.into_any_element(),
            banner: None,
            section: section.into(),
            title: title.into(),
            lede: None,
            action: None,
            body: body.into_any_element(),
            heading_level: HeadingLevel::H1,
            style: StyleRefinement::default(),
        }
    }

    /// Across the top of the page, above both columns: what holds for all of Settings.
    pub fn banner(mut self, banner: impl IntoElement) -> SettingsLayout {
        self.banner = Some(banner.into_any_element());
        self
    }

    /// What the page is for, under its title's ⓘ.
    pub fn lede(mut self, lede: impl Into<Said>) -> SettingsLayout {
        self.lede = Some(lede.into());
        self
    }

    /// What is done for the whole page, at the end of its title.
    pub fn action(mut self, action: impl IntoElement) -> SettingsLayout {
        self.action = Some(action.into_any_element());
        self
    }

    /// The title's rank: the page's own, or one under the heading of what the settings are of.
    pub fn heading_level(mut self, level: HeadingLevel) -> SettingsLayout {
        self.heading_level = level;
        self
    }
}

impl Styled for SettingsLayout {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SettingsLayout {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        // The sheet is keyed by its section, as the web's `key={section}`: what it keeps goes with it.
        let sheet: ElementId = (id.clone(), self.section.clone()).into();
        let about = words().kit.setup.settings_layout.about(&self.title);
        let page = el(&STYLES, "page")
            .id(id.clone())
            .on(div().id(id.clone()).overflow_y_scroll())
            .refine(&self.style)
            .when_some(self.banner, |page, banner| page.element(banner))
            .child(
                el(&STYLES, "columns")
                    .child(
                        // `position: sticky; top: 28px` keeps the side in sight while a long page scrolls. The kit's
                        // CSS lays a sticky element out as a relative one, which its `top` would move down the
                        // page: until it sticks, the side stands where it falls, its `top` unset here.
                        el(&STYLES, "side")
                            .tag("aside")
                            .style("top", "0")
                            .on(div().id((id.clone(), "side")).role(Role::Complementary))
                            .observed()
                            .element(self.side),
                    )
                    .child(
                        el(&STYLES, "main")
                            .tag("main")
                            .on(div().id((id.clone(), "main")).role(Role::Main))
                            .observed()
                            .child(
                                // A region named by its title, as a panel was: a page is found by its name.
                                el(&STYLES, "sheet")
                                    .tag("section")
                                    .attr("data-section", self.section)
                                    .on(div()
                                        .id(sheet.clone())
                                        .role(Role::Region)
                                        .aria_label(self.title.clone()))
                                    .observed()
                                    .child(
                                        el(&STYLES, "head")
                                            .tag("header")
                                            .child(el(&STYLES, "title").tag("h1").styling(
                                                Heading::new(
                                                    (sheet.clone(), "title"),
                                                    self.heading_level,
                                                    self.title,
                                                ),
                                            ))
                                            .when_some(self.lede, |head, lede| {
                                                head.element(
                                                    SettingInfo::new(
                                                        (sheet.clone(), "about"),
                                                        lede,
                                                    )
                                                    .label(about),
                                                )
                                            })
                                            .when_some(self.action, |head, action| {
                                                head.child(el(&STYLES, "action").element(action))
                                            }),
                                    )
                                    .child(el(&STYLES, "body").element(self.body)),
                            ),
                    ),
            );
        InSettingsPage::provide(page)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{ParentElement as _, Role, div};

    use super::*;
    use crate::harness::{app, named, open, painted};

    #[test]
    fn heads_a_section_without_a_lede_by_its_title_alone() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            SettingsLayout::new(
                "settings",
                "general",
                "General",
                div().child("Sections"),
                div().child("Keep awake"),
            )
            .into_any_element()
        });
        assert!(named(cx, Role::Heading, "General").is_some());
        assert!(painted(cx).contains("Keep awake"));
    }
}
