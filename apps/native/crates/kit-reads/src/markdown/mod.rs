//! `thread/Markdown`: markdown as agents write it, drawn as the kit draws a message: its blocks, code, tables,
//! diagrams, pictures and links, at an even pace while it streams.
//!
//! Its API is the web's props (`MarkdownProps`), and stays as it is: the parts that draw markdown (`Checked`,
//! `FindingNote`, `CodeView`, and other areas' through this crate) make it with [`Markdown::new`] and its builder
//! methods.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

mod anchors;
mod changes;
mod diagram;
mod draw;
mod draw_html;
mod fresh;
#[cfg(test)]
mod growing;
mod html;
#[cfg(test)]
mod html_tests;
mod lexed;
mod long;
mod rows;
mod streaming;

use anchors::Anchors;
pub use changes::{MarkedMarkdown, is_relative, mark_changes, new_text_of, resolve_path};
pub use diagram::{
    DiagramColours, DiagramResult, DiagramWords, Diagrams, DrawDiagram, DrawnDiagram,
};
use draw::LinkHost;
pub use draw::{blocks_of, code_names_in, safe_href, words_of};
use fresh::Freshness;
use lexed::Lexed;
use long::{Long, Part, is_long};

use althar_kit::{
    ActiveTheme as _, Appearance,
    css::{El, Module, el},
    primitives::HeadingLevel,
};
use gpui_kit::prelude::FluentBuilder as _;

static STYLES: Module = Module::new("thread/Markdown/Markdown.module.css");
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window,
    canvas, div,
};
use serde::Deserialize;

/// How big it is drawn: in the thread, or in the side panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarkdownSize {
    #[default]
    Thread,
    Panel,
}

/// What a rendered file marks of its change, by top-level block (as Markdown's `from` and `to` count them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownMarks {
    /// Blocks with a line the change added.
    pub added: BTreeSet<usize>,
    /// What the change took out, as markdown, drawn before the block at that index; the index past the last is the
    /// end.
    pub removed: BTreeMap<usize, Vec<SharedString>>,
}

/// An image a markdown file names, by its path from the top of its repository.
#[derive(Clone, Debug, PartialEq)]
pub struct FileImage {
    pub path: SharedString,
    pub alt: SharedString,
    pub title: Option<SharedString>,
    pub width: Option<SharedString>,
}

/// An image a markdown file's words carry whole, as a `data:` address.
#[derive(Clone, Debug, PartialEq)]
pub struct CarriedImage {
    pub url: SharedString,
    pub alt: SharedString,
}

/// Draws an image a markdown file names or carries.
pub type DrawImage<Image> = Rc<dyn Fn(&Image, &mut Window, &mut App) -> AnyElement>;

/// Opens a file a markdown file links to, by its path from the top of its repository.
pub type OpenPath = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// Where a file's markdown is, so what it names beside it can be found: the host draws its images and opens its
/// links.
#[derive(Clone, Default)]
pub struct MarkdownFile {
    /// The file's folder, from the top of its repository: empty at the top.
    pub folder: SharedString,
    /// Draws an image the file names; without it, an image's words stand in.
    pub image: Option<DrawImage<FileImage>>,
    /// Draws an image its words carry whole; without it, the image's words stand in.
    pub carried: Option<DrawImage<CarriedImage>>,
    /// Opens a file the file links to, by its path from the top of its repository; without it, such a link is only
    /// its words.
    pub open: Option<OpenPath>,
}

/// What a story or a caller gives a markdown, as the web's props (`MarkdownProps`), but for its file and its words.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MarkdownProps {
    /// The markdown.
    pub source: SharedString,
    /// Only these top-level blocks, counted from 0 without blank space: a preview, or the rest after one.
    pub from: Option<usize>,
    pub to: Option<usize>,
    pub size: MarkdownSize,
    /// The rank a `#` heading takes in the page's outline (1 to 6); `##` is one below.
    pub heading_level: Option<u8>,
    /// Still being written: shown at an even pace as it grows, and whole at once when it stops being.
    pub streaming: bool,
}

/// Markdown as agents write it.
#[derive(IntoElement)]
pub struct Markdown {
    id: ElementId,
    props: MarkdownProps,
    file: Option<Rc<MarkdownFile>>,
    marks: Option<Rc<MarkdownMarks>>,
    class: Option<(&'static Module, &'static str)>,
    style: StyleRefinement,
}

impl Markdown {
    /// The markdown `source`, drawn as a message is; `id` keeps what it holds (its pace, a diagram drawn, a code
    /// block folded) across frames.
    pub fn new(id: impl Into<ElementId>, source: impl Into<SharedString>) -> Markdown {
        Markdown::from_props(
            id,
            MarkdownProps {
                source: source.into(),
                ..MarkdownProps::default()
            },
        )
    }

    pub fn from_props(id: impl Into<ElementId>, props: MarkdownProps) -> Markdown {
        Markdown {
            id: id.into(),
            props,
            file: None,
            marks: None,
            class: None,
            style: StyleRefinement::default(),
        }
    }

    /// `className`: a class of what holds it, whose CSS reads the text's own blocks (`.words > *`). What it sets of the
    /// type is what the words inherit.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> Markdown {
        self.class = Some((module, class));
        self
    }

    /// Only the top-level blocks from `from` up to `to`.
    pub fn range(mut self, from: Option<usize>, to: Option<usize>) -> Markdown {
        self.props.from = from;
        self.props.to = to;
        self
    }

    pub fn size(mut self, size: MarkdownSize) -> Markdown {
        self.props.size = size;
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> Markdown {
        self.props.heading_level = Some(level as u8);
        self
    }

    pub fn streaming(mut self, streaming: bool) -> Markdown {
        self.props.streaming = streaming;
        self
    }

    pub fn file(mut self, file: impl Into<Rc<MarkdownFile>>) -> Markdown {
        self.file = Some(file.into());
        self
    }

    pub fn marks(mut self, marks: impl Into<Rc<MarkdownMarks>>) -> Markdown {
        self.marks = Some(marks.into());
        self
    }
}

impl Styled for Markdown {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Markdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl Markdown {
    /// Its root as an element of what holds it, whose margins meet those of the blocks inside, as `.md`'s do.
    pub fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        // What isn't drawn yet as the web draws it (draw.rs): a file's HTML and the pictures its words carry.
        let mut props = self.props;
        // Still being written, it shows at an even pace, without what would change its mind as it grows.
        let paced = althar_kit::motion::pace::paced_text(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "pace".into()),
            &props.source,
            props.streaming,
            window,
            cx,
        );
        if props.streaming {
            props.source = streaming::streamable(&paced).into();
        }
        // Its newest words come in dim and brighten.
        let fading = if cx.reduce_motion() {
            Vec::new()
        } else {
            let id = ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "fresh".into());
            let kept = window.use_keyed_state(id, cx, |_, _| RefCell::new(Freshness::default()));
            let now = cx.background_executor().now();
            let mut fresh = kept.read(cx).borrow_mut();
            fresh.see(
                fresh::same_until(&props.source, &paced),
                now,
                props.streaming,
            );
            fresh.fading(now)
        };
        if !fading.is_empty() {
            window.request_animation_frame();
        }
        let props = &props;
        let text = althar_words::words().kit.thread.markdown;
        // Read on from what settled of it, where it is a text that grew.
        let child = |what: &'static str| {
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), what.into())
        };
        let lexed = window.use_keyed_state(child("lexed"), cx, |_, _| {
            Rc::new(RefCell::new(Lexed::default()))
        });
        let lexed = lexed.read(cx).clone();
        lexed.borrow_mut().read(&props.source);
        let lexed = lexed.borrow();
        let blocks = lexed.blocks();
        let to = props.to.unwrap_or(blocks.len()).min(blocks.len());
        let from = props.from.unwrap_or(0).min(to);
        // Where the thread's host finds code, the names in the text that name it are the files they name.
        let code = crate::shell::thread_shell().code.clone();
        let found = code.as_ref().and_then(|code| {
            let names = match from == 0 && to == blocks.len() {
                true => lexed.names(),
                false => draw::code_names_in(&blocks[from..to]),
            };
            (!names.is_empty())
                .then(|| (code.found)(&names, window, cx))
                .flatten()
        });
        // Where its headings are, for a link in it to one: a file's alone, as only there is such a link one.
        let anchors = self.file.as_ref().map(|_| {
            let anchors = window.use_keyed_state(child("anchors"), cx, |_, _| Anchors::default());
            let anchors = anchors.read(cx).clone();
            anchors.clear();
            anchors
        });
        let mut drawing = draw::Drawing {
            found,
            code,
            link: LinkHost::of(&crate::shell::thread_shell()),
            in_link: false,
            id: &self.id,
            source: &props.source,
            file: self.file.clone(),
            base: props.heading_level.unwrap_or(3),
            text: &text,
            made: 0,
            nested: false,
            fading,
            dark: cx.theme().appearance == Appearance::Dark,
            held: None,
            tags: 0,
            anchors,
        };
        let mut root = el(&STYLES, "md")
            .attr("data-thread-preview", "")
            .when(props.size == MarkdownSize::Panel, |root| {
                root.maybe_class(&STYLES, "panel")
            })
            .when(self.file.is_some(), |root| root.class(&STYLES, "file"))
            .when(props.streaming, |root| root.attr("aria-busy", "true"))
            .refine(&self.style);
        if let Some((module, class)) = self.class {
            root = root.class(module, class);
        }
        match &self.marks {
            None if !is_long(to - from, props.streaming) => {
                for (at, block) in blocks[from..to].iter().enumerate() {
                    drawing.made = at << 16;
                    root = drawing.block_in(root, block);
                }
                root
            }
            None => {
                let long = window.use_keyed_state(child("long"), cx, |_, _| {
                    Rc::new(RefCell::new(Long::default()))
                });
                let long = long.read(cx).clone();
                let shown = &blocks[from..to];
                let (parts, unmeasured) = long.borrow_mut().parts(shown.len(), |at| {
                    let bytes =
                        (shown[at].position()).map_or(0, |it| it.end.offset - it.start.offset);
                    (bytes / 95 + 1) as f32 * 13. * 1.6
                });
                if unmeasured {
                    window.request_animation_frame();
                }
                for part in parts {
                    root = match part {
                        Part::Block(at) => {
                            drawing.made = at << 16;
                            drawing.block_in(root, &shown[at])
                        }
                        Part::Held { gap, height, .. } => root.child(
                            El::new()
                                .style("margin-top", format!("{gap}px"))
                                .style("height", format!("{height}px")),
                        ),
                    };
                }
                let handle = long.borrow().handle.clone();
                root.on(div().id(child("long-text")).track_scroll(&handle))
                    // Beside its blocks, out of the tree selectors read (`.md > :last-child`).
                    .finish(move |host| {
                        host.relative()
                            .child(
                                canvas(
                                    move |bounds, window, _| {
                                        let view = window.content_mask().bounds;
                                        let from =
                                            |edge: gpui_kit::Pixels| f32::from(edge - bounds.top());
                                        let (top, bottom) = (from(view.top()), from(view.bottom()));
                                        if long.borrow_mut().saw(top, bottom) {
                                            window.request_animation_frame();
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                            .into_any_element()
                    })
            }
            Some(marks) => drawing.marked(root, blocks, from..to, marks),
        }
    }
}
