//! `outputs/NoOutputs`: what a task shows while it has made nothing yet: a title, a line or two, and the trail of files
//! its lead has looked at, the latest first and brightest, over the light, drifting while it works.

use althar_kit::{
    css::{El, Module, el},
    foundations::{Light, LightMotion},
    primitives::{LiveDot, Path},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("outputs/NoOutputs/NoOutputs.module.css");

/// How many looked-at files it shows.
const SHOWN: usize = 9;

/// What a story's JSON gives it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NoOutputsProps {
    pub title: SharedString,
    /// A line or two under the title.
    pub note: Option<SharedString>,
    /// Its lead is working on it now: the light drifts and the count pulses while it does.
    pub working: bool,
    /// The files its lead has looked at, the latest first, as paths in the task's folder.
    pub looked: Vec<SharedString>,
    pub heading_level: Option<usize>,
}

/// A path's folder, with its last slash, and its name.
fn split(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(at) => (&path[..=at], &path[at + 1..]),
        None => ("", path),
    }
}

/// What a task shows while it has made nothing yet.
#[derive(IntoElement)]
pub struct NoOutputs {
    id: ElementId,
    props: NoOutputsProps,
    style: StyleRefinement,
}

impl NoOutputs {
    pub fn new(id: impl Into<ElementId>, props: NoOutputsProps) -> NoOutputs {
        NoOutputs {
            id: id.into(),
            props,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for NoOutputs {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for NoOutputs {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.outputs.no_outputs;
        let id = self.id;
        let NoOutputsProps {
            title,
            note,
            working,
            looked,
            heading_level,
        } = self.props;
        let files: Vec<El> = looked
            .iter()
            .take(SHOWN)
            .enumerate()
            .map(|(at, path)| {
                let (dir, name) = split(path);
                // The latest brightest, the earlier fading as they go down.
                let opacity = (1. - at as f32 * 0.1).max(0.28);
                let item: ElementId =
                    (id.clone(), SharedString::from(format!("looked-{at}"))).into();
                El::new()
                    .class(&STYLES, "file")
                    .tag("li")
                    .attr("title", path.clone())
                    // Its own id, for the arrival it animates.
                    .id(item.clone())
                    .style("opacity", opacity.to_string())
                    .on(div()
                        .id(item)
                        .role(Role::ListItem)
                        // Named by its whole path, as its `title` names it, where that says more than its words:
                        // Chromium leaves a title that only repeats them unsaid.
                        .when(!dir.is_empty(), |item| item.aria_label(path.clone())))
                    .observed()
                    .child(el(&STYLES, "name").tag("span").text(name.to_owned()))
                    .when(!dir.is_empty(), |file| {
                        file.child(el(&STYLES, "dir").tag("span").styling(Path::new(
                            (id.clone(), SharedString::from(format!("dir-{at}"))),
                            dir.to_owned(),
                        )))
                    })
            })
            .collect();
        el(&STYLES, "none")
            .tag("section")
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(title.clone()))
            .observed()
            .refine(&self.style)
            .element(
                Light::new((id.clone(), "light"))
                    .height(0.34)
                    .motion(if working {
                        LightMotion::Drift
                    } else {
                        LightMotion::Still
                    }),
            )
            .child(
                el(&STYLES, "column")
                    .child(
                        el(&STYLES, "title")
                            .tag("h2")
                            .on(div()
                                .id((id.clone(), "title"))
                                .role(Role::Heading)
                                .aria_level(heading_level.unwrap_or(2))
                                .aria_label(title.clone()))
                            .observed()
                            .text(title),
                    )
                    .when_some(note, |column, note| {
                        column.child(el(&STYLES, "note").tag("p").text(note))
                    })
                    .when(!looked.is_empty(), |column| {
                        column.child(
                            el(&STYLES, "trail")
                                .child(
                                    el(&STYLES, "label")
                                        .tag("p")
                                        .when(working, |label| {
                                            label.element(
                                                LiveDot::new((id.clone(), "pulse")).pulse(true),
                                            )
                                        })
                                        .text(text.looked(looked.len() as f64)),
                                )
                                .child(
                                    el(&STYLES, "files")
                                        .tag("ol")
                                        .on(div().id((id.clone(), "files")).role(Role::List))
                                        .observed()
                                        .children(files),
                                ),
                        )
                    }),
            )
    }
}
