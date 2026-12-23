//! `setup/SettingsLayout`: a page of settings, laid out alike wherever there is one.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::{
    css::{Module, el, el::media},
    primitives::{Heading, HeadingLevel, Provide},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window,
    canvas, div, prelude::FluentBuilder as _,
};

use crate::{
    said::Said,
    setting_parts::{InSection, InSettingsPage, SettingInfo},
};

static STYLES: Module = Module::new("setup/SettingsLayout/SettingsLayout.module.css");

/// How far the page has scrolled, and how tall its side and its page were last laid out: where the side stands.
#[derive(Default)]
struct Sticks {
    scroll: ScrollHandle,
    side: Cell<f32>,
    main: Cell<f32>,
}

impl Sticks {
    /// How far down the side stands from where it falls: as far as the page has scrolled, and no further than its end.
    fn top(&self) -> f32 {
        stuck(
            -f32::from(self.scroll.offset().y),
            self.side.get(),
            self.main.get(),
        )
    }
}

fn stuck(scrolled: f32, side: f32, main: f32) -> f32 {
    scrolled.min(main - side).max(0.)
}

/// What tells how tall the part it is put in is, filling it unseen. The side is laid by what was told the frame before, so
/// another height draws one more: a section opened where a longer or a shorter one stood has the side where it belongs.
fn measuring(kept: Rc<Sticks>, which: fn(&Sticks) -> &Cell<f32>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let tall = f32::from(bounds.size.height);
            if which(&kept).replace(tall) != tall {
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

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
        let kept = window
            .use_keyed_state((id.clone(), "sticks"), cx, |_, _| {
                Rc::new(Sticks {
                    scroll: self.scroll.unwrap_or_default(),
                    ..Sticks::default()
                })
            })
            .read(cx)
            .clone();
        // Narrow, the side goes over the page and scrolls away with it (`@media (width < 820px)`).
        let narrow = media(window, cx).viewport.0 < 820.;
        let top = if narrow { 0. } else { kept.top() };
        // The sheet is keyed by its section, as the web's `key={section}`: what it keeps goes with it.
        let sheet: ElementId = (id.clone(), self.section.clone()).into();
        let about = words().kit.setup.settings_layout.about(&self.title);
        let page = el(&STYLES, "page")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .overflow_y_scroll()
                .track_scroll(&kept.scroll))
            .refine(&self.style)
            .when_some(self.banner, |page, banner| page.element(banner))
            .child(
                el(&STYLES, "columns")
                    .child(
                        // `position: sticky; top: 28px` keeps the side in sight while a long page scrolls. The kit's
                        // CSS lays a sticky element out as a relative one, so its `top` is how far it has gone down
                        // with the page, never past the page's own end.
                        el(&STYLES, "side")
                            .tag("aside")
                            .style("top", format!("{top}px"))
                            .on(div().id((id.clone(), "side")).role(Role::Complementary))
                            .observed()
                            .element(self.side)
                            .element(measuring(kept.clone(), |kept| &kept.side)),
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
                            )
                            .element(measuring(kept.clone(), |kept| &kept.main)),
                    ),
            );
        InSettingsPage::scrolled(kept.scroll.clone(), Provide::new(Rc::new(InSection), page))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{ParentElement as _, Role, div};

    use super::*;
    use crate::harness::{app, frame, named, open, painted};

    #[test]
    fn the_side_goes_down_with_the_page_and_stops_at_its_end() {
        assert_eq!(stuck(0., 400., 1000.), 0.);
        assert_eq!(stuck(250., 400., 1000.), 250.);
        assert_eq!(stuck(900., 400., 1000.), 600.);
        // Taller than the page: it scrolls with it.
        assert_eq!(stuck(250., 700., 300.), 0.);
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
}
