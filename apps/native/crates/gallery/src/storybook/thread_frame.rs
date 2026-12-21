//! `packages/ui/src/storybook/ThreadFrame.tsx` and its module: a thread's column for stories, at the reading width,
//! centred in room that is measured, as the task's face holds its thread. A grid of states lays its cells out across
//! the canvas instead (`.column:has(> [data-states]) { max-width: none }`).
//!
//! On the web it also gives the thread a working shell, so a document, a table or an image a story opens shows in a
//! side panel or the lightbox. Here it gives the same shell (`althar_kit_reads::shell`), so the parts inside offer what
//! the web's do (a table's Open, a picture's full size); what each opens is the thread area's to show, with the panels
//! it shows, and until then opening one does nothing.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, Styled, Window, div, prelude::FluentBuilder as _,
    px,
};

use crate::{
    data::Value,
    tree::{Node, Props},
};

/// `<ThreadFrame term?>{children}</ThreadFrame>`.
pub fn build(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    // `data-term` on the frame, which a terminal inside reads (`[data-term='dark'] .term`).
    let term = props.str("term").unwrap_or("paper");
    let inside = props
        .scope()
        .child("children")
        .with_attr("data-term".into(), Rc::from(term));
    let nodes = props
        .raw("children")
        .map(|children| Node::flatten(children, &inside))
        .unwrap_or_default();
    let states = nodes.first().is_some_and(|node| {
        node.is("src/storybook/States.tsx", "States")
            || node.element().is_some_and(|element| {
                element
                    .props
                    .get("data-states")
                    .is_some_and(|it| !matches!(it, Value::Null))
            })
    });
    let measure = props
        .var("--measure")
        .and_then(|measure| props.css_px(&measure))
        .unwrap_or(tokens::MEASURE);
    // `.frame`: one column, `minmax(0, 1fr)`, its item centred across it; at least 120px tall.
    let frame = div()
        .flex()
        .flex_col()
        .items_center()
        .min_h(px(120.))
        .child(
            // `.column`: the reading width, `padding: 8px 0 24px`.
            div()
                .w_full()
                .when(!states, |column| column.max_w(px(measure)))
                .pt(px(8.))
                .pb(px(24.))
                .map(|column| {
                    // The thread's parts stand in one block as elements of its tree, so what CSS says of one
                    // against the next (`.tool + .tool`) holds as it does under the web's `.column`.
                    #[cfg(feature = "thread")]
                    {
                        // Made as it is laid out, inside the shell below, which its parts read as they are made.
                        column.child(althar_kit_thread::part::lazy(move |window, cx| {
                            crate::stories::thread::flow::column(nodes, window, cx)
                        }))
                    }
                    #[cfg(not(feature = "thread"))]
                    {
                        column.children(nodes)
                    }
                }),
        );
    #[cfg(feature = "thread")]
    {
        working(props, frame, window, cx)
    }
    #[cfg(not(feature = "thread"))]
    {
        let _ = (window, cx);
        shell(room(frame, None))
    }
}

/// `.frame`, a container (`container-type: inline-size`): what is wider than the words, a lead's screenshots,
/// measures the room the thread has (`100cqw`). With a panel open it is two columns (`.withPanel`), the thread's and
/// the panel's.
fn room(column: impl IntoElement, panel: Option<AnyElement>) -> althar_kit::css::El {
    use althar_kit::css::{El, Module, el};
    static FRAME: Module = Module::new("storybook/ThreadFrame.module.css");
    match panel {
        None => El::new()
            .id("thread-frame")
            .style("container-type", "inline-size")
            .element(column),
        Some(panel) => el(&FRAME, "frame withPanel")
            .id("thread-frame")
            .element(column)
            .element(panel),
    }
}

/// What the frame has open, as the web's keeps it in its state.
#[cfg(feature = "thread")]
#[derive(Default)]
struct Opened {
    doc: Option<althar_kit_reads::shell::DocRef>,
    images: Option<(Vec<althar_kit_reads::shell::ImageRef>, usize)>,
}

/// The frame inside the thread's working shell, as the web's: a document opens in the side panel, a table too, and
/// an image in the lightbox. A step's thread is noted on the web, under the column; here it opens nothing yet.
#[cfg(feature = "thread")]
fn working(
    props: &Props,
    frame: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    use althar_kit_reads::{
        code::CodeRead,
        lightbox::Lightbox,
        shell::{ThreadShell, ThreadShellProvider},
    };
    use althar_kit_thread::{
        doc_panel::{DocPanel, DocPanelProps},
        table_panel::{TablePanel, TablePanelProps},
    };

    let opened = window.use_keyed_state((props.id(), "opened"), cx, |_, _| Opened::default());
    let shell = ThreadShell {
        open_doc: Some(Rc::new({
            let opened = opened.clone();
            move |doc, window, cx| {
                opened.update(cx, |opened, cx| {
                    opened.doc = Some(doc);
                    cx.notify();
                });
                window.refresh();
            }
        })),
        open_image: Some(Rc::new({
            let opened = opened.clone();
            move |image, set, window, cx| {
                let set = set.unwrap_or_else(|| vec![image.clone()]);
                let at = set.iter().position(|it| *it == image).unwrap_or(0);
                opened.update(cx, |opened, cx| {
                    opened.images = Some((set, at));
                    cx.notify();
                });
                window.refresh();
            }
        })),
        open_step: Some(Rc::new(|_, _, _| {})),
        ..ThreadShell::default()
    };
    let close_doc = {
        let opened = opened.clone();
        move |window: &mut Window, cx: &mut App| {
            opened.update(cx, |opened, cx| {
                opened.doc = None;
                cx.notify();
            });
            window.refresh();
        }
    };
    let (doc, images) = {
        let opened = opened.read(cx);
        (opened.doc.clone(), opened.images.clone())
    };
    let panel = doc.map(|doc| match doc.table.clone() {
        Some(table) => {
            // A table's rows as a CSV would write them, for its source in a story.
            let quoted = |cell: &gpui_kit::SharedString| match cell.contains(['"', ',', '\n']) {
                true => format!("\"{}\"", cell.replace('"', "\"\"")),
                false => cell.to_string(),
            };
            let text = std::iter::once(&table.head)
                .chain(&table.rows)
                .map(|row| row.iter().map(quoted).collect::<Vec<_>>().join(","))
                .collect::<Vec<_>>()
                .join("\n");
            let total = u32::try_from(table.rows.len() + 1).unwrap_or(u32::MAX);
            let given = TablePanelProps {
                path: doc.path.clone().unwrap_or_default(),
                table: Some(table),
                source: Some(Some(CodeRead {
                    text: text.into(),
                    from: 1,
                    total,
                    cut: false,
                })),
                ..TablePanelProps::default()
            };
            TablePanel::new((props.id(), "table"), given, close_doc).into_any_element()
        }
        None => {
            let given = DocPanelProps {
                doc,
                ..DocPanelProps::default()
            };
            DocPanel::new((props.id(), "doc"), given, close_doc).into_any_element()
        }
    });
    let mut room = room(frame, panel);
    if let Some((set, at)) = images {
        let opened = opened.clone();
        room = room.element(
            Lightbox::new((props.id(), "lightbox"), set, move |window, cx| {
                opened.update(cx, |opened, cx| {
                    opened.images = None;
                    cx.notify();
                });
                window.refresh();
            })
            .default_index(at),
        );
    }
    ThreadShellProvider::new(shell, room).into_any_element()
}

/// The frame in a shell that offers what the web's does and opens nothing, where the thread's panels aren't built.
#[cfg(not(feature = "thread"))]
#[cfg(feature = "reads")]
fn shell(frame: impl IntoElement) -> AnyElement {
    use althar_kit_reads::shell::{ThreadShell, ThreadShellProvider};
    let shell = ThreadShell {
        open_doc: Some(Rc::new(|_, _, _| {})),
        open_image: Some(Rc::new(|_, _, _, _| {})),
        open_step: Some(Rc::new(|_, _, _| {})),
        ..ThreadShell::default()
    };
    ThreadShellProvider::new(shell, frame).into_any_element()
}

#[cfg(not(feature = "reads"))]
fn shell(frame: impl IntoElement) -> AnyElement {
    frame.into_any_element()
}
