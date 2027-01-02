//! `thread/DocPanel`: a document at reading width, in the side panel: a file as a page (or its source), or the words
//! written into the thread. Loading, unreadable and empty each say so in its place.
//!
//! A markdown file is a page first, with what the task changed in it marked, and as it is, and its source, a press or
//! a key away; a document with no file behind it is only its words.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    foundations::IconName,
    primitives::{
        ActionButton, CopyButton, CopyText, OptionTip, Problem, Segmented, SegmentedOption,
        SidePanel, SidePanelBody, SidePanelTitle, Skeleton, Width,
    },
};
use althar_kit_reads::{
    code::{CodeLines, CodeRead, is_markdown_path},
    diff::{Diff, DiffLine},
    markdown::{Markdown, MarkdownFile, MarkdownSize, MarkedMarkdown, mark_changes},
    shell::DocRef,
};
use althar_words::{types::DocPanelText, words};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/DocPanel/DocPanel.module.css");

/// What a story's JSON gives a panel, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DocPanelProps {
    pub doc: DocRef,
    /// The document is still being read: its lines' places show, without words.
    pub loading: bool,
    /// The document couldn't be read, in words: shown in its place.
    pub error: Option<SharedString>,
    /// What the task changed in the file, as the diff of the whole of it.
    pub change: Option<Vec<DiffLine>>,
}

/// How a markdown file is shown: as a page, as a page with its change marked, or as its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageWay {
    Rendered,
    Changes,
    Source,
}

impl PageWay {
    fn value(self) -> &'static str {
        match self {
            PageWay::Rendered => "rendered",
            PageWay::Changes => "changes",
            PageWay::Source => "source",
        }
    }

    fn of(value: &str) -> Option<PageWay> {
        Some(match value {
            "rendered" => PageWay::Rendered,
            "changes" => PageWay::Changes,
            "source" => PageWay::Source,
            _ => return None,
        })
    }
}

/// The name the panel goes by: its file's, or its title.
pub fn name_of(doc: &DocRef) -> SharedString {
    match (&doc.path, &doc.title) {
        (Some(path), _) if !path.is_empty() => {
            path.rsplit('/').next().unwrap_or("").to_owned().into()
        }
        (_, Some(title)) => title.clone(),
        _ => SharedString::default(),
    }
}

/// The ways to see a markdown file.
pub fn ways_of(marked: bool) -> Vec<PageWay> {
    if marked {
        vec![PageWay::Rendered, PageWay::Changes, PageWay::Source]
    } else {
        vec![PageWay::Rendered, PageWay::Source]
    }
}

/// The way shown: the one chosen where it is on offer; else its change, where it has one, else the page.
pub fn way_of(chosen: Option<PageWay>, ways: &[PageWay]) -> PageWay {
    match chosen {
        Some(chosen) if ways.contains(&chosen) => chosen,
        _ if ways.contains(&PageWay::Changes) => PageWay::Changes,
        _ => PageWay::Rendered,
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// A document at reading width, in the side panel.
#[derive(IntoElement)]
pub struct DocPanel {
    id: ElementId,
    props: DocPanelProps,
    file: Option<Rc<MarkdownFile>>,
    on_close: Then,
    on_open: Option<Then>,
    text: DocPanelText,
}

impl DocPanel {
    pub fn new(
        id: impl Into<ElementId>,
        props: DocPanelProps,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> DocPanel {
        DocPanel {
            id: id.into(),
            props,
            file: None,
            on_close: Rc::new(on_close),
            on_open: None,
            text: words().kit.thread.doc_panel,
        }
    }

    /// Open the document in the editor. Without it, there is no such button.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> DocPanel {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Where the document is, so the pictures it names beside it can be drawn.
    pub fn file(mut self, file: impl Into<Rc<MarkdownFile>>) -> DocPanel {
        self.file = Some(file.into());
        self
    }
}

impl RenderOnce for DocPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let DocPanel {
            id,
            props,
            file,
            on_close,
            on_open,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let DocPanelProps {
            doc,
            loading,
            error,
            change,
        } = props;
        let chosen = window.use_keyed_state(child("way"), cx, |_, _| None::<PageWay>);
        let page = doc.path.as_deref().is_some_and(is_markdown_path);
        let marked = change.as_deref().and_then(mark_changes);
        let ways = ways_of(marked.as_ref().is_some_and(MarkedMarkdown::has_marks));
        let way = way_of(*chosen.read(cx), &ways);
        let diff = change
            .as_ref()
            .filter(|lines| lines.iter().any(DiffLine::is_change));
        let name = name_of(&doc);
        let readable = !loading && error.is_none() && !doc.body.trim().is_empty();
        let path = doc.path.clone().filter(|path| !path.is_empty());
        let path_name = path.clone().unwrap_or_default();

        let mut head = Vec::<AnyElement>::new();
        head.push(SidePanelTitle::new(child("title"), name.clone()).into_any_element());
        if let Some(path) = &path {
            head.push(
                el(&STYLES, "path")
                    .tag("span")
                    .text(path.clone())
                    .into_any_element(),
            );
        }
        let mut actions = Vec::<AnyElement>::new();
        if page && readable {
            let options = ways
                .iter()
                .map(|way| {
                    let tip = match way {
                        PageWay::Rendered => t.rendered_tip,
                        PageWay::Changes => t.changes_tip,
                        PageWay::Source => t.source_tip,
                    };
                    let label = match way {
                        PageWay::Rendered => t.rendered,
                        PageWay::Changes => t.changes,
                        PageWay::Source => t.source,
                    };
                    let mut option = SegmentedOption::new(way.value(), label);
                    option.tooltip = Some(OptionTip {
                        label: tip.into(),
                        kbd: Some(t.show_key.into()),
                    });
                    option
                })
                .collect();
            let chosen = chosen.clone();
            actions.push(
                Segmented::new(child("ways"), options, Some(way.value().into()))
                    .label(t.show)
                    .on_change(move |value, window, cx| {
                        if let Some(way) = PageWay::of(&value) {
                            chosen.update(cx, |chosen, _| *chosen = Some(way));
                            window.refresh();
                        }
                    })
                    .into_any_element(),
            );
        }
        if readable {
            actions.push(
                CopyButton::new(child("copy"), doc.body.clone())
                    .text(CopyText::default())
                    .into_any_element(),
            );
            actions.push(
                El::new()
                    .tag("span")
                    .attr("aria-live", "polite")
                    .into_any_element(),
            );
        }
        if let Some(on_open) = on_open {
            actions.push(
                ActionButton::new(child("open"), t.open)
                    .icon(IconName::External)
                    .on_click(move |_, window, cx| on_open(window, cx))
                    .into_any_element(),
            );
        }

        let shown: AnyElement = if loading {
            el(&STYLES, "reading")
                .attr("aria-busy", "true")
                .element(
                    Skeleton::new(child("sk-0"))
                        .width(Width::Share(0.54))
                        .height(14.),
                )
                .element(Skeleton::new(child("sk-1")).width(Width::Share(0.96)))
                .element(Skeleton::new(child("sk-2")).width(Width::Share(0.91)))
                .element(Skeleton::new(child("sk-3")).width(Width::Share(0.72)))
                .into_any_element()
        } else if let Some(error) = error {
            el(&STYLES, "problem")
                .element(Problem::new(child("problem"), error.to_string()).banner(true))
                .into_any_element()
        } else if readable && page && way == PageWay::Source && diff.is_some() {
            Diff::new(child("diff"), diff.cloned().unwrap_or_default())
                .label(path_name.clone())
                .path(path_name)
                .fold(4)
                .old_numbers(true)
                .into_any_element()
        } else if readable && page && way == PageWay::Source {
            let total = doc.body.split('\n').count() as u32;
            CodeLines::new(
                child("source"),
                path_name,
                CodeRead {
                    text: doc.body.clone(),
                    from: 1,
                    total,
                    cut: false,
                },
            )
            .into_any_element()
        } else if readable {
            let source = match &marked {
                Some(marked) => marked.source.clone(),
                None => doc.body.clone(),
            };
            let mut markdown = Markdown::new(child("page"), source).size(MarkdownSize::Panel);
            if let Some(marked) = marked.filter(|_| way == PageWay::Changes) {
                markdown = markdown.marks(marked.marks);
            }
            if let Some(file) = file {
                markdown = markdown.file(file);
            }
            markdown.into_any_element()
        } else {
            el(&STYLES, "said")
                .tag("p")
                .text(t.empty)
                .into_any_element()
        };

        let close = on_close.clone();
        let mut panel = SidePanel::new(id.clone(), name, move |window, cx| close(window, cx));
        for part in head {
            panel = panel.head(part);
        }
        // The key goes through the ways, back to the first after the last; not one typed into a field.
        if page {
            panel = panel.on_key_down(move |event, window, cx| {
                let pressed = &event.keystroke;
                if !pressed.key.eq_ignore_ascii_case(t.show_key)
                    || pressed.modifiers.modified()
                    || window.default_prevented()
                {
                    return;
                }
                window.prevent_default();
                let at = ways.iter().position(|one| *one == way).unwrap_or(0);
                let next = ways[(at + 1) % ways.len()];
                chosen.update(cx, |chosen, cx| {
                    *chosen = Some(next);
                    cx.notify();
                });
            });
        }
        panel
            .actions(actions)
            .child(SidePanelBody::new(child("body")).child(shown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(json: &str) -> DocRef {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_file_goes_by_its_name_and_a_document_by_its_title() {
        assert_eq!(
            name_of(&doc(r#"{ "path": "docs/api/refunds.md" }"#)),
            "refunds.md"
        );
        assert_eq!(name_of(&doc(r#"{ "title": "Review" }"#)), "Review");
    }

    #[test]
    fn a_page_without_a_change_is_the_page_or_its_source() {
        assert_eq!(ways_of(false), [PageWay::Rendered, PageWay::Source]);
        assert_eq!(way_of(None, &ways_of(false)), PageWay::Rendered);
        assert_eq!(
            way_of(Some(PageWay::Source), &ways_of(false)),
            PageWay::Source
        );
    }

    #[test]
    fn a_marked_page_opens_on_its_changes_until_another_way_is_chosen() {
        let ways = ways_of(true);
        assert_eq!(way_of(None, &ways), PageWay::Changes);
        assert_eq!(way_of(Some(PageWay::Rendered), &ways), PageWay::Rendered);
        assert_eq!(
            way_of(Some(PageWay::Changes), &ways_of(false)),
            PageWay::Rendered
        );
    }
}
