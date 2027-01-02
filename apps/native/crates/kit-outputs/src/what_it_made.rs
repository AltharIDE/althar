//! `outputs/WhatItMade`: what a task came to, read before deciding on it: what it is, its first paragraph large and
//! the rest a press away; how it looks now, its pictures large, two across, each opening full size with the others a
//! key away, the first few of many with the rest a press away too; then what its lead couldn't check, which is still
//! the person's, before what it did. Each part only where there is something to say.

use althar_kit::{
    css::{El, Module, el},
    primitives::{HeadingLevel, LinkButton},
};
use althar_kit_reads::{
    checked::{Checked, CheckedProps, EvidencePiece},
    lightbox::ImageView,
    markdown::Markdown,
    shell::{ImageRef, ImageStatus, thread_shell},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("outputs/WhatItMade/WhatItMade.module.css");

/// Past this many pictures, the first few show, the rest a press away: at least three are.
const MANY: usize = 8;
const FEW: usize = 6;

/// What it is, in markdown: the part that says so, and the rest.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Story {
    pub lede: SharedString,
    pub rest: SharedString,
}

/// One of its pictures.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MadeShot {
    pub id: SharedString,
    pub caption: SharedString,
    /// Provenance or a request for a new capture, apart from the caption.
    #[serde(default)]
    pub note: Option<SharedString>,
    #[serde(flatten)]
    pub image: ImageRef,
}

/// What a story's JSON gives it, beside its slot.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WhatItMadeProps {
    pub story: Option<Story>,
    /// What its story is headed, where it isn't the kit's own word.
    pub heading: Option<SharedString>,
    pub shots: Vec<MadeShot>,
    /// What its lead showed of it working, other than pictures.
    pub checked: Vec<EvidencePiece>,
    /// What it couldn't show working.
    pub unverified: Vec<String>,
    pub heading_level: Option<u8>,
}

/// What it keeps across frames: whether the rest of the story and all the pictures are showing.
#[derive(Clone, Copy, Default)]
struct Kept {
    story: bool,
    pictures: bool,
}

/// What a task made.
#[derive(IntoElement)]
pub struct WhatItMade {
    id: ElementId,
    props: WhatItMadeProps,
    looks_action: Option<AnyElement>,
}

impl WhatItMade {
    pub fn new(id: impl Into<ElementId>, props: WhatItMadeProps) -> WhatItMade {
        WhatItMade {
            id: id.into(),
            props,
            looks_action: None,
        }
    }

    /// At the end of What it looks like's heading row, where there are pictures: what can be done with them.
    pub fn looks_action(mut self, action: impl IntoElement) -> WhatItMade {
        self.looks_action = Some(action.into_any_element());
        self
    }
}

fn level(rank: u8) -> HeadingLevel {
    match rank {
        1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

fn label(id: &ElementId, part: &'static str, rank: u8, text: impl Into<SharedString>) -> El {
    let text: SharedString = text.into();
    el(&STYLES, "label")
        .tag(match rank {
            1 => "h1",
            2 => "h2",
            3 => "h3",
            4 => "h4",
            5 => "h5",
            _ => "h6",
        })
        .on(div()
            .id((id.clone(), part))
            .role(Role::Heading)
            .aria_level(usize::from(rank))
            .aria_label(SharedString::from(text.to_uppercase())))
        .observed()
        .text(text)
}

impl RenderOnce for WhatItMade {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.outputs.what_it_made;
        let id = self.id;
        let props = self.props;
        let rank = props.heading_level.unwrap_or(2).clamp(1, 6);
        let kept = window.use_keyed_state((id.clone(), "made"), cx, |_, _| Kept::default());
        let now = *kept.read(cx);
        let press = |flip: fn(&mut Kept)| {
            let kept = kept.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, cx| {
                    flip(kept);
                    cx.notify();
                })
            }
        };

        let heading = props.heading.clone().unwrap_or_else(|| text.story.into());
        let story = props.story.map(|story| {
            let mut said = el(&STYLES, "story")
                .element(Markdown::new((id.clone(), "lede"), story.lede).class(&STYLES, "lede"));
            if !story.rest.is_empty() {
                if now.story {
                    said = said.element(
                        Markdown::new((id.clone(), "rest"), story.rest)
                            .heading_level(level((rank + 1).min(6))),
                    );
                }
                said = said.element(
                    LinkButton::new(
                        (id.clone(), "more"),
                        if now.story { text.less } else { text.more },
                    )
                    .class(&STYLES, "more")
                    .expanded(now.story)
                    .on_click(press(|kept| kept.story = !kept.story)),
                );
            }
            el(&STYLES, "part")
                .tag("section")
                .child(label(&id, "story", rank, heading.clone()))
                .child(said)
        });

        let count = props.shots.len();
        let looks = (count > 0).then(|| {
            let many = count > MANY;
            let open_image = thread_shell().open_image.clone();
            let set: std::rc::Rc<[ImageRef]> =
                props.shots.iter().map(|shot| shot.image.clone()).collect();
            let shown = if many && !now.pictures { FEW } else { count };
            let shots = el(&STYLES, "shots")
                .when(count == 1, |shots| shots.class(&STYLES, "one"))
                .children(props.shots.into_iter().take(shown).map(|shot| {
                    let mut frame = el(&STYLES, "frame").tag("span");
                    if let (Some(width), Some(height)) = (shot.image.width, shot.image.height) {
                        frame = frame.style("aspect-ratio", format!("{width} / {height}"));
                    }
                    let key: ElementId = (id.clone(), shot.id.clone()).into();
                    let frame = frame.child(
                        ImageView::new(shot.image.clone())
                            .of(key.clone())
                            .thumb(true)
                            .el(),
                    );
                    // One that wasn't kept says why where it would be, and opens to nothing.
                    let picture = match &open_image {
                        Some(open) if shot.image.status != Some(ImageStatus::Failed) => {
                            let (open, image, set) =
                                (open.clone(), shot.image.clone(), set.clone());
                            el(&STYLES, "image")
                                .tag("button")
                                .attr("type", "button")
                                .id(key.clone())
                                .on(div()
                                    .id(key.clone())
                                    .role(Role::Button)
                                    .tab_index(0)
                                    .aria_label(SharedString::from(text.view(&shot.caption)))
                                    .on_click(move |_, window, cx| {
                                        open(image.clone(), Some(set.to_vec()), window, cx)
                                    }))
                                .observed()
                                .child(frame)
                        }
                        _ => el(&STYLES, "image").tag("span").child(frame),
                    };
                    el(&STYLES, "shot").tag("figure").child(picture).child(
                        el(&STYLES, "caption")
                            .tag("figcaption")
                            .text(shot.caption)
                            .when_some(shot.note, |caption, note| {
                                caption.child(el(&STYLES, "note").tag("span").text(note))
                            }),
                    )
                }));
            let heading = label(&id, "looks", rank, text.looks);
            let mut part = el(&STYLES, "part")
                .tag("section")
                .child(match self.looks_action {
                    None => heading,
                    Some(action) => el(&STYLES, "head").child(heading).element(action),
                })
                .child(shots);
            if many {
                part = part.element(
                    LinkButton::new(
                        (id.clone(), "all"),
                        if now.pictures {
                            SharedString::from(text.fewer)
                        } else {
                            text.all(count as f64).into()
                        },
                    )
                    .class(&STYLES, "more")
                    .expanded(now.pictures)
                    .on_click(press(|kept| kept.pictures = !kept.pictures)),
                );
            }
            part
        });

        // What it couldn't check is still the person's: it comes first.
        let said = |part: &'static str, props: CheckedProps| {
            let says = props.pieces.iter().any(EvidencePiece::says)
                || props.unverified.iter().any(|line| !line.trim().is_empty());
            says.then(|| {
                El::new()
                    .style("display", "contents")
                    .element(Checked::new((id.clone(), part), props))
            })
        };
        let unverified = said(
            "unverified",
            CheckedProps {
                pieces: Vec::new(),
                unverified: props.unverified,
            },
        );
        let checked = said(
            "checked",
            CheckedProps {
                pieces: props.checked,
                unverified: Vec::new(),
            },
        );

        el(&STYLES, "made")
            .when_some(story, |made, part| made.child(part))
            .when_some(looks, |made, part| made.child(part))
            .when_some(unverified, |made, part| made.child(part))
            .when_some(checked, |made, part| made.child(part))
    }
}
