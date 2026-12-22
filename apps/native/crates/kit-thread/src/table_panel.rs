//! `thread/TablePanel`: a CSV or TSV in the side panel: as a table, its rows read as the person nears their end, or
//! its source. One that doesn't read as a table is its source alone, under why.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    fonts::Family,
    foundations::IconName,
    primitives::{
        ActionButton, CopyButton, OptionTip, Problem, Segmented, SegmentedOption, SidePanel,
        SidePanelBody, SidePanelTitle, Skeleton, Width,
    },
};
use althar_kit_reads::{
    code::{CodeLines, CodeRead},
    shell::TableRef,
    table::{Cell, Table, TableProps, columns::columns_of},
};
use althar_words::{types::TablePanelText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, ScrollHandle, SharedString, Styled as _, TextRun, Window, div, font, px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/TablePanel/TablePanel.module.css");

/// How it shows: as a table, or its source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TableWay {
    #[default]
    Table,
    Source,
}

impl TableWay {
    pub fn value(self) -> &'static str {
        match self {
            TableWay::Table => "table",
            TableWay::Source => "source",
        }
    }
}

/// How many of the first rows lay out its columns, which keep those widths as the rest come.
const LAID_OUT_BY: usize = 100;

/// What a story's JSON gives a table panel.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TablePanelProps {
    /// Where it is, as the person reads it.
    pub path: SharedString,
    /// Its rows as far as they are read; none while its first ones are.
    pub table: Option<TableRef>,
    /// More rows than those read.
    pub more: bool,
    /// It couldn't be read as a table, in words: said in its place, over its source where that reads.
    pub error: Option<SharedString>,
    /// Its source, as written: absent while it is read, null where it can't be.
    #[serde(deserialize_with = "present")]
    pub source: Option<Option<CodeRead>>,
    pub way: Option<TableWay>,
    pub default_way: Option<TableWay>,
}

/// A field that is there, null or not, as `Some`; absent, `None`.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(de).map(Some)
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnWay = Rc<dyn Fn(TableWay, &mut Window, &mut App)>;

/// A CSV or TSV beside the conversation.
#[derive(IntoElement)]
pub struct TablePanel {
    id: ElementId,
    props: TablePanelProps,
    on_close: Then,
    on_open: Option<Then>,
    on_way: Option<OnWay>,
    on_more: Option<Then>,
    text: TablePanelText,
}

impl TablePanel {
    pub fn new(
        id: impl Into<ElementId>,
        props: TablePanelProps,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> TablePanel {
        TablePanel {
            id: id.into(),
            props,
            on_close: Rc::new(on_close),
            on_open: None,
            on_way: None,
            on_more: None,
            text: words().kit.thread.table_panel,
        }
    }

    /// Open it in the editor. Without it, there is no such button.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TablePanel {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Reads the next rows: called as the rows read near their end, as long as there are more (`more`).
    pub fn on_more(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TablePanel {
        self.on_more = Some(Rc::new(on));
        self
    }

    pub fn on_way_change(
        mut self,
        on: impl Fn(TableWay, &mut Window, &mut App) + 'static,
    ) -> TablePanel {
        self.on_way = Some(Rc::new(on));
        self
    }
}

/// Whether the rows read are near their end: within a screen of it, as the web's `near` measures its box.
fn near(scroll_height: f32, scroll_top: f32, client_height: f32) -> bool {
    scroll_height - scroll_top - client_height < client_height
}

/// Whether to read on: there are more rows, and the table's box, once laid out, is scrolled near the end of those
/// read. The web asks as the box scrolls and as its rows change; here as it is drawn, which a scroll and new rows
/// both bring about.
fn reads_on(more: bool, scroll: &ScrollHandle) -> bool {
    let client = f32::from(scroll.bounds().size.height);
    more && client > 0.
        && near(
            f32::from(scroll.max_offset().y) + client,
            -f32::from(scroll.offset().y),
            client,
        )
}

/// `.path`'s size: `font: 11px var(--mono)`.
const PATH: f32 = 11.;

/// Its name: the last part of its path.
fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The way it shows: its source where it doesn't read as a table.
fn shown_way(chosen: TableWay, error: bool) -> TableWay {
    if error { TableWay::Source } else { chosen }
}

impl RenderOnce for TablePanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let TablePanel {
            id,
            props,
            on_close,
            on_open,
            on_way,
            on_more,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let kept = window.use_keyed_state(child("way"), cx, {
            let start = props.default_way.unwrap_or_default();
            move |_, _| start
        });
        let chosen = props.way.unwrap_or(*kept.read(cx));
        let error = props.error.clone();
        let way = shown_way(chosen, error.is_some());
        let set_way: OnWay = {
            let (kept, on_way) = (kept.clone(), on_way.clone());
            Rc::new(move |way, window, cx| {
                kept.update(cx, |kept, cx| {
                    *kept = way;
                    cx.notify();
                });
                if let Some(on) = &on_way {
                    on(way, window, cx);
                }
                window.refresh();
            })
        };
        let name: SharedString = name_of(&props.path).to_owned().into();
        // The table's box, followed as it scrolls. It is measured as it is drawn, so the first frame asks for one
        // more to read it by; each call waits for the frame after, as the web's effect runs after its render.
        let scroll = window
            .use_keyed_state(child("scroll"), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        if let Some(more) = on_more
            .clone()
            .filter(|_| props.more && way == TableWay::Table)
        {
            if f32::from(scroll.bounds().size.height) == 0. {
                window.request_animation_frame();
            } else if reads_on(props.more, &scroll) {
                window.on_next_frame(move |window, cx| more(window, cx));
            }
        }
        let shown = props.table.as_ref().filter(|table| !table.head.is_empty());
        let whole = match &props.source {
            Some(Some(source)) if !source.cut => Some(source.text.clone()),
            _ => None,
        };

        let mut actions: Vec<AnyElement> = Vec::new();
        if error.is_none() && shown.is_some() {
            let option = |one: TableWay, label: &str, tip: &str| SegmentedOption {
                tooltip: Some(OptionTip {
                    label: tip.to_owned().into(),
                    kbd: Some(t.show_key.into()),
                }),
                ..SegmentedOption::new(one.value(), label.to_owned())
            };
            let set_way = set_way.clone();
            actions.push(
                Segmented::new(
                    child("way-switch"),
                    vec![
                        option(TableWay::Table, t.table, t.table_tip),
                        option(TableWay::Source, t.source, t.source_tip),
                    ],
                    Some(way.value().into()),
                )
                .label(t.show)
                .on_change(move |value, window, cx| {
                    let way = match value.as_ref() {
                        "source" => TableWay::Source,
                        _ => TableWay::Table,
                    };
                    set_way(way, window, cx)
                })
                .into_any_element(),
            );
        }
        if let (TableWay::Source, Some(whole)) = (way, whole) {
            actions.push(CopyButton::new(child("copy"), whole).into_any_element());
            // the web's CopyButton says what came of it in a live region after its button: an item of the row
            actions.push(
                El::new()
                    .tag("span")
                    .attr("aria-live", "polite")
                    .into_any_element(),
            );
        }
        if let Some(open) = on_open {
            actions.push(
                ActionButton::new(child("open"), t.open)
                    .icon(IconName::External)
                    .on_click(move |_, window, cx| open(window, cx))
                    .into_any_element(),
            );
        }

        // `max-width: max-content`, which the engine doesn't read: its words as wide as they are set.
        let wide = {
            let run = TextRun {
                len: props.path.len(),
                font: font(Family::Mono.name()),
                color: Default::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let text = window.text_system();
            text.shape_line(props.path.clone(), px(PATH), &[run], None)
                .width
        };
        let head = el(&STYLES, "path")
            .tag("span")
            .style("max-width", format!("{}px", f32::from(wide).ceil()))
            .text(props.path.clone());
        let count = shown
            .and_then(|shown| shown.total)
            .filter(|_| error.is_none())
            .map(|total| el(&STYLES, "count").tag("span").text(t.rows(total as f64)));

        let body = match way {
            TableWay::Source => {
                let mut body = SidePanelBody::new(child("body"));
                if let Some(error) = &error {
                    body = body.child(
                        el(&STYLES, "problem")
                            .element(Problem::new(child("problem"), error.clone()).banner(true)),
                    );
                }
                match &props.source {
                    None => body = body.child(reading(&child("reading"))),
                    Some(Some(source)) => {
                        body = body.child(CodeLines::new(
                            child("source"),
                            props.path.clone(),
                            source.clone(),
                        ))
                    }
                    Some(None) if error.is_none() => {
                        body = body.child(el(&STYLES, "said").tag("p").text(t.unsourced))
                    }
                    Some(None) => {}
                }
                body.into_any_element()
            }
            TableWay::Table => match shown {
                None => {
                    let body = SidePanelBody::new(child("body"));
                    match props.table {
                        None => body.child(reading(&child("reading"))),
                        Some(_) => body.child(el(&STYLES, "said").tag("p").text(t.empty)),
                    }
                    .into_any_element()
                }
                Some(shown) => {
                    let mut body = SidePanelBody::new(child("body"))
                        .flex()
                        .flex_col()
                        .p(px(0.))
                        .overflow_hidden()
                        .child(rows(&child("table"), shown, &name, &scroll));
                    if let Some(total) = shown
                        .total
                        .filter(|total| !props.more && shown.rows.len() < *total)
                    {
                        body = body.child(
                            el(&STYLES, "held")
                                .tag("p")
                                .text(t.held(shown.rows.len() as f64, total as f64)),
                        );
                    }
                    body.into_any_element()
                }
            },
        };

        let close = on_close.clone();
        let mut panel = SidePanel::new(id.clone(), name.clone(), move |window, cx| {
            close(window, cx)
        })
        .head(SidePanelTitle::new(child("title"), name.clone()))
        .head(head)
        .head_class(&STYLES, "head")
        .actions(actions);
        if let Some(count) = count {
            panel = panel.head(count);
        }
        let toggling = error.is_none();
        let show_key = t.show_key;
        div()
            .id(child("keys"))
            .size_full()
            // as the panel it stands around lets itself be (`.panel`): no taller or wider than its room
            .min_w(px(0.))
            .min_h(px(0.))
            .on_key_down(move |event, window, cx| {
                let keys = &event.keystroke;
                if !toggling
                    || keys.key != show_key
                    || keys.modifiers.platform
                    || keys.modifiers.control
                    || keys.modifiers.alt
                {
                    return;
                }
                cx.stop_propagation();
                set_way(
                    match way {
                        TableWay::Table => TableWay::Source,
                        TableWay::Source => TableWay::Table,
                    },
                    window,
                    cx,
                );
            })
            .child(panel.child(body))
    }
}

/// Its lines' places, while they are read.
fn reading(id: &ElementId) -> El {
    let bar = |at: usize, width: f32| {
        Skeleton::new(ElementId::NamedChild(
            Arc::new(id.clone()),
            at.to_string().into(),
        ))
        .width(Width::Share(width))
    };
    el(&STYLES, "reading")
        .attr("aria-busy", "true")
        .element(bar(0, 0.54).height(14.))
        .element(bar(1, 0.96))
        .element(bar(2, 0.91))
        .element(bar(3, 0.72))
}

/// The table, scrolled both ways in the panel's body: its columns laid out by its first rows, so they keep their
/// widths as the rest come.
fn rows(
    id: &ElementId,
    table: &TableRef,
    label: &SharedString,
    scroll: &ScrollHandle,
) -> AnyElement {
    let head: Vec<String> = table.head.iter().map(ToString::to_string).collect();
    let first: Vec<Vec<String>> = table
        .rows
        .iter()
        .take(LAID_OUT_BY)
        .map(|row| row.iter().map(ToString::to_string).collect())
        .collect();
    let laid = columns_of(&head, &first, 4, 40);
    Table::new(
        id.clone(),
        table.head.iter().cloned().map(Cell::from).collect(),
        table
            .rows
            .iter()
            .map(|row| row.iter().cloned().map(Cell::from).collect())
            .collect(),
    )
    .props(TableProps {
        row_headers: false,
        align: laid.align,
        widths: Some(laid.widths),
        fill: true,
        ..TableProps::default()
    })
    .label(label.clone())
    .track_scroll(scroll)
    .flex_1()
    .min_h(px(0.))
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads more rows as the person scrolls within a screen of the end of those read, and not before.
    #[test]
    fn reads_more_rows_within_a_screen_of_the_end_of_those_read_and_not_before() {
        assert!(!near(4000., 1000., 500.));
        assert!(near(4000., 3100., 500.));
    }

    /// Reads no more where there are none, nor before its box is laid out.
    #[test]
    fn reads_no_more_where_there_are_none() {
        let scroll = ScrollHandle::new();
        assert!(near(500., 0., 500.));
        assert!(!reads_on(false, &scroll));
        assert!(!reads_on(true, &scroll));
    }

    #[test]
    fn its_name_is_the_last_part_of_its_path() {
        assert_eq!(name_of("reports/refunds-by-day.csv"), "refunds-by-day.csv");
        assert_eq!(name_of("none.csv"), "none.csv");
    }

    #[test]
    fn one_that_does_not_read_as_a_table_is_its_source() {
        assert_eq!(shown_way(TableWay::Table, true), TableWay::Source);
        assert_eq!(shown_way(TableWay::Table, false), TableWay::Table);
        assert_eq!(shown_way(TableWay::Source, false), TableWay::Source);
    }

    #[test]
    fn a_null_source_is_there_and_cannot_be_read() {
        let props: TablePanelProps =
            serde_json::from_str(r#"{ "path": "a.csv", "source": null }"#).unwrap();
        assert_eq!(props.source, Some(None));
        let props: TablePanelProps = serde_json::from_str(r#"{ "path": "a.csv" }"#).unwrap();
        assert_eq!(props.source, None);
    }

    /// The web's cases, pressed and typed as a person does, in GPUI's test window.
    mod window {
        use gpui_kit::{Role, accesskit};

        use super::*;
        use crate::harness::{all, app, find, key, node, nodes, open, press, says};

        fn table() -> TableRef {
            TableRef {
                head: vec!["day".into(), "refunds".into()],
                rows: vec![vec!["2026-11-02".into(), "14".into()]],
                total: Some(1),
            }
        }

        fn source() -> CodeRead {
            CodeRead {
                text: "day,refunds\n2026-11-02,14\n".into(),
                from: 1,
                total: 2,
                cut: false,
            }
        }

        /// A panel of `props`, in a room 700 by 500.
        fn shown(props: TablePanelProps) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
            move |_, _| {
                div()
                    .w(px(700.))
                    .h(px(500.))
                    .child(TablePanel::new("panel", props.clone(), |_, _| {}).on_open(|_, _| {}))
                    .into_any_element()
            }
        }

        fn props(path: &str) -> TablePanelProps {
            serde_json::from_str(&format!(r#"{{ "path": "{path}" }}"#)).unwrap()
        }

        /// By `m` it shows the other way, from anywhere in it that isn't a field; a modifier's `m` is another key.
        #[test]
        fn switches_between_the_table_and_its_source_by_m_but_not_as_the_person_types_nor_with_a_modifier()
         {
            let t = words().kit.thread.table_panel;
            let mut app = app();
            let cx = open(
                &mut app,
                shown(TablePanelProps {
                    table: Some(table()),
                    source: Some(Some(source())),
                    ..props("r.csv")
                }),
            );
            // focus goes into the panel, as the web's test puts it on this button
            press(Role::Button, t.open, cx);
            key(&format!("cmd-{}", t.show_key), cx);
            assert!(find(Role::ColumnHeader, "day", cx).is_some());
            key(t.show_key, cx);
            assert!(
                nodes(cx)
                    .iter()
                    .all(|node| node.node.role() != Role::ColumnHeader)
            );
            assert_eq!(
                node(Role::RadioButton, t.source, cx).node.toggled(),
                Some(accesskit::Toggled::True)
            );
            press(Role::RadioButton, t.table, cx);
            assert!(find(Role::ColumnHeader, "day", cx).is_some());
        }

        /// What is wrong stands over the source, with no way to switch; a source that can't be read isn't said.
        #[test]
        fn shows_the_source_alone_under_what_is_wrong_where_it_doesnt_read_as_a_table_and_no_source_where_it_cant_be_read()
         {
            let t = words().kit.thread.table_panel;
            let mut app = app();
            let cx = open(
                &mut app,
                shown(TablePanelProps {
                    error: Some("This file doesn’t read as a table.".into()),
                    source: Some(Some(source())),
                    ..props("r.csv")
                }),
            );
            assert!(says("This file doesn’t read as a table.", cx));
            assert!(says("2026-11-02,14", cx));
            assert!(
                nodes(cx)
                    .iter()
                    .all(|node| node.node.role() != Role::RadioGroup)
            );
            let cx = open(
                &mut app,
                shown(TablePanelProps {
                    error: Some("This file isn’t in the task’s worktree.".into()),
                    source: Some(None),
                    ..props("r.csv")
                }),
            );
            assert!(says("This file isn’t in the task’s worktree.", cx));
            assert!(!says("2026-11-02,14", cx));
            assert!(!says(t.unsourced, cx));
        }

        /// A table whose source can't be read says so in its place, with nothing to copy.
        #[test]
        fn says_its_source_cant_be_shown_where_it_reads_as_a_table_but_not_as_written() {
            let t = words().kit.thread.table_panel;
            let mut app = app();
            let cx = open(
                &mut app,
                shown(TablePanelProps {
                    table: Some(table()),
                    source: Some(None),
                    default_way: Some(TableWay::Source),
                    ..props("r.csv")
                }),
            );
            assert!(says(t.unsourced, cx));
            let copy = words().kit.primitives.copy_button.copy;
            assert!(all(Role::Button, copy, cx).is_empty());
        }

        /// While more rows may come it says nothing of those held; once none do, how many of all show.
        #[test]
        fn says_how_many_of_all_the_rows_show_once_it_holds_no_more_of_them() {
            let t = words().kit.thread.table_panel;
            let held = t.held(1., 12_480.);
            let all_rows = TableRef {
                total: Some(12_480),
                ..table()
            };
            let mut app = app();
            let cx = open(
                &mut app,
                shown(TablePanelProps {
                    table: Some(all_rows.clone()),
                    more: true,
                    ..props("r.csv")
                }),
            );
            assert!(!says(&held, cx));
            let cx = open(
                &mut app,
                shown(TablePanelProps {
                    table: Some(all_rows),
                    ..props("r.csv")
                }),
            );
            assert!(says(&held, cx));
            assert!(says(&t.rows(12_480.), cx));
        }
    }
}
