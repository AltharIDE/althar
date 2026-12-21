//! `home/EdgeSheet`: what the edge of the screen opens to while the person works in another app: only what needs them,
//! across every project. A head says how many, with the way into Althar; then each call as a [`crate::NeedLine`],
//! answered in place where a click will do; and at the foot one quiet line for the work in progress. Paper under
//! Althar's item in the menu bar; ink in the island, the notch's black (`.ink`, which sets the terminal's words and
//! lighter lines as custom properties for everything it holds).

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    primitives::{LinkButton, LiveDot, Problem, ProblemSize, provided},
};
use althar_words::{args::KitHomeEdgeSheetWorkWork, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::NeedList;

static STYLES: Module = Module::new("home/EdgeSheet/EdgeSheet.module.css");

/// Given by a part that is a section (the island), whose header and footer aren't the page's banner and contentinfo.
pub struct InSection;

/// The work in progress, counted for the foot: how many, and of those, how many are held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeWork {
    pub in_progress: u32,
    #[serde(default)]
    pub held: Option<u32>,
}

/// Paper, under the menu bar's item; ink, in the island.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeTone {
    #[default]
    Paper,
    Ink,
}

/// What a story's JSON gives the sheet beside its slots and handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct EdgeSheetProps {
    /// How many wait on you, for the head.
    pub waiting: u32,
    pub work: EdgeWork,
    pub tone: EdgeTone,
}

/// What a press does.
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the edge of the screen opens to.
#[derive(IntoElement)]
pub struct EdgeSheet {
    id: ElementId,
    props: EdgeSheetProps,
    needs: Vec<AnyElement>,
    failure: Option<AnyElement>,
    on_open_app: Option<Act>,
    style: StyleRefinement,
}

impl EdgeSheet {
    pub fn new(id: impl Into<ElementId>, props: EdgeSheetProps) -> EdgeSheet {
        EdgeSheet {
            id: id.into(),
            props,
            needs: Vec::new(),
            failure: None,
            on_open_app: None,
            style: StyleRefinement::default(),
        }
    }

    /// What waits on the person: need lines, and lines for the calls just answered.
    pub fn needs(mut self, needs: impl IntoIterator<Item = AnyElement>) -> EdgeSheet {
        self.needs = needs.into_iter().collect();
        self
    }

    /// What went wrong, said as a problem under the head.
    pub fn failure(mut self, failure: impl IntoElement) -> EdgeSheet {
        self.failure = Some(failure.into_any_element());
        self
    }

    /// The way into Althar, in the head.
    pub fn on_open_app(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> EdgeSheet {
        self.on_open_app = Some(Rc::new(open));
        self
    }
}

impl Styled for EdgeSheet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for EdgeSheet {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.home.edge_sheet;
        let id = self.id;
        let EdgeSheetProps {
            waiting,
            work,
            tone,
        } = self.props;
        let said = match waiting > 0 {
            true => text.waiting(waiting as f64),
            false => text.rest.to_owned(),
        };
        // A header and a footer are the page's banner and contentinfo, but not inside a section.
        let landmarks = provided::<InSection>().is_none();
        let head = el(&STYLES, "head")
            .tag("header")
            .when(landmarks, |head| {
                head.on(div().id((id.clone(), "head")).role(Role::Banner))
                    .observed()
            })
            .child(
                el(&STYLES, "title")
                    .tag("h2")
                    .on(div()
                        .id((id.clone(), "title"))
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(said.clone()))
                    .observed()
                    .when(waiting > 0, |title| {
                        title.element(LiveDot::new((id.clone(), "dot")).signal(true))
                    })
                    .text(said),
            )
            .when_some(self.on_open_app, |head, open| {
                head.child(
                    el(&STYLES, "openApp").styling(
                        LinkButton::new((id.clone(), "open-app"), text.open_app)
                            .on_click(move |_, window, cx| open(window, cx)),
                    ),
                )
            });
        let foot = text.work(&KitHomeEdgeSheetWorkWork {
            in_progress: work.in_progress as f64,
            held: work.held.map(|held| held as f64),
        });
        el(
            &STYLES,
            if tone == EdgeTone::Ink {
                "sheet ink"
            } else {
                "sheet"
            },
        )
        .refine(&self.style)
        .child(head)
        .when_some(self.failure, |sheet, failure| {
            sheet.child(
                el(&STYLES, "failure").element(
                    Problem::new((id.clone(), "failure"), failure).size(ProblemSize::Small),
                ),
            )
        })
        .when(!self.needs.is_empty(), |sheet| {
            sheet.child(
                NeedList::new((id.clone(), "needs"), self.needs)
                    .bare(true)
                    .el()
                    .class(&STYLES, "calls"),
            )
        })
        .child(
            el(&STYLES, "foot")
                .tag("footer")
                .when(landmarks, |foot| {
                    foot.on(div().id((id.clone(), "foot")).role(Role::ContentInfo))
                        .observed()
                })
                .text(foot),
        )
    }
}
