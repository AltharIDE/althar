//! `setup/ReviewSeal`: whether a pull request Althar opens says how its change was reviewed, shown as the code host
//! shows one: the start of its description with the seal in its corner, and the review folded under it. On, the
//! seal's three looks to pick from, under it. Turned off, the seal's place is only its outline, the review's line is
//! struck through, and under it what goes out instead. The switch is the consumer's.
//!
//! - The web floats the seal right (`float: right`), which the kit's CSS doesn't lay out. The description beside it
//!   is a sentence or two and its folded line a flex box, so neither ever reaches under the seal: the body is drawn
//!   as a row, the seal last in it, and the words in a column of their own beside it, which is where the float
//!   leaves them. A description long enough to run under the seal would wrap there on the web and not here.

use althar_kit::{
    ActiveTheme as _, Appearance,
    css::{El, Module, el},
    foundations::picture::{Picture, pixels},
    observe::ObservePart as _,
    primitives::{ChoiceOption, Choices, ChoicesLayout},
    seal::{SEAL_STYLES, SealFacts, SealInk, SealStyle, seal_line, seal_svg},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, PathBuilder,
    RenderImage, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement,
    Styled, Window, canvas, div, point, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;
use std::{rc::Rc, sync::Arc};

use crate::task_previews::PullRequestCard;

static STYLES: Module = Module::new("setup/ReviewSeal/ReviewSeal.module.css");

/// A pull request to show the seal on, as the code host would.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReviewSealSample {
    pub title: SharedString,
    /// As the host numbers it: #212.
    pub number: SharedString,
    /// The start of its description, a sentence or two.
    pub text: SharedString,
    pub facts: SealFacts,
}

/// The ink for the theme showing.
fn ink(cx: &App) -> SealInk {
    match cx.theme().appearance {
        Appearance::Light => SealInk::Light,
        Appearance::Dark => SealInk::Dark,
    }
}

/// A seal as the picture an `<img>` of `class` shows; nothing where the facts can't be sealed.
fn pictured(class: &'static str, style: SealStyle, facts: &SealFacts, ink: SealInk) -> El {
    let img = el(&STYLES, class).tag("img");
    match seal_svg(style, facts, ink) {
        Ok(svg) => {
            (img.attr("src", format!("data:image/svg+xml;utf8,{svg}"))).element(Picture::new(svg))
        }
        Err(_) => img,
    }
}

/// The room a look has in its tile, in px (`.pick`).
const PICK: f32 = 56.;

/// The looks to pick, as the pixels their tiles show, and what they were drawn of.
type Looks = (
    Option<(SealFacts, SealInk, f32)>,
    Vec<Option<Arc<RenderImage>>>,
);

/// The looks to pick, drawn once for the facts, the theme and the screen they show on.
fn looks(
    id: ElementId,
    facts: &SealFacts,
    ink: SealInk,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Option<Arc<RenderImage>>> {
    let kept = window.use_keyed_state(id, cx, |_, _| Looks::default());
    let of = Some((facts.clone(), ink, window.scale_factor()));
    if kept.read(cx).0 != of {
        let drawn = (SEAL_STYLES.iter())
            .map(|style| {
                let svg = seal_svg(*style, facts, ink).ok()?;
                pixels(&svg, PICK, window.scale_factor(), cx)
            })
            .collect();
        kept.update(cx, |kept, _| *kept = (of, drawn));
    }
    kept.read(cx).1.clone()
}

type OnStyle = Rc<dyn Fn(SealStyle, &mut Window, &mut App)>;

/// The review on a pull request, as the code host shows it; on, its seal's look to pick.
#[derive(IntoElement)]
pub struct ReviewSeal {
    id: ElementId,
    on: bool,
    look: SealStyle,
    sample: ReviewSealSample,
    on_style: Option<OnStyle>,
    style: StyleRefinement,
}

impl ReviewSeal {
    pub fn new(
        id: impl Into<ElementId>,
        on: bool,
        look: SealStyle,
        sample: ReviewSealSample,
    ) -> ReviewSeal {
        ReviewSeal {
            id: id.into(),
            on,
            look,
            sample,
            on_style: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_style(
        mut self,
        on: impl Fn(SealStyle, &mut Window, &mut App) + 'static,
    ) -> ReviewSeal {
        self.on_style = Some(Rc::new(on));
        self
    }
}

impl Styled for ReviewSeal {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The folded line's words before the commit, and the commit's seven digits.
fn folded_words(facts: &SealFacts) -> (String, String) {
    let said = seal_line(facts);
    let sha: String = facts.sha.chars().take(7).collect();
    let before = said
        .char_indices()
        .rev()
        .nth(sha.chars().count().saturating_sub(1))
        .map_or(String::new(), |(at, _)| said[..at].to_owned());
    (before, sha)
}

/// A `<details>`' triangle. The web makes it of an empty box's borders, which GPUI doesn't cut to a corner: here
/// it is the shape they leave, 6 by 8 closed and 8 by 6 open, in the words' colour.
pub(crate) fn caret(open: bool) -> El {
    let (width, height) = if open { (8., 6.) } else { (6., 8.) };
    El::new().tag("span").style("flex", "none").element(
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let mut path = PathBuilder::fill();
                path.move_to(bounds.origin);
                if open {
                    path.line_to(bounds.top_right());
                    path.line_to(point(bounds.center().x, bounds.bottom()));
                } else {
                    path.line_to(point(bounds.right(), bounds.center().y));
                    path.line_to(bounds.bottom_left());
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, window.text_style().color);
                }
            },
        )
        .w(px(width))
        .h(px(height)),
    )
}

impl RenderOnce for ReviewSeal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.review_seal;
        let ink = ink(cx);
        let id = self.id.clone();
        let sub = |part: &'static str| ElementId::from((id.clone(), SharedString::from(part)));
        let facts = &self.sample.facts;
        let looks = match self.on {
            true => looks(sub("looks"), facts, ink, window, cx),
            false => Vec::new(),
        };
        let (before, sha) = folded_words(facts);
        let seal = if self.on {
            pictured("seal", self.look, facts, ink)
                .on(div()
                    .id(sub("seal"))
                    .role(Role::Image)
                    .aria_label(seal_line(facts)))
                .observed()
        } else {
            el(&STYLES, "seal ghost").tag("span")
        };
        // The float, as the module's doc says: a row, the seal at its end, the words beside it.
        let body = el(&STYLES, if self.on { "body" } else { "body off" })
            .style("display", "flex")
            .style("flex-direction", "row-reverse")
            .style("align-items", "flex-start")
            .child(seal.style("flex", "none"))
            .child(
                El::new()
                    .style("flex", "1")
                    .style("min-width", "0")
                    .child(el(&STYLES, "text").tag("p").text(self.sample.text.clone()))
                    .child(
                        el(&STYLES, "folded")
                            .tag("p")
                            .on(div().id(sub("folded")))
                            // Named as the web's motion names it, by its class: its colour moves as it is turned.
                            .finish(|folded| folded.part("folded").into_any_element())
                            .child(caret(false))
                            .text(before)
                            .child(El::new().tag("code").text(sha)),
                    ),
            );
        let card = PullRequestCard::new(
            sub("pull-request"),
            t.pull_request,
            self.sample.title.clone(),
            self.sample.number.clone(),
        )
        .child(body);
        el(&STYLES, "reviewSeal")
            .refine(&self.style)
            .element(card)
            .when(self.on, |root| {
                let options = SEAL_STYLES
                    .iter()
                    .zip(looks)
                    .map(|(one, look)| {
                        let choice = ChoiceOption::new(
                            one.as_str(),
                            match one {
                                SealStyle::Ring => t.styles.ring,
                                SealStyle::Wax => t.styles.wax,
                                SealStyle::Colophon => t.styles.colophon,
                            },
                        );
                        match look {
                            Some(look) => choice.image(look),
                            None => choice,
                        }
                    })
                    .collect();
                let mut choices = Choices::new(
                    sub("look"),
                    options,
                    Some(SharedString::from(self.look.as_str())),
                )
                .label(t.look)
                .layout(ChoicesLayout::Tiles);
                if let Some(on_style) = self.on_style.clone() {
                    choices = choices.on_change(move |value, window, cx| {
                        if let Some(style) = SEAL_STYLES
                            .iter()
                            .find(|one| one.as_str() == value.as_ref())
                        {
                            on_style(*style, window, cx);
                        }
                    });
                }
                root.element(choices)
            })
            .when(!self.on, |root| {
                root.child(el(&STYLES, "after").tag("p").text(t.alone))
            })
    }
}

/// The seal small and round, as a setting's glyph beside its name (`ReviewSealGlyph`).
pub fn review_seal_glyph(facts: &SealFacts, size: f32, cx: &App) -> El {
    pictured("glyph", SealStyle::Ring, facts, ink(cx))
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> SealFacts {
        SealFacts {
            model: "GPT-6.1 Sol".into(),
            sha: "4e1c07a9f3".into(),
            passes: 2,
            date: "2026-10-31".into(),
        }
    }

    /// The folded line is the seal's line, its commit set apart as code (the stories' `On`).
    #[test]
    fn the_folded_line_ends_at_its_commit() {
        let (before, sha) = folded_words(&facts());
        assert_eq!(sha, "4e1c07a");
        assert_eq!(before, "Reviewed by GPT-6.1 Sol in 2 passes, at ");
        assert_eq!(format!("{before}{sha}"), seal_line(&facts()));
    }

    /// Each look keeps its own shape in its tile: the colophon, wider than tall, is no oval.
    #[test]
    fn a_look_keeps_its_shape_in_its_tile() {
        let app = crate::harness::app();
        app.update(|cx| {
            for style in SEAL_STYLES {
                let svg = seal_svg(style, &facts(), SealInk::Dark).unwrap();
                let size = pixels(&svg, PICK, 2., cx).expect("drawn").size(0);
                let (width, height) = (size.width.0, size.height.0);
                assert_eq!(width.max(height), 112, "{style:?}");
                assert_eq!(width == height, style != SealStyle::Colophon, "{style:?}");
            }
        });
    }
}
