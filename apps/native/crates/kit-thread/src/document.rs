//! `thread/Document`: markdown written into the thread itself, rendered, not a file. A long one folds, and can be read
//! at full size in the side panel when the shell can open documents.

use std::sync::Arc;

use althar_kit::{
    css::{El, Module, el},
    foundations::IconName,
    primitives::{ActionButton, Caret, CopyButton, CopyText, Heading, HeadingLevel, Pressable},
};
use althar_kit_reads::{
    markdown::{Markdown, blocks_of},
    shell::{DocRef, thread_shell},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/Document/Document.module.css");

/// What a story's JSON gives a document.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DocumentProps {
    pub title: SharedString,
    /// The document, as markdown.
    pub body: SharedString,
    /// How many blocks show before it folds.
    pub shown: usize,
    /// The title's rank in the page's outline; the document's own headings go below it.
    pub heading_level: u8,
}

impl Default for DocumentProps {
    fn default() -> DocumentProps {
        DocumentProps {
            title: SharedString::default(),
            body: SharedString::default(),
            shown: 5,
            heading_level: 3,
        }
    }
}

/// The rank a number names, 1 to 6.
fn level_of(rank: u8) -> HeadingLevel {
    match rank {
        0 | 1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

/// How many top-level blocks fold away behind the first `shown`.
pub fn hidden_blocks(body: &str, shown: usize) -> usize {
    blocks_of(body).len().saturating_sub(shown)
}

/// A document written into the thread.
#[derive(IntoElement)]
pub struct Document {
    id: ElementId,
    props: DocumentProps,
}

impl Document {
    pub fn new(id: impl Into<ElementId>, props: DocumentProps) -> Document {
        Document {
            id: id.into(),
            props,
        }
    }
}

impl RenderOnce for Document {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Document { id, props } = self;
        let t = words().kit.thread.document;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let open_state = window.use_keyed_state(child("open"), cx, |_, _| false);
        let open = *open_state.read(cx);
        let hidden = hidden_blocks(&props.body, props.shown);
        let level = level_of(props.heading_level);
        let inner = level.below();
        let shell = thread_shell();

        // The web's copy button is a button and the live region that says it copied: two items of the row. The
        // engine draws a childless item of a row as none: the live region holds a zero-width space.
        let mut actions = el(&STYLES, "actions")
            .tag("span")
            .child(
                El::new().element(CopyButton::new(child("copy"), props.body.clone()).text(
                    CopyText {
                        copy: Some(t.copy.copy.into()),
                        ..CopyText::default()
                    },
                )),
            )
            .child(
                El::new()
                    .tag("span")
                    .attr("aria-live", "polite")
                    .text("\u{200b}"),
            );
        if let Some(open_doc) = shell.open_doc.clone() {
            let doc = DocRef {
                title: Some(props.title.clone()),
                body: props.body.clone(),
                ..DocRef::default()
            };
            actions = actions.child(
                El::new().element(
                    ActionButton::new(child("side-panel"), t.side_panel)
                        .icon(IconName::External)
                        .on_click(move |_, window, cx| open_doc(doc.clone(), window, cx)),
                ),
            );
        }
        let head = el(&STYLES, "head")
            .child(
                el(&STYLES, "title")
                    .tag(["h1", "h2", "h3", "h4", "h5", "h6"][level as usize - 1])
                    .styling(Heading::new(child("title"), level, props.title.clone())),
            )
            .child(actions);

        let mut body = el(&STYLES, "body").child(
            El::new().element(
                Markdown::new(child("shown"), props.body.clone())
                    .range(None, Some(props.shown))
                    .heading_level(inner),
            ),
        );
        // Folded, the rest is inert on the web: out of the tree and of the layout.
        if hidden > 0 && open {
            // The rest unfolds under what shows, as a Fold does.
            body = body.child(
                el(&STYLES, "rest")
                    .attr("data-state", if open { "open" } else { "closed" })
                    .child(
                        el(&STYLES, "restInner").child(
                            El::new().element(
                                Markdown::new(child("rest"), props.body.clone())
                                    .range(Some(props.shown), None)
                                    .heading_level(inner),
                            ),
                        ),
                    ),
            );
        }

        let more = (hidden > 0).then(|| {
            let id = child("more");
            let state = open_state.clone();
            let (host, pointer) = Pressable {
                on_click: Some(std::rc::Rc::new(move |_, window, cx| {
                    state.update(cx, |open, _| *open = !*open);
                    window.refresh();
                })),
                expanded: Some(open),
                ..Pressable::new(
                    id.clone(),
                    if open {
                        t.show_less.into()
                    } else {
                        t.show_all(hidden as f64).into()
                    },
                    althar_kit::forced::take(althar_kit::forced::Kind::new("button")),
                )
            }
            .build(window, cx);
            el(&STYLES, "more")
                .tag("button")
                .id(id)
                .pointer(pointer)
                .on(host)
                .observed()
                .text(if open {
                    t.show_less.to_owned()
                } else {
                    t.show_all(hidden as f64)
                })
                .child(El::new().tag("svg").styling(Caret::new().open(open)))
        });

        el(&STYLES, "doc")
            .tag("article")
            .when(open, |doc| doc.class(&STYLES, "open"))
            .on(gpui_kit::div()
                .id(id.clone())
                .role(gpui_kit::Role::Article)
                .aria_label(props.title.clone()))
            .observed()
            .child(head)
            .child(body)
            .when_some(more, |doc, more| doc.child(more))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_document_hides_nothing() {
        assert_eq!(hidden_blocks("# Title\n\nOne.", 5), 0);
    }

    #[test]
    fn a_long_one_hides_the_blocks_past_the_fold() {
        let body = (1..=8)
            .map(|n| format!("Block {n}."))
            .collect::<Vec<_>>()
            .join("\n\n");
        assert_eq!(hidden_blocks(&body, 5), 3);
    }

    #[test]
    fn definitions_are_not_blocks() {
        assert_eq!(
            hidden_blocks("One.\n\n[a]: https://example.com\n\nTwo.", 1),
            1
        );
    }

    #[test]
    fn reads_its_props_with_the_webs_defaults() {
        let props: DocumentProps =
            serde_json::from_str(r##"{ "title": "T", "body": "# T" }"##).unwrap();
        assert_eq!((props.shown, props.heading_level), (5, 3));
    }
}
