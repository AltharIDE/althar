//! `thread/FileArtifact`: a file it wrote: what it is, where it lives, how big, and a way in. A document's preview
//! opens it in the side panel when the shell can open documents; the whole preview is the button's target, though the
//! button holds only its words. A file with nothing to preview is its head alone.
//!
//! Not yet as the web's:
//! - the preview's fade is a `mask-image`, which the engine doesn't draw: a long document is cut at the preview's
//!   edge, whole to it;
//! - an element placed absolutely stands on its parent here, never on an ancestor further up, so the document's pill
//!   is drawn beside its button (on the preview, where the web's `.more::after` and `.pill` stand) rather than inside
//!   it, shown as the button is focused by what it says of itself; the preview and, for a file the panel shows, the
//!   card hear the press the web's `::after` takes for the button;
//! - the space after the dot between its folder and its facts is one that doesn't break, as a line's last space
//!   takes no room in the engine's lines;
//! - the web's `text` override (`Partial<FileArtifactText>`, a copy button's words among them) is not carried.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::ObservePart as _,
    primitives::{
        ActionButton, CopyButton, HeadingLevel, Path, Pressable, Problem, ProblemSize, Skeleton,
        Width,
    },
};
use althar_kit_reads::{
    markdown::Markdown,
    shell::{DocRef, ShownFile, TableRef, thread_shell},
    table::{Cell, Table, TableProps, columns::columns_of},
};
use althar_words::{types::FileArtifactText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/FileArtifact/FileArtifact.module.css");

/// How much of a table its preview shows: its first rows, and its first columns.
const PREVIEW_ROWS: usize = 5;
const PREVIEW_COLUMNS: usize = 6;

/// What a story's JSON gives a file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileArtifactProps {
    pub path: SharedString,
    /// Where the host reads it from, where that isn't its path as shown: handed to the side panel with it.
    pub source: Option<SharedString>,
    /// What kind of file: Markdown, CSV.
    pub kind: SharedString,
    pub size: Option<SharedString>,
    pub lines: Option<f64>,
    /// Its contents, as markdown: the preview, and what the panel shows. Without it, there is no preview.
    pub body: Option<SharedString>,
    /// Its rows, for a CSV or TSV, as far as they were read: its first few show as a small table in place of a
    /// document's preview, with how many more there are, and the panel shows them all. Given with `error`, it is one
    /// that doesn't read as a table: what is wrong opens it in the panel, to its source.
    pub table: Option<TableRef>,
    /// A table's rows are still being counted: the line under its preview keeps its place until they are, so nothing
    /// moves as the count comes. On while its `total` is unknown, unless they can't be counted.
    #[serde(deserialize_with = "flag")]
    pub counting: Option<bool>,
    /// Its contents are still being read: the preview's place shows, without words.
    pub loading: bool,
    /// Its contents couldn't be read, in words: shown where the preview would be.
    pub error: Option<SharedString>,
    /// Its kind shows in the side panel and has no preview here, as a PDF or a film: the whole card opens it there.
    pub shows: bool,
    /// How many blocks the preview shows.
    pub preview: usize,
}

impl Default for FileArtifactProps {
    fn default() -> FileArtifactProps {
        FileArtifactProps {
            path: SharedString::default(),
            source: None,
            kind: SharedString::default(),
            size: None,
            lines: None,
            body: None,
            table: None,
            counting: None,
            loading: false,
            error: None,
            shows: false,
            preview: 4,
        }
    }
}

/// A flag where it is one: a default the export keeps as its source (`table?.total === undefined`) is none, and
/// worked out here.
fn flag<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<bool>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Is(bool),
        Other(serde::de::IgnoredAny),
    }
    Ok(match Flag::deserialize(de)? {
        Flag::Is(on) => Some(on),
        Flag::Other(_) => None,
    })
}

/// Its name: the last part of its path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// What a file's contents come to on its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reads {
    /// It shows as a table: it has a head, is read, and nothing is wrong.
    tabled: bool,
    /// A table that doesn't read as one: it opens all the same, to its source under what is wrong.
    unread: bool,
    /// There is something to open in the panel.
    readable: bool,
}

impl FileArtifactProps {
    fn reads(&self) -> Reads {
        let whole = !self.loading && self.error.is_none();
        let tabled = whole && self.table.as_ref().is_some_and(|t| !t.head.is_empty());
        let unread = self.table.is_some() && !self.loading && self.error.is_some();
        let said = self.body.as_ref().is_some_and(|b| !b.trim().is_empty());
        Reads {
            tabled,
            unread,
            readable: unread || ((tabled || said) && whole),
        }
    }

    /// What is known of it, in a line: its kind, its size, its lines.
    fn facts(&self, t: &FileArtifactText) -> String {
        [
            Some(self.kind.to_string()),
            self.size.as_ref().map(ToString::to_string),
            self.lines.map(|lines| t.lines(lines)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    /// What the side panel is handed: a table as a table, with no body; a document by its body.
    fn doc(&self) -> DocRef {
        DocRef {
            title: None,
            path: Some(self.path.clone()),
            source: self.source.clone(),
            body: match (&self.table, &self.body) {
                (None, Some(body)) => body.clone(),
                _ => SharedString::default(),
            },
            table: self.table.clone(),
        }
    }

    /// A table's rows are still being counted, as told, or while its total isn't known.
    fn counts(&self) -> bool {
        self.counting
            .unwrap_or_else(|| self.table.as_ref().is_none_or(|t| t.total.is_none()))
    }
}

/// A table's first rows and columns, and how many more of each there are.
#[derive(Clone, Debug, PartialEq)]
struct Previewed {
    head: Vec<SharedString>,
    rows: Vec<Vec<SharedString>>,
    /// The line under them, where there is more than they show; none where they are the whole of it.
    left: Option<String>,
}

fn previewed(table: &TableRef, t: &FileArtifactText) -> Previewed {
    let head: Vec<SharedString> = table.head.iter().take(PREVIEW_COLUMNS).cloned().collect();
    let first = || table.rows.iter().take(PREVIEW_ROWS);
    let rows: Vec<Vec<SharedString>> = first()
        .map(|row| row.iter().take(PREVIEW_COLUMNS).cloned().collect())
        .collect();
    let wide = first()
        .map(Vec::len)
        .chain([table.head.len()])
        .max()
        .unwrap_or(0);
    let left: Vec<String> = [
        table
            .total
            .filter(|total| *total > rows.len())
            .map(|total| t.more_rows((total - rows.len()) as f64)),
        (wide > head.len()).then(|| t.more_columns((wide - head.len()) as f64)),
    ]
    .into_iter()
    .flatten()
    .collect();
    Previewed {
        head,
        rows,
        left: (!left.is_empty()).then(|| left.join(" · ")),
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A file it wrote.
#[derive(IntoElement)]
pub struct FileArtifact {
    id: ElementId,
    props: FileArtifactProps,
    on_open: Option<Then>,
    text: FileArtifactText,
}

impl FileArtifact {
    pub fn new(id: impl Into<ElementId>, props: FileArtifactProps) -> FileArtifact {
        FileArtifact {
            id: id.into(),
            props,
            on_open: None,
            text: words().kit.thread.file_artifact,
        }
    }

    /// What its Open says, where it goes elsewhere than the editor.
    pub fn opens_in(mut self, open: &'static str) -> FileArtifact {
        self.text.open = open;
        self
    }

    /// Open it in the editor. Without it, there is no Open.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> FileArtifact {
        self.on_open = Some(Rc::new(on));
        self
    }
}

/// The pill a preview shows in its corner: the button's words.
/// A part of its own: it eases in as the preview is pointed at.
fn pill(id: ElementId, t: &FileArtifactText) -> El {
    // The button's name says it.
    el(&STYLES, "pill")
        .tag("span")
        .attr("aria-hidden", "true")
        .on(div().id(id))
        .finish(|pill| pill.part("pill").into_any_element())
        .text(t.read_more)
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Arrow).size(11.)),
        )
}

impl RenderOnce for FileArtifact {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let FileArtifact {
            id,
            props,
            on_open,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let shell = thread_shell();
        let name: SharedString = name_of(&props.path).to_owned().into();
        let Reads {
            tabled,
            unread,
            readable,
        } = props.reads();
        let opens = shell.open_doc.is_some();
        let open_doc: Option<Then> = shell.open_doc.clone().filter(|_| readable).map(|open| {
            let doc = props.doc();
            Rc::new(move |window: &mut Window, cx: &mut App| open(doc.clone(), window, cx)) as Then
        });
        // The button over a preview: `over` where it covers the preview itself (a table's), and holds its pill.
        let more = |over: bool, window: &mut Window, cx: &mut App| -> Option<(El, Option<El>)> {
            let open = open_doc.clone()?;
            let press = child("more");
            let (host, pointer) = Pressable {
                on_click: Some(Rc::new(move |_, window, cx| open(window, cx))),
                description: Some(name.clone()),
                ..Pressable::new(
                    press.clone(),
                    t.read_more.into(),
                    forced::take(Kind::new("button").attr("class", "more")),
                )
            }
            .build(window, cx);
            let button = el(&STYLES, "more")
                .tag("button")
                .id(press)
                .pointer(pointer)
                .on(host)
                .observed();
            Some(match over {
                true => (button.child(pill(child("pill"), &t)), None),
                // beside it, on the preview: shown as the button is focused, as `.more:focus-visible .pill` shows it
                false => (
                    button,
                    Some(pill(child("pill"), &t).when(pointer.focus_visible, |pill| {
                        pill.style("opacity", "1").style("transform", "none")
                    })),
                ),
            })
        };
        // A preview, with its hover as a story forces it.
        let preview = |class: &'static str| {
            let hover = forced::take(Kind::new("div").attr("class", "preview")).hover;
            el(&STYLES, class)
                .id(child("preview"))
                .when(hover, |preview| preview.state(State::Hover, true))
        };
        let failed = |error: SharedString| {
            // on the problem's own root, which is a row (`.problem`)
            el(&STYLES, "failed")
                .style("display", "flex")
                .styling(Problem::new(child("failed"), error).size(ProblemSize::Small))
        };

        let viewed: Option<Then> = shell.open_file.clone().filter(|_| props.shows).map(|open| {
            let file = ShownFile {
                path: props.path.clone(),
                source: props.source.clone(),
                sent: false,
            };
            Rc::new(move |window: &mut Window, cx: &mut App| open(file.clone(), window, cx)) as Then
        });

        // The head: its mark, its name over where it is and what is known of it, and what can be done with it.
        let mut meta = el(&STYLES, "meta").tag("span");
        let folder = &props.path[..props.path.len() - name.len()];
        if !folder.is_empty() {
            meta = meta
                .child(
                    el(&STYLES, "dir")
                        .tag("span")
                        .element(Path::new(child("dir"), folder.to_owned())),
                )
                // " · ", kept as written (`white-space: pre`): the space after it as one that doesn't break, since a
                // line's last space takes no room in the engine's lines, `pre` or not
                .child(el(&STYLES, "sep").tag("span").text(" ·\u{a0}"));
        }
        meta = meta.child(el(&STYLES, "facts").tag("span").text(props.facts(&t)));
        let mut actions = el(&STYLES, "actions").tag("span");
        if let Some(view) = viewed.clone() {
            let press = child("view");
            let (host, pointer) = Pressable {
                on_click: Some(Rc::new(move |_, window, cx| {
                    // the card hears it too, as the button's `::after` covers it
                    cx.stop_propagation();
                    view(window, cx)
                })),
                description: Some(name.clone()),
                ..Pressable::new(
                    press.clone(),
                    t.view.into(),
                    forced::take(Kind::new("button").attr("class", "view")),
                )
            }
            .build(window, cx);
            actions = actions.child(
                el(&STYLES, "view")
                    .tag("button")
                    .id(press)
                    .pointer(pointer)
                    .on(host)
                    .observed()
                    .child(El::new().tag("span").text(t.view))
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Arrow).size(11.)),
                    ),
            );
        }
        if let (true, None, Some(body)) = (readable, &props.table, &props.body) {
            // with the place where it says what came of it (`<span aria-live>`), an item of the row as on the web
            actions = actions
                .element(CopyButton::new(child("copy"), body.clone()))
                .child(El::new().tag("span"));
        }
        if let Some(open) = on_open {
            actions = actions.element(
                ActionButton::new(child("open"), t.open)
                    .icon(IconName::External)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        open(window, cx)
                    }),
            );
        }
        let head = el(&STYLES, "head")
            .child(
                el(&STYLES, "icon")
                    .tag("span")
                    .child(El::new().tag("svg").styling(Icon::new(IconName::File))),
            )
            .child(
                el(&STYLES, "main")
                    .tag("span")
                    .child(el(&STYLES, "title").tag("span").text(name.clone()))
                    .child(meta),
            )
            .child(actions);

        // What it holds, under its head.
        let body: Option<El> = if props.loading {
            let bar = |at: &str, width: f32| Skeleton::new(child(at)).width(Width::Share(width));
            Some(
                el(&STYLES, "preview reading")
                    .attr("aria-busy", "true")
                    .element(bar("reading-0", 0.48).height(11.))
                    .element(bar("reading-1", 0.92))
                    .element(bar("reading-2", 0.86)),
            )
        } else if let Some(error) = props.error.clone() {
            Some(match (unread && opens, more(true, window, cx)) {
                (true, Some((more, _))) => preview("preview tabled opens")
                    .child(failed(error))
                    .child(more),
                _ => failed(error),
            })
        } else if let Some(table) = &props.table {
            Some(match tabled {
                false => el(&STYLES, "said").tag("p").text(t.empty),
                true => {
                    let shown = previewed(table, &t);
                    let text = |cells: &[SharedString]| -> Vec<String> {
                        cells.iter().map(ToString::to_string).collect()
                    };
                    let laid = columns_of(
                        &text(&shown.head),
                        &shown.rows.iter().map(|row| text(row)).collect::<Vec<_>>(),
                        3,
                        24,
                    );
                    let rows = Table::new(
                        child("table"),
                        shown.head.iter().cloned().map(Cell::from).collect(),
                        shown
                            .rows
                            .iter()
                            .map(|row| row.iter().cloned().map(Cell::from).collect())
                            .collect(),
                    )
                    .props(TableProps {
                        row_headers: false,
                        align: laid.align,
                        widths: Some(laid.widths),
                        fit: true,
                        ..TableProps::default()
                    })
                    .label(t.first_rows)
                    .tab_index(-1)
                    // `.preview .table`, on the table's own box; its cells take theirs from the class around them
                    .heights(28., 30.)
                    .rounded(px(0.))
                    .bg(gpui_kit::transparent_black())
                    .shadow(Vec::new())
                    .overflow_hidden();
                    let mut preview = preview(if opens {
                        "preview tabled opens"
                    } else {
                        "preview tabled"
                    })
                    .child(el(&STYLES, "table").element(rows));
                    // Rows not yet counted keep the line's place, so nothing moves as the count comes.
                    let counting = props.counts();
                    if shown.left.is_some() || counting {
                        preview =
                            preview.child(el(&STYLES, "left").tag("p").text(match counting {
                                true => "\u{a0}".to_owned(),
                                false => shown.left.unwrap_or_default(),
                            }));
                    }
                    preview.when_some(more(true, window, cx), |preview, (more, _)| {
                        preview.child(more)
                    })
                }
            })
        } else {
            props.body.clone().map(|body| match body.trim().is_empty() {
                true => el(&STYLES, "said").tag("p").text(t.empty),
                false => {
                    let mut preview = preview(if opens { "preview opens" } else { "preview" })
                        .child(
                            el(&STYLES, "fade").element(
                                Markdown::new(child("body"), body)
                                    .range(None, Some(props.preview))
                                    .heading_level(HeadingLevel::H4),
                            ),
                        );
                    if let Some((more, pill)) = more(false, window, cx) {
                        // the whole preview is the button's target
                        if let Some(open) = open_doc.clone() {
                            preview = preview.on(div()
                                .id(child("preview"))
                                .cursor_pointer()
                                .on_click(move |_, window, cx| open(window, cx)));
                        }
                        preview = preview.child(more).children(pill);
                    }
                    preview
                }
            })
        };

        let mut host = div()
            .id(id.clone())
            .role(Role::Article)
            .aria_label(name.clone());
        if let Some(view) = viewed.clone() {
            host = host
                .cursor_pointer()
                .on_click(move |_, window, cx| view(window, cx));
        }
        el(&STYLES, "art")
            .tag("article")
            .when(viewed.is_some(), |art| art.class(&STYLES, "viewed"))
            .id(id)
            .on(host)
            .observed()
            .child(head)
            .children(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(cells: &[&str]) -> Vec<SharedString> {
        cells.iter().map(|cell| (*cell).to_owned().into()).collect()
    }

    fn file(json: &str) -> FileArtifactProps {
        serde_json::from_str(json).unwrap()
    }

    fn t() -> FileArtifactText {
        words().kit.thread.file_artifact
    }

    #[test]
    fn opens_its_document_by_where_the_host_reads_it_shown_by_its_name() {
        let props = file(
            r##"{ "path": "docs/notes.md", "source": "/t/kestrel/task/api/docs/notes.md", "kind": "Markdown",
                 "body": "# Notes" }"##,
        );
        assert!(props.reads().readable);
        assert_eq!(
            props.doc(),
            DocRef {
                path: Some("docs/notes.md".into()),
                source: Some("/t/kestrel/task/api/docs/notes.md".into()),
                body: "# Notes".into(),
                ..DocRef::default()
            }
        );
    }

    #[test]
    fn opens_it_by_its_path_alone_where_the_host_gives_no_other() {
        let props = file(r##"{ "path": "docs/notes.md", "kind": "Markdown", "body": "# Notes" }"##);
        assert_eq!(
            props.doc(),
            DocRef {
                path: Some("docs/notes.md".into()),
                body: "# Notes".into(),
                ..DocRef::default()
            }
        );
    }

    #[test]
    fn opens_a_table_as_a_table_with_the_rows_read() {
        let props = file(
            r#"{ "path": "reports/refunds.csv", "source": "/t/kestrel/task/api/reports/refunds.csv", "kind": "CSV",
                 "table": { "head": ["day", "refunds"], "rows": [["2026-11-02", "14"]], "total": 1 } }"#,
        );
        assert!(props.reads().tabled && props.reads().readable);
        let doc = props.doc();
        assert_eq!(doc.body, "");
        assert_eq!(doc.table, props.table);
        assert_eq!(
            doc.source.as_deref(),
            Some("/t/kestrel/task/api/reports/refunds.csv")
        );
    }

    #[test]
    fn opens_a_table_that_does_not_read_as_one_to_its_source() {
        let props = file(
            r#"{ "path": "reports/refunds.csv", "kind": "CSV", "table": { "head": [], "rows": [] },
                 "error": "This file doesn’t read as a table." }"#,
        );
        assert_eq!(
            props.reads(),
            Reads {
                tabled: false,
                unread: true,
                readable: true
            }
        );
        assert_eq!(props.doc().table, Some(TableRef::default()));
        assert_eq!(props.doc().body, "");
    }

    #[test]
    fn nothing_opens_while_it_is_read_where_it_failed_or_is_empty() {
        let loading =
            file(r##"{ "path": "a.md", "kind": "Markdown", "body": "# A", "loading": true }"##);
        assert!(!loading.reads().readable);
        let failed = file(r#"{ "path": "a.md", "kind": "Markdown", "error": "Gone." }"#);
        assert!(!failed.reads().readable && !failed.reads().unread);
        let empty = file(r#"{ "path": "a.md", "kind": "Markdown", "body": "  \n" }"#);
        assert!(!empty.reads().readable);
        let none = file(
            r#"{ "path": "none.csv", "kind": "CSV", "table": { "head": [], "rows": [], "total": 0 } }"#,
        );
        assert!(!none.reads().readable && !none.reads().tabled);
    }

    #[test]
    fn previews_a_tables_first_five_rows_and_six_columns_and_says_how_many_more() {
        let head = ["a", "b", "c", "d", "e", "f", "g"];
        let rows: Vec<Vec<SharedString>> = (0..9)
            .map(|i| head.iter().map(|c| format!("{c}{i}").into()).collect())
            .collect();
        let table = TableRef {
            head: shared(&head),
            rows: rows.clone(),
            total: None,
        };
        let shown = previewed(&table, &t());
        assert_eq!(shown.head, shared(&["a", "b", "c", "d", "e", "f"]));
        assert_eq!(shown.rows.len(), 5);
        assert!(shown.rows.iter().all(|row| row.len() == 6));
        // Counted, and no more rows than those shown: only the columns past them.
        let counted = TableRef {
            total: Some(1),
            ..table
        };
        assert_eq!(
            previewed(&counted, &t()).left.as_deref(),
            Some("1 more column")
        );
        let long = TableRef {
            head: shared(&head[..3]),
            rows: rows.iter().map(|row| row[..3].to_vec()).collect(),
            total: Some(1_206),
        };
        assert_eq!(
            previewed(&long, &t()).left.as_deref(),
            Some("1,201 more rows")
        );
    }

    #[test]
    fn keeps_no_place_for_a_count_that_cannot_come() {
        let small = r#""path": "small.csv", "kind": "CSV", "table": { "head": ["a", "b"], "rows": [["a0", "b0"]] }"#;
        // Counting: the line is there, and says nothing.
        let counting = file(&format!("{{ {small} }}"));
        assert!(counting.counts());
        assert_eq!(previewed(counting.table.as_ref().unwrap(), &t()).left, None);
        let told = file(&format!(r#"{{ {small}, "counting": false }}"#));
        assert!(!told.counts());
        // A default the export keeps as its source is worked out here.
        let coded = file(&format!(
            r#"{{ {small}, "counting": "table?.total === undefined" }}"#
        ));
        assert!(coded.counts());
        let wide = shared(&["a", "b", "c", "d", "e", "f", "g"]);
        let table = TableRef {
            head: wide.clone(),
            rows: vec![wide],
            total: None,
        };
        assert_eq!(
            previewed(&table, &t()).left.as_deref(),
            Some("1 more column")
        );
    }

    #[test]
    fn says_what_is_known_of_it_in_a_line() {
        let props = file(
            r#"{ "path": "docs/api/refunds-rate-limits.md", "kind": "Markdown", "size": "2.1 KB", "lines": 64 }"#,
        );
        assert_eq!(props.facts(&t()), "Markdown · 2.1 KB · 64 lines");
        assert_eq!(name_of(&props.path), "refunds-rate-limits.md");
        assert_eq!(
            file(r#"{ "path": "notes.pdf", "kind": "PDF" }"#).facts(&t()),
            "PDF"
        );
        assert_eq!(name_of("notes.pdf"), "notes.pdf");
    }
}
