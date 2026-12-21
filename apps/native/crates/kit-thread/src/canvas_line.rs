//! `thread/Canvas/CanvasLine`: a canvas an agent drew or opened, in its turn (ADR-104): one quiet line, its title the
//! way in. Pressed, it opens that version beside the conversation, where the host can; where it can't, the line is
//! its words alone. The canvas is the project's, so the line only says where it was drawn.
//!
//! Drawn from `Canvas.module.css`.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::Pressable,
};
use althar_kit_reads::shell::{CanvasKind, CanvasRef, thread_shell};
use althar_words::{
    types::{CanvasLineText, KitThreadCanvasLineKinds},
    words,
};
use gpui_kit::{
    App, ElementId, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Window,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/Canvas/Canvas.module.css");

/// What the agent did: published this version, or opened it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CanvasAction {
    #[default]
    Published,
    Opened,
}

/// What a story's JSON gives a line.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasLineProps {
    /// The canvas, at the version the agent published or opened.
    pub canvas: CanvasRef,
    pub action: CanvasAction,
    /// What the version changed, in the agent's own line.
    #[serde(default)]
    pub note: Option<SharedString>,
}

/// What a kind is called, as a canvas's facts say it (`canvasKindWords`).
pub fn kind_words(kinds: &KitThreadCanvasLineKinds, kind: CanvasKind) -> &'static str {
    match kind {
        CanvasKind::Markdown => kinds.markdown,
        CanvasKind::Mermaid => kinds.mermaid,
        CanvasKind::Svg => kinds.svg,
        CanvasKind::Picture => kinds.picture,
        CanvasKind::File => kinds.file,
        CanvasKind::Html => kinds.html,
        CanvasKind::Boards => kinds.boards,
    }
}

/// Its facts: the version and what kind of canvas it is; the kind alone where the line names no version.
fn facts(canvas: &CanvasRef, t: &CanvasLineText) -> String {
    let kind = kind_words(&t.kinds, canvas.kind);
    match canvas.version {
        Some(version) => format!("{} · {kind}", t.version(f64::from(version))),
        None => kind.to_owned(),
    }
}

/// A canvas's line in the turn that drew it: `CanvasLine::new("line", props)`.
#[derive(IntoElement)]
pub struct CanvasLine {
    id: ElementId,
    props: CanvasLineProps,
    text: CanvasLineText,
    style: StyleRefinement,
}

impl CanvasLine {
    pub fn new(id: impl Into<ElementId>, props: CanvasLineProps) -> CanvasLine {
        CanvasLine {
            id: id.into(),
            props,
            text: words().kit.thread.canvas_line,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for CanvasLine {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for CanvasLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let CanvasLine {
            id,
            props,
            text: t,
            style,
        } = self;
        let CanvasLineProps {
            canvas,
            action,
            note,
        } = props;
        let shell = thread_shell();
        let open = shell.opened_canvas.as_ref() == Some(&canvas.canvas_id);
        let title = [
            el(&STYLES, "lineTitle")
                .tag("span")
                .text(canvas.title.clone()),
            el(&STYLES, "lineFacts")
                .tag("span")
                .text(facts(&canvas, &t)),
        ];
        let name = match shell.open_canvas.clone() {
            None => el(&STYLES, "lineName").tag("span").children(title),
            Some(open_canvas) => {
                let press = ElementId::NamedChild(Arc::new(id.clone()), "open".into());
                let opened = canvas.clone();
                let (host, pointer) = Pressable {
                    on_click: Some(Rc::new(move |_, window, cx| {
                        open_canvas(opened.clone(), window, cx)
                    })),
                    pressed: Some(open),
                    ..Pressable::new(
                        press.clone(),
                        t.open(&canvas.title).into(),
                        forced::take(Kind::new("button").attr("class", "lineButton")),
                    )
                }
                .build(window, cx);
                el(&STYLES, "lineName lineButton")
                    .tag("button")
                    .attr("aria-pressed", if open { "true" } else { "false" })
                    .id(press)
                    .pointer(pointer)
                    .on(host)
                    .observed()
                    .children(title)
            }
        };
        let verb = match action {
            CanvasAction::Published => t.published,
            CanvasAction::Opened => t.opened,
        };
        let mut main = el(&STYLES, "lineMain").tag("span").child(
            el(&STYLES, "lineHead")
                .tag("span")
                .child(el(&STYLES, "lineVerb").tag("span").text(verb))
                .child(name),
        );
        if let Some(note) = note.filter(|note| !note.is_empty()) {
            main = main.child(el(&STYLES, "lineNote").tag("span").text(note));
        }
        el(&STYLES, "line")
            .id(id)
            .refine(&style)
            .child(
                el(&STYLES, "lineTile")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Canvas).size(14.)),
                    ),
            )
            .child(main)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas(kind: &str, version: &str) -> CanvasRef {
        serde_json::from_str(&format!(
            r#"{{ "canvasId": "cnv_a", "name": "sign-in", "title": "Sign-in", "kind": "{kind}", "version": {version} }}"#
        ))
        .unwrap()
    }

    #[test]
    fn its_facts_are_its_version_and_its_kind() {
        let t = words().kit.thread.canvas_line;
        assert_eq!(
            facts(&canvas("markdown", "3"), &t),
            format!("{} · {}", t.version(3.), t.kinds.markdown)
        );
        assert_eq!(
            facts(&canvas("html", "1"), &t),
            format!("{} · {}", t.version(1.), t.kinds.html)
        );
    }

    #[test]
    fn a_line_that_names_no_version_says_its_kind_alone() {
        let t = words().kit.thread.canvas_line;
        assert_eq!(facts(&canvas("boards", "null"), &t), t.kinds.boards);
    }

    #[test]
    fn every_kind_has_its_words() {
        let kinds = words().kit.thread.canvas_line.kinds;
        for (kind, said) in [
            (CanvasKind::Markdown, kinds.markdown),
            (CanvasKind::Mermaid, kinds.mermaid),
            (CanvasKind::Svg, kinds.svg),
            (CanvasKind::Picture, kinds.picture),
            (CanvasKind::File, kinds.file),
            (CanvasKind::Html, kinds.html),
            (CanvasKind::Boards, kinds.boards),
        ] {
            assert_eq!(kind_words(&kinds, kind), said);
        }
    }

    #[test]
    fn its_props_read_from_a_storys_json() {
        let props: CanvasLineProps = serde_json::from_str(
            r#"{ "action": "opened", "canvas": { "canvasId": "cnv_b", "name": "sign-in-page",
                 "title": "Sign-in page", "kind": "html", "version": 1 } }"#,
        )
        .unwrap();
        assert_eq!(props.action, CanvasAction::Opened);
        assert_eq!(props.canvas.kind, CanvasKind::Html);
        assert_eq!(props.note, None);
    }
}
