//! `thread/Markdown`: markdown as agents write it, drawn as the kit draws a message: its blocks, code, tables,
//! diagrams, pictures and links, at an even pace while it streams.
//!
//! Its API is the web's props (`MarkdownProps`), and stays as it is: the parts that draw markdown (`Checked`,
//! `FindingNote`, `CodeView`, and other areas' through this crate) make it with [`Markdown::new`] and its builder
//! methods.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use althar_kit::primitives::HeadingLevel;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, Refineable, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, div,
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
            style: StyleRefinement::default(),
        }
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // Being written: each block as its plain words, until the blocks are drawn.
        let _ = (&self.id, &self.file, &self.marks);
        let mut root = div().flex().flex_col();
        root.style().refine(&self.style);
        root.children(
            self.props
                .source
                .split("\n\n")
                .filter(|block| !block.trim().is_empty())
                .map(|block| div().child(SharedString::from(block.trim().to_owned()))),
        )
    }
}
