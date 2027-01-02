//! `files/Notebook/NotebookView`: a notebook as it was saved: its words, its code, and what each cell last
//! printed. Nothing in it runs.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    foundations::picture::Picture,
};
use althar_kit_reads::markdown::{CarriedImage, DrawImage, Markdown, MarkdownFile, MarkdownSize};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};

use crate::{
    bar::Viewed,
    media::Drawing,
    readers::{Notebook, NotebookCell, NotebookOutput},
};

static STYLES: Module = Module::new("files/Notebook/Notebook.module.css");

/// A notebook as it was saved.
pub struct NotebookView {
    pub id: ElementId,
    pub notebook: Rc<Notebook>,
}

impl NotebookView {
    pub fn view(self, window: &mut Window, cx: &mut App) -> Viewed {
        let t = &words().kit.files.file_viewer;
        let path = format!("cell.{}", extension_of(&self.notebook.language));
        let mut notebook = el(&STYLES, "notebook");
        if self.notebook.cells.is_empty() {
            notebook = notebook.child(el(&STYLES, "empty").tag("p").text(t.empty));
        }
        for (at, cell) in self.notebook.cells.iter().enumerate() {
            notebook = notebook.child(cell_el(&self.id, at, cell, &path, window, cx));
        }
        Viewed {
            start: Vec::new(),
            end: Vec::new(),
            body: notebook.into_any_element(),
            tail: Vec::new(),
        }
    }
}

/// Words as the thread's markdown draws a file's. The pictures they carry show; one they only name stays its words, since
/// showing it would ask a server for it (the web's `CARRIED`).
fn markdown(id: impl Into<ElementId>, source: &str) -> Markdown {
    let carried: DrawImage<CarriedImage> = Rc::new(|image, _, _| {
        picture(image.url.clone(), &image.url, &image.alt).into_any_element()
    });
    Markdown::new(id, source.to_owned())
        .size(MarkdownSize::Panel)
        .file(MarkdownFile {
            carried: Some(carried),
            ..MarkdownFile::default()
        })
}

/// A picture held in its own address, at its own size, or as wide as there is room.
fn picture(id: impl Into<ElementId>, url: &str, alt: &str) -> El {
    let shown = el(&STYLES, "picture")
        .tag("img")
        .on(div().id(id).role(Role::Image).aria_label(alt.to_owned()))
        .observed();
    match Drawing::of(url) {
        Some(drawing) => shown
            .style("width", format!("{}px", drawing.width))
            .style(
                "aspect-ratio",
                format!("{} / {}", drawing.width, drawing.height),
            )
            .element(div().size_full().child(Picture::new(drawing.svg).image())),
        None => shown,
    }
}

/// The extension a language's code is coloured by.
fn extension_of(language: &str) -> &'static str {
    match language {
        "python" => "py",
        "julia" => "jl",
        "r" => "r",
        "javascript" => "js",
        "typescript" => "ts",
        "scala" => "scala",
        "rust" => "rs",
        _ => "txt",
    }
}

fn cell_el(
    id: &ElementId,
    at: usize,
    cell: &NotebookCell,
    path: &str,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let t = &words().kit.files.file_viewer;
    match cell {
        NotebookCell::Markdown(source) => {
            el(&STYLES, "words").element(markdown((id.clone(), format!("words {at}")), source))
        }
        NotebookCell::Raw(text) => el(&STYLES, "raw").tag("pre").text(text.clone()),
        NotebookCell::Code {
            count,
            text,
            outputs,
        } => {
            let lines = text.strip_suffix('\n').unwrap_or(text);
            let mut boxed = el(&STYLES, "box");
            if !lines.is_empty() {
                boxed = boxed.child(el(&STYLES, "source").child(code_lines(
                    &(id.clone(), format!("code {at}")).into(),
                    lines,
                    path,
                    window,
                    cx,
                )));
            }
            for (nth, output) in outputs.iter().enumerate() {
                boxed = boxed.child(output_el(id, at, nth, output));
            }
            el(&STYLES, "code")
                .child(
                    el(&STYLES, "count")
                        .tag("span")
                        .text(t.ran(count.map(f64::from))),
                )
                .child(boxed)
        }
    }
}

fn output_el(id: &ElementId, at: usize, nth: usize, output: &NotebookOutput) -> El {
    let t = &words().kit.files.file_viewer;
    match output {
        NotebookOutput::Text { text, stderr } => {
            el(&STYLES, if *stderr { "printed aside" } else { "printed" })
                .tag("pre")
                .text(text.strip_suffix('\n').unwrap_or(text).to_owned())
        }
        NotebookOutput::Picture { url, alt } => {
            el(&STYLES, "drawn").child(picture((id.clone(), format!("drawn {at} {nth}")), url, alt))
        }
        NotebookOutput::Markdown(source) => el(&STYLES, "result")
            .element(markdown((id.clone(), format!("result {at} {nth}")), source)),
        NotebookOutput::Table { head, rows } => {
            // How wide the words are set, near enough: a figure is wider than a letter, a stop narrower.
            let set = |text: &str| -> f32 {
                text.chars()
                    .map(|c| match c {
                        '0'..='9' => 8.1,
                        ',' | '.' => 3.4,
                        _ => 6.14,
                    })
                    .sum()
            };
            let widths: Vec<f32> = (0..head.len())
                .map(|at| {
                    rows.iter()
                        .map(|row| row.get(at).map_or(0., |cell| set(cell)))
                        .chain(std::iter::once(set(&head[at])))
                        .fold(0., f32::max)
                })
                .collect();
            let width: f32 = widths.iter().map(|wide| wide + 12.).sum();
            let tracks = widths
                .iter()
                .map(|wide| format!("{}px", wide + 12.))
                .collect::<Vec<_>>()
                .join(" ");
            let mut table = El::new()
                .tag("table")
                .style("width", format!("{width}px"))
                .on(div()
                    .id((id.clone(), format!("table {at}")))
                    .role(Role::Table))
                .observed();
            let mut headed = crate::rows::row_el((id.clone(), format!("head {at}")))
                .style("display", "grid")
                .style("width", format!("{width}px"))
                .style("grid-template-columns", tracks.clone());
            for (n, text) in head.iter().enumerate() {
                headed = headed.child(
                    El::new()
                        .tag("th")
                        .on(div()
                            .id((id.clone(), format!("th {at} {n}")))
                            .role(Role::ColumnHeader)
                            .aria_label(text.clone()))
                        .observed()
                        .text(text.clone()),
                );
            }
            table = table.child(El::new().tag("thead").child(headed));
            let mut body = El::new().tag("tbody");
            for (n, row) in rows.iter().enumerate() {
                let mut one = crate::rows::row_el((id.clone(), format!("row {at} {n}")))
                    .style("display", "grid")
                    .style("width", format!("{width}px"))
                    .style("grid-template-columns", tracks.clone());
                for text in row {
                    one = one.child(El::new().tag("td").text(text.clone()));
                }
                body = body.child(one);
            }
            el(&STYLES, "html").child(table.child(body))
        }
        NotebookOutput::Error {
            name,
            message,
            trace,
        } => el(&STYLES, "printed failed")
            .tag("pre")
            .attr("aria-label", t.error_output)
            .text(if trace.is_empty() {
                format!("{name}: {message}")
            } else {
                trace.clone()
            }),
    }
}

use crate::notebook_parts::code_lines;

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui_kit::{IntoElement, Role};

    use crate::{
        file_viewer::{FileViewer, FileViewerProps},
        harness::{all, app, find, open, painted, room, says},
        readers::{Notebook, NotebookCell, NotebookOutput, Readers, Reading, ViewedFile},
    };

    fn notebook_in(
        notebook: Notebook,
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        let notebook = Rc::new(notebook);
        let readers = Readers {
            notebook: Rc::new(move |_, _| Reading::Ready(notebook.clone())),
            ..Readers::default()
        };
        move |_, _| {
            room(
                FileViewer::new(
                    "viewer",
                    FileViewerProps {
                        file: Some(ViewedFile::new("a.ipynb", "a.ipynb")),
                        ..FileViewerProps::default()
                    },
                )
                .readers(readers.clone())
                .into_any_element(),
            )
        }
    }

    fn code(count: Option<u32>, text: &str, outputs: Vec<NotebookOutput>) -> NotebookCell {
        NotebookCell::Code {
            count,
            text: text.to_owned(),
            outputs,
        }
    }

    #[test]
    fn shows_its_words_its_code_and_its_raw_cells_with_each_code_cells_number() {
        let mut app = app();
        let cx = open(
            &mut app,
            notebook_in(Notebook {
                language: "python".into(),
                cells: vec![
                    NotebookCell::Markdown("# A title\n\nSome words.".into()),
                    code(Some(3), "x = 1\n", Vec::new()),
                    NotebookCell::Raw("raw words".into()),
                ],
            }),
        );
        assert!(find(cx, Role::Heading, "A title").is_some());
        for text in ["Some words.", "x = 1", "raw words", "3"] {
            assert!(says(cx, text), "{text}: {:?}", painted(cx));
        }
    }

    #[test]
    fn shows_what_each_cell_printed_and_how_it_failed() {
        let mut app = app();
        let cx = open(
            &mut app,
            notebook_in(Notebook {
                language: "python".into(),
                cells: vec![code(
                    None,
                    "go()",
                    vec![
                        NotebookOutput::Text {
                            text: "printed\n".into(),
                            stderr: false,
                        },
                        NotebookOutput::Text {
                            text: "warned\n".into(),
                            stderr: true,
                        },
                        NotebookOutput::Markdown("An *answer*, **bold**".into()),
                        NotebookOutput::Picture {
                            url: "data:image/svg+xml,%3Csvg width=\"40\" height=\"20\"/%3E".into(),
                            alt: "Refunds by day".into(),
                        },
                        NotebookOutput::Table {
                            head: vec!["partner".into(), "amount".into()],
                            rows: vec![vec!["Globex".into(), "1,204.50".into()]],
                        },
                        NotebookOutput::Error {
                            name: "Boom".into(),
                            message: "it broke".into(),
                            trace: String::new(),
                        },
                    ],
                )],
            }),
        );
        for text in ["printed", "warned", "Globex", "1,204.50", "Boom: it broke"] {
            assert!(says(cx, text), "{text}: {:?}", painted(cx));
        }
        assert_eq!(all(cx, Role::ColumnHeader).len(), 2);
        assert!(
            !painted(cx).iter().any(|text| text.contains('*')),
            "its words are drawn as markdown: {:?}",
            painted(cx)
        );
        let drawn = find(cx, Role::Image, "Refunds by day").expect("the picture it drew");
        assert_eq!(
            (
                f32::from(drawn.bounds.size.width),
                f32::from(drawn.bounds.size.height)
            ),
            (40., 20.)
        );
    }

    #[test]
    fn says_so_where_it_is_empty() {
        let mut app = app();
        let cx = open(
            &mut app,
            notebook_in(Notebook {
                language: "r".into(),
                cells: Vec::new(),
            }),
        );
        assert!(says(cx, "Nothing in this file."));
    }
}
