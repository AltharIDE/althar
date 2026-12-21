//! `thread/Canvas/BoardDownload`: one board of a canvas of boards, downloaded on its own (ADR-104): a small button at
//! the end of the board's name, over the board and never on it, so pointing at the board and moving around go on as
//! they did. It shows on the board under the pointer. Its menu chooses the format, which it keeps for the next board,
//! and each size downloads at once, at exactly the pixels it says: the board's own, or twice or three times them. A
//! PDF and an SVG are the board's own size. The press opens where to save it at once; drawing goes on after, the
//! button busy meanwhile. A download that failed says why, with Try again.
//!
//! Drawn from `Canvas.module.css`. Where it goes in the controls' layer (the web's `style`) is set through `Styled`.
//! Not as the web's: the button that opens its menu or says what failed has no tooltip of its own, as no trigger of
//! the kit's menus has yet; its name says the same.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    foundations::IconName,
    primitives::{
        Align, Button, ButtonSize, IconButton, IconButtonSize, IconButtonTone, Menu, MenuGroup,
        MenuItem, MenuPick, MenuSegment, MenuSegments, MenuSeparator, Placement, Popover,
        Tipped as _,
    },
};
use althar_words::{types::BoardDownloadText, words};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, StyleRefinement,
    Styled, Window,
};
use serde::Deserialize;

static STYLES: Module = Module::new("thread/Canvas/Canvas.module.css");

/// What a board is downloaded as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BoardDownloadFormat {
    #[default]
    Png,
    Jpg,
    Pdf,
    Svg,
}

impl BoardDownloadFormat {
    pub fn value(self) -> &'static str {
        match self {
            BoardDownloadFormat::Png => "png",
            BoardDownloadFormat::Jpg => "jpg",
            BoardDownloadFormat::Pdf => "pdf",
            BoardDownloadFormat::Svg => "svg",
        }
    }

    fn of(value: &str) -> Option<BoardDownloadFormat> {
        Some(match value {
            "png" => BoardDownloadFormat::Png,
            "jpg" => BoardDownloadFormat::Jpg,
            "pdf" => BoardDownloadFormat::Pdf,
            "svg" => BoardDownloadFormat::Svg,
            _ => return None,
        })
    }

    /// A PDF and an SVG are the board's own size: they have no sizes to choose among.
    fn whole(self) -> bool {
        matches!(self, BoardDownloadFormat::Pdf | BoardDownloadFormat::Svg)
    }

    fn name(self, t: &BoardDownloadText) -> &'static str {
        match self {
            BoardDownloadFormat::Png => t.formats.png,
            BoardDownloadFormat::Jpg => t.formats.jpg,
            BoardDownloadFormat::Pdf => t.formats.pdf,
            BoardDownloadFormat::Svg => t.formats.svg,
        }
    }
}

/// A size a PNG or a JPG draws at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct BoardDownloadSize {
    pub scale: f64,
    pub width: f64,
    pub height: f64,
    /// Too large to draw at.
    pub disabled: bool,
}

/// What a story's JSON gives a download, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoardDownloadProps {
    /// The board's name, which the button is named by.
    pub board: SharedString,
    pub formats: Vec<BoardDownloadFormat>,
    /// The format chosen, kept from board to board.
    pub format: BoardDownloadFormat,
    /// The sizes a PNG or a JPG draws at, its own first.
    pub sizes: Vec<BoardDownloadSize>,
    /// The board's own size, which a PDF and an SVG are.
    pub width: f64,
    pub height: f64,
    /// Drawing it, after its place to save was chosen.
    pub busy: bool,
    /// Why the last download failed, with Try again.
    pub failed: Option<SharedString>,
    pub open: Option<bool>,
}

impl BoardDownloadProps {
    /// The format its menu shows: the one chosen where it is on offer, else the first there is.
    fn chosen(&self) -> BoardDownloadFormat {
        if self.formats.contains(&self.format) {
            self.format
        } else {
            self.formats.first().copied().unwrap_or_default()
        }
    }
}

/// What a size is called: its scale, and for the board's own that it is.
fn size_words(scale: f64, t: &BoardDownloadText) -> String {
    if scale == 1. {
        format!("{} · {}", t.scale(1.), t.own)
    } else {
        t.scale(scale)
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnFormat = Rc<dyn Fn(BoardDownloadFormat, &mut Window, &mut App)>;
type OnDownload = Rc<dyn Fn(BoardDownloadFormat, f64, &mut Window, &mut App)>;
type OnOpen = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// One board's download: `BoardDownload::new("download", props).on_download(…)`.
#[derive(IntoElement)]
pub struct BoardDownload {
    id: ElementId,
    props: BoardDownloadProps,
    on_format: Option<OnFormat>,
    on_download: Option<OnDownload>,
    on_retry: Option<Then>,
    on_dismiss: Option<Then>,
    on_open_change: Option<OnOpen>,
    text: BoardDownloadText,
    style: StyleRefinement,
}

impl BoardDownload {
    pub fn new(id: impl Into<ElementId>, props: BoardDownloadProps) -> BoardDownload {
        BoardDownload {
            id: id.into(),
            props,
            on_format: None,
            on_download: None,
            on_retry: None,
            on_dismiss: None,
            on_open_change: None,
            text: words().kit.thread.board_download,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_format(
        mut self,
        on: impl Fn(BoardDownloadFormat, &mut Window, &mut App) + 'static,
    ) -> BoardDownload {
        self.on_format = Some(Rc::new(on));
        self
    }

    /// Downloads it as a format, at a scale of its own size.
    pub fn on_download(
        mut self,
        on: impl Fn(BoardDownloadFormat, f64, &mut Window, &mut App) + 'static,
    ) -> BoardDownload {
        self.on_download = Some(Rc::new(on));
        self
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> BoardDownload {
        self.on_retry = Some(Rc::new(on));
        self
    }

    /// What failed was read and put away.
    pub fn on_dismiss(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> BoardDownload {
        self.on_dismiss = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> BoardDownload {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl Styled for BoardDownload {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for BoardDownload {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let BoardDownload {
            id,
            props,
            on_format,
            on_download,
            on_retry,
            on_dismiss,
            on_open_change,
            text: t,
            style,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let label: SharedString = t.label(&props.board).into();
        let chosen = props.chosen();
        let button = |icon: IconName, label: SharedString| {
            IconButton::new(child("button"), icon, label)
                .size(IconButtonSize::Small)
                .tooltip(Some(Placement::Below))
                .tooltip_align(Align::End)
        };
        let root = el(&STYLES, "boardDownload").id(id.clone()).refine(&style);

        if props.busy {
            return root.element(button(IconName::Download, t.busy.into()).busy(true).tipped(
                child("tip"),
                window,
                cx,
            ));
        }
        if let Some(failed) = props.failed.clone() {
            let mut again = Button::new(child("again"), t.again).size(ButtonSize::Small);
            if let Some(retry) = on_retry {
                again = again.on_click(move |_, window, cx| retry(window, cx));
            }
            return root.element(
                Popover::new(
                    child("failed"),
                    button(IconName::Problem, t.failed.into()).tone(IconButtonTone::Danger),
                    t.failed,
                )
                .default_open(true)
                .align(Align::End)
                .on_open_change(move |now, window, cx| {
                    if let (false, Some(dismiss)) = (now, &on_dismiss) {
                        dismiss(window, cx)
                    }
                })
                .child(
                    el(&STYLES, "boardDownloadFailed")
                        .child(El::new().tag("p").text(failed))
                        .element(again),
                ),
            );
        }

        let download = |scale: f64| {
            let on = on_download.clone();
            move |_: MenuPick, window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(chosen, scale, window, cx)
                }
            }
        };
        let mut menu = Menu::new(
            child("menu"),
            button(IconName::Download, label.clone()),
            label,
        )
        .align(Align::End)
        .width(232.);
        if let Some(open) = props.open {
            menu = menu.open(open);
        }
        if let Some(on) = on_open_change {
            menu = menu.on_open_change(move |open, window, cx| on(open, window, cx));
        }
        if props.formats.len() > 1 {
            let mut formats = MenuSegments::new(
                t.format,
                chosen.value(),
                props
                    .formats
                    .iter()
                    .map(|one| MenuSegment {
                        value: one.value().into(),
                        label: one.name(&t).into(),
                        description: None,
                    })
                    .collect(),
            );
            if let Some(on) = on_format {
                formats = formats.on_change(move |value, window, cx| {
                    if let Some(format) = BoardDownloadFormat::of(&value) {
                        on(format, window, cx)
                    }
                });
            }
            menu = menu.child(formats).child(MenuSeparator::new());
        }
        if chosen.whole() {
            menu = menu.child(
                MenuItem::new(match chosen {
                    BoardDownloadFormat::Svg => t.whole.svg,
                    _ => t.whole.pdf,
                })
                .hint(t.pixels(props.width, props.height))
                .on_select(download(1.)),
            );
        } else {
            let mut sizes = MenuGroup::new(t.size);
            for size in &props.sizes {
                sizes = sizes.child(
                    MenuItem::new(size_words(size.scale, &t))
                        .hint(t.pixels(size.width, size.height))
                        .disabled(size.disabled)
                        .on_select(download(size.scale)),
                );
            }
            menu = menu.child(sizes);
        }
        root.element(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(json: &str) -> BoardDownloadProps {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_format_shown_is_the_one_chosen_where_it_is_on_offer() {
        assert_eq!(
            props(r#"{ "formats": ["png", "jpg", "pdf"], "format": "jpg" }"#).chosen(),
            BoardDownloadFormat::Jpg
        );
    }

    #[test]
    fn a_format_not_on_offer_gives_way_to_the_first_that_is() {
        assert_eq!(
            props(r#"{ "formats": ["pdf", "svg"], "format": "png" }"#).chosen(),
            BoardDownloadFormat::Pdf
        );
        assert_eq!(
            props(r#"{ "formats": [], "format": "svg" }"#).chosen(),
            BoardDownloadFormat::Png
        );
    }

    #[test]
    fn a_pdf_and_an_svg_are_the_boards_own_size() {
        assert!(BoardDownloadFormat::Pdf.whole() && BoardDownloadFormat::Svg.whole());
        assert!(!BoardDownloadFormat::Png.whole() && !BoardDownloadFormat::Jpg.whole());
    }

    #[test]
    fn the_boards_own_size_says_that_it_is() {
        let t = words().kit.thread.board_download;
        assert_eq!(size_words(1., &t), format!("{} · {}", t.scale(1.), t.own));
        assert_eq!(size_words(2., &t), t.scale(2.));
    }

    #[test]
    fn a_format_reads_back_from_its_value() {
        for format in [
            BoardDownloadFormat::Png,
            BoardDownloadFormat::Jpg,
            BoardDownloadFormat::Pdf,
            BoardDownloadFormat::Svg,
        ] {
            assert_eq!(BoardDownloadFormat::of(format.value()), Some(format));
        }
        assert_eq!(BoardDownloadFormat::of("gif"), None);
    }

    #[test]
    fn its_props_read_from_a_storys_json() {
        let read = props(
            r#"{ "board": "A present first", "formats": ["png", "pdf"], "format": "png", "width": 1280,
                 "height": 800, "failed": null,
                 "sizes": [{ "scale": 1, "width": 1280, "height": 800 },
                           { "scale": 3, "width": 3840, "height": 2400, "disabled": true }] }"#,
        );
        assert_eq!(read.sizes.len(), 2);
        assert!(read.sizes[1].disabled && !read.sizes[0].disabled);
        assert_eq!(read.failed, None);
    }
}
