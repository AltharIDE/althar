//! `setup/SettingsLayout`: a page of settings, laid out alike wherever there is one.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    primitives::{Heading, HeadingLevel, Provide},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window,
    div, prelude::FluentBuilder as _,
};

use crate::{
    said::Said,
    setting_parts::{InSection, InSettingsPage, SettingInfo},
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
    /// How far it has scrolled, where its sections are drawn apart yet scroll as one page.
    scroll: Option<ScrollHandle>,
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
            scroll: None,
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

    /// How far the page has scrolled, held by who draws each section as a screen of its own: another section opens where
    /// the last stood, as the web's one page does.
    pub fn scroll(mut self, scroll: ScrollHandle) -> SettingsLayout {
        self.scroll = Some(scroll);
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let scroll = window
            .use_keyed_state((id.clone(), "scroll"), cx, |_, _| {
                self.scroll.unwrap_or_default()
            })
            .read(cx)
            .clone();
        // The sheet is keyed by its section, as the web's `key={section}`: what it keeps goes with it.
        let sheet: ElementId = (id.clone(), self.section.clone()).into();
        let about = words().kit.setup.settings_layout.about(&self.title);
        let page = el(&STYLES, "page")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .slides())
            .refine(&self.style)
            .when_some(self.banner, |page, banner| page.element(banner))
            .child(
                el(&STYLES, "columns")
                    .child(
                        el(&STYLES, "side")
                            .tag("aside")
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
        InSettingsPage::scrolled(scroll, Provide::new(Rc::new(InSection), page))
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{ParentElement as _, Role, div, point, px};

    use super::*;
    use crate::harness::{app, frame, named, open, painted};

    /// Down a long page the side stays where it stood, 28px under its top, and at the page's end goes with it.
    #[test]
    fn the_side_goes_down_with_the_page_and_stops_at_its_end() {
        let mut app = app();
        let scroll = ScrollHandle::new();
        let held = scroll.clone();
        let cx = open(&mut app, move |_, _| {
            let side = div().h(px(200.)).child("The side");
            let body = div().h(px(2000.)).child("The page");
            SettingsLayout::new("settings", "general", "General", side, body)
                .scroll(held.clone())
                .size_full()
                .into_any_element()
        });
        frame(cx);
        let mut stands = |down: f32| {
            scroll.set_offset(point(px(0.), px(-down)));
            cx.update(|window, _| window.refresh());
            frame(cx);
            let nodes = crate::harness::nodes(cx);
            let side = (nodes.iter()).find(|node| node.node.role() == Role::Complementary);
            side.expect("the side").bounds.top() - scroll.bounds().top()
        };
        let [first, further] = [stands(0.), stands(700.)];
        assert_eq!(first, px(28.));
        assert_eq!(further, px(28.));
        let end = f32::from(scroll.max_offset().y);
        assert!(stands(end) <= px(28.));
    }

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

    /// Another section where the page stood scrolled: the side stands where that section's own height puts it, without
    /// anything more moving.
    #[test]
    fn the_side_stands_by_the_section_open_now() {
        let tall = Rc::new(Cell::new(400.));
        let scroll = ScrollHandle::new();
        let (drawn, handle) = (tall.clone(), scroll.clone());
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            SettingsLayout::new(
                "settings",
                "tasks",
                "Tasks",
                div().h(gpui_kit::px(600.)).child("Sections"),
                div().h(gpui_kit::px(drawn.get())).child("Rows"),
            )
            .scroll(handle.clone())
            .h(gpui_kit::px(500.))
            .into_any_element()
        });
        scroll.set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-60.)));
        frame(cx);
        let side = |cx: &mut gpui_kit::VisualTestContext| {
            f32::from(
                crate::harness::of_role(cx, Role::Complementary)[0]
                    .bounds
                    .origin
                    .y,
            )
        };
        let short = side(cx);
        tall.set(2000.);
        // The frame that shows it, and the one its height asks for.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        frame(cx);
        cx.update(|window, _| window.refresh());
        let long = side(cx);
        assert_eq!(long - short, 60.);
    }

    /// A list opened in place of a page's rows comes to where the eye is: its head under the page's top where it is longer
    /// than the window; and the page stands at its top where it all shows, wherever it stood.
    #[test]
    fn what_a_page_opens_comes_to_the_eye() {
        for (tall, stood, stands) in [(900., 0., Some(28.)), (60., 700., None), (60., 0., None)] {
            let opened = Rc::new(Cell::new(false));
            let scroll = ScrollHandle::new();
            let (drawn, handle) = (opened.clone(), scroll.clone());
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let body = match drawn.get() {
                    true => crate::SettingDrill::new(
                        "drill",
                        "Full access",
                        "Rules",
                        div().h(px(tall)).child("Its commands"),
                    )
                    .into_any_element(),
                    false => div().h(px(2000.)).child("Rows").into_any_element(),
                };
                SettingsLayout::new("settings", "rules", "Rules", div().child("Sections"), body)
                    .scroll(handle.clone())
                    .h(px(500.))
                    .into_any_element()
            });
            scroll.set_offset(point(px(0.), px(-stood)));
            cx.update(|window, _| window.refresh());
            frame(cx);
            opened.set(true);
            cx.update(|window, _| window.refresh());
            frame(cx);
            // It has grown in.
            crate::harness::after(std::time::Duration::from_millis(600), cx);
            let head = named(cx, Role::Heading, "Full access").expect("its head");
            let under = f32::from(head.bounds.top() - scroll.bounds().top());
            match stands {
                // The head's words stand a few pixels into it.
                Some(at) => assert!((at..at + 12.).contains(&under), "{tall} {stood}: {under}"),
                None => assert_eq!(f32::from(scroll.offset().y), 0.),
            }
        }
    }
}
