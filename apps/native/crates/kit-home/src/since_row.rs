//! `home/SinceRow`: something the loop did while you were away, as a line on the home: a pull request opened, work
//! moved to another agent at a usage limit, a stalled step started afresh, permission asks a lead answered within the
//! rules. What happened first, then quieter why, then whose and when. Merging is never here: that is the person's own
//! click. Opened, what happened is the target, stretched over the row (`.open::after`), as a running task's title is.

use std::rc::Rc;

use althar_kit::{
    css::{Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{ClickHandler, Pressable, VisuallyHidden},
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled,
    Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{ProjectRef, ProjectWord};

static STYLES: Module = Module::new("home/SinceRow/SinceRow.module.css");

/// Its glyph's size, as its `<Icon size={12}>` says it.
const ICON: f32 = 12.;

/// What a story's JSON gives a row.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SinceRowProps {
    /// What kind of thing happened, as a glyph: pr, agents, check, clock.
    pub icon: IconName,
    /// Whose it was; left out for something across every project.
    #[serde(default)]
    pub project: Option<ProjectRef>,
    #[serde(default)]
    pub task: Option<SharedString>,
    /// What happened: Pull request #88 opened.
    pub what: SharedString,
    /// Why, or what came of it, quieter.
    #[serde(default)]
    pub detail: Option<SharedString>,
    /// When: 12:58.
    pub at: SharedString,
}

/// A line of what happened while the person was away.
#[derive(IntoElement)]
pub struct SinceRow {
    id: ElementId,
    props: SinceRowProps,
    on_open: Option<ClickHandler>,
    style: StyleRefinement,
}

impl SinceRow {
    pub fn new(id: impl Into<ElementId>, props: SinceRowProps) -> SinceRow {
        SinceRow {
            id: id.into(),
            props,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    /// Opens what it happened to: the task, or its pull request. Without it, the row is words.
    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> SinceRow {
        self.on_open = Some(Rc::new(
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| open(window, cx),
        ));
        self
    }
}

impl Styled for SinceRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for SinceRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.home.since_row;
        let SinceRowProps {
            icon,
            project,
            task,
            what,
            detail,
            at,
        } = self.props;
        let row_forced = forced::take(Kind::new("div"));
        let opens = self.on_open.is_some();
        let what = match self.on_open {
            Some(on_open) => {
                let (root, pointer) = Pressable {
                    on_click: Some(on_open),
                    ..Pressable::new(
                        (self.id.clone(), "open").into(),
                        what.clone(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "what open")
                    .tag("button")
                    .attr("type", "button")
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .text(what)
            }
            None => el(&STYLES, "what").tag("span").text(what),
        };
        let body = el(&STYLES, "body")
            .tag("span")
            .when_some(task, |body, task| {
                body.child(
                    el(&STYLES, "ref")
                        .tag("span")
                        .inline(VisuallyHidden::new(format!("{} ", text.task)))
                        .text(task),
                )
            })
            .child(what)
            .when_some(detail, |body, detail| {
                body.child(el(&STYLES, "detail").tag("span").text(detail))
            });
        let whose = match project {
            Some(project) => ProjectWord::new(project).el().class(&STYLES, "project"),
            None => el(&STYLES, "everywhere").tag("span").text(text.everywhere),
        };
        el(&STYLES, if opens { "row opens" } else { "row" })
            .id(self.id)
            .when(row_forced.hover, |row| row.state(State::Hover, true))
            .refine(&self.style)
            .child(
                el(&STYLES, "icon")
                    .tag("svg")
                    .styling(Icon::new(icon).size(ICON)),
            )
            .child(body)
            .child(whose)
            .child(el(&STYLES, "at").tag("span").text(at))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::IntoElement;

    use super::{SinceRow, SinceRowProps};
    use crate::harness::{app, frame, open};
    use althar_kit::foundations::IconName;

    #[test]
    fn says_which_task_something_happened_to() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            SinceRow::new(
                "since",
                SinceRowProps {
                    icon: IconName::Pr,
                    project: None,
                    task: Some("418".into()),
                    what: "Pull request #1191 opened".into(),
                    detail: None,
                    at: "12:58".into(),
                },
            )
            .into_any_element()
        });
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        let painted: Vec<String> = cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        });
        // The web reads the number's text content, "Task 418": the number, with "Task" read out beside it.
        assert!(painted.iter().any(|text| text == "418"));
        assert!(painted.iter().any(|text| text.trim() == "Task"));
    }
}
