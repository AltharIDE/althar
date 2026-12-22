//! `screens/ComingNext`: what's on the roadmap, for the person to shape. Each thing as a card with the thing drawn
//! working ([`picture`]), where the kit draws it: the first, what is being built, largest, then what's next and later. On
//! each, where to say what you'd need from it; then where to say what's missing. No dates, and no votes: a vote needs
//! somewhere to be kept.

use althar_kit::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark, Icon, IconName},
    primitives::{HeadingLevel, LiveDot},
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, canvas, div,
};
use serde::Deserialize;

pub(crate) mod picture;

pub use picture::RoadmapPicture;

use crate::whats_new::{heading, link, listed, region, sub};

static STYLES: Module = Module::new("screens/ComingNext/ComingNext.module.css");

/// Narrower than this, the first card is one of the rest (`@container news`), its picture drawn smaller.
const NARROW: f32 = 960.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoadmapStage {
    Now,
    Next,
    Later,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RoadmapItem {
    pub title: SharedString,
    pub detail: SharedString,
    pub stage: RoadmapStage,
    #[serde(default)]
    pub picture: Option<RoadmapPicture>,
    /// Where to say what you'd need from it.
    pub say: SharedString,
}

/// Coming next.
#[derive(IntoElement)]
pub struct ComingNext {
    id: ElementId,
    items: Vec<RoadmapItem>,
    suggest: SharedString,
    talk: SharedString,
    style: StyleRefinement,
}

impl ComingNext {
    /// `items`, the first drawn largest: what's being built; `suggest`, where to suggest something that isn't here, and
    /// `talk`, where to talk it over.
    pub fn new(
        id: impl Into<ElementId>,
        items: Vec<RoadmapItem>,
        suggest: impl Into<SharedString>,
        talk: impl Into<SharedString>,
    ) -> ComingNext {
        ComingNext {
            id: id.into(),
            items,
            suggest: suggest.into(),
            talk: talk.into(),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for ComingNext {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn svg(class: &'static str, icon: IconName, size: f32) -> El {
    el(&STYLES, class)
        .tag("svg")
        .styling(Icon::new(icon).size(size))
}

impl RenderOnce for ComingNext {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, id) = (&words().kit.screens.coming_next, self.id);
        let narrow = window.use_keyed_state(sub(&id, "narrow"), cx, |_, _| false);
        let small = *narrow.read(cx);
        let measured = canvas(
            move |bounds, window, cx| {
                let now = f32::from(bounds.size.width) < NARROW;
                if *narrow.read(cx) != now {
                    narrow.update(cx, |narrow, _| *narrow = now);
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .size_full();
        let mut cards = Vec::new();
        for (i, one) in self.items.into_iter().enumerate() {
            let card = ElementId::from((id.clone(), format!("card-{i}")));
            let stage = match one.stage {
                RoadmapStage::Now => ("now", t.stages.now),
                RoadmapStage::Next => ("next", t.stages.next),
                RoadmapStage::Later => ("later", t.stages.later),
            };
            let meta = el(&STYLES, "meta").tag("p").child(
                el(&STYLES, "stage")
                    .tag("span")
                    .attr("data-stage", stage.0)
                    .when(one.stage == RoadmapStage::Now, |stage| {
                        stage.element(LiveDot::new(sub(&card, "live")).pulse(true))
                    })
                    .text(stage.1),
            );
            let say = link(
                &STYLES,
                "say",
                sub(&card, "say"),
                &one.say,
                t.say.into(),
                window,
                cx,
            );
            let say = say.map(|say| {
                say.child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Comment).size(13.)),
                )
                .text(t.say)
                .child(svg("out", IconName::External, 11.))
            });
            let near = match (i, small, one.picture) {
                (0, false, Some(RoadmapPicture::Phone)) => 2.3,
                (0, true, Some(RoadmapPicture::Phone)) => 1.5,
                (0, false, _) => 1.45,
                _ => 1.,
            };
            let picture = (one.picture).map(|picture| {
                picture::drawn(picture, &sub(&card, "picture"), near, cx).class(&STYLES, "picture")
            });
            let title = sub(&card, "title");
            let body = el(&STYLES, "body")
                .child(meta)
                .child(heading(&STYLES, "name", title, HeadingLevel::H2, one.title))
                .child(el(&STYLES, "detail").tag("p").text(one.detail))
                .when_some(say, El::child);
            cards.push(
                listed(el(&STYLES, "card"), card, "li")
                    .when(i == 0, |card| card.class(&STYLES, "top"))
                    .when_some(picture, El::child)
                    .child(body),
            );
        }
        let mut way = |name: &'static str, href: &SharedString, said: &'static str, mark: El| {
            let way = link(
                &STYLES,
                "way",
                sub(&id, name),
                href,
                said.into(),
                window,
                cx,
            )?;
            Some(way.child(mark).text(said))
        };
        let github = El::new()
            .tag("svg")
            .styling(BrandMark::new(Brand::GitHub).size(14.));
        let comment = El::new()
            .tag("svg")
            .styling(Icon::new(IconName::Comment).size(14.));
        let suggest = way("suggest", &self.suggest, t.suggest, github);
        let talk = way("talk", &self.talk, t.talk, comment);
        let missing = region(&STYLES, "missing", sub(&id, "missing"), t.missing)
            .child(
                el(&STYLES, "missingIcon")
                    .tag("span")
                    .element(Icon::new(IconName::Plus).size(18.)),
            )
            .child(
                el(&STYLES, "missingWords")
                    .tag("span")
                    .child(heading(
                        &STYLES,
                        "missingTitle",
                        sub(&id, "missing-title"),
                        HeadingLevel::H2,
                        t.missing,
                    ))
                    .child(El::new().tag("span").text(t.missing_line)),
            )
            .when_some(suggest, El::child)
            .when_some(talk, El::child);
        el(&STYLES, "page")
            .on(div().id(id.clone()).overflow_y_scroll())
            .refine(&self.style)
            .element(measured)
            .child(
                el(&STYLES, "head")
                    .tag("header")
                    .on(div().id(sub(&id, "head")).role(Role::Banner))
                    .observed()
                    .child(heading(
                        &STYLES,
                        "title",
                        sub(&id, "title"),
                        HeadingLevel::H1,
                        t.title,
                    ))
                    .child(el(&STYLES, "why").tag("p").text(t.why)),
            )
            .child(listed(el(&STYLES, "cards"), sub(&id, "cards"), "ol").children(cards))
            // Its width is `calc(100% - 64px)`, which the engine doesn't read: it fills a box 32px in at either side.
            .child(
                El::new()
                    .style("padding", "0 32px")
                    .child(missing.style("width", "100%")),
            )
    }
}
