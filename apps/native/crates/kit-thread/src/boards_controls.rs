//! `thread/Canvas/BoardsControls`: a canvas of boards' controls (ADR-104), floating over its boards as a design
//! tool's do: at the top left, the page shown (or every page at once) and every board of it or one at a time, with a
//! step through them; at the top right, how near it is; along the bottom, what a press does (point at a part to say
//! what you think, move around, or use the boards as the pages they are). The canvas's own page draws them over its
//! boards, so they float there; every press shows at once.
//!
//! Drawn from `Canvas.module.css`. Not as the web's: `pointer-events: none` on the layer isn't drawn, and needs no
//! drawing, as an element that hears nothing takes no press from what is under it; the start's
//! `max-width: calc(100% - 136px)`, which leaves the zoom its room, is laid out as its share (`css/el.rs`); and the
//! stepped board's `title` attribute has no counterpart in GPUI.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{Module, el},
    foundations::IconName,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, Menu, MenuItem,
        MenuPick, MenuRadioGroup, MenuRadioItem, MenuSeparator, OptionTip, Placement, Segmented,
        SegmentedOption, Tipped as _,
    },
};
use althar_words::{types::BoardsControlsText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

use crate::canvas_chip::CanvasChip;

static STYLES: Module = Module::new("thread/Canvas/Canvas.module.css");

/// Every board of the page, or one at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BoardsView {
    #[default]
    Every,
    One,
}

impl BoardsView {
    pub fn value(self) -> &'static str {
        match self {
            BoardsView::Every => "every",
            BoardsView::One => "one",
        }
    }

    fn of(value: &str) -> BoardsView {
        match value {
            "one" => BoardsView::One,
            _ => BoardsView::Every,
        }
    }
}

/// What a press does: points at a part, moves around, or uses the boards as the pages they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BoardsTool {
    #[default]
    Point,
    Hand,
    Use,
}

impl BoardsTool {
    pub fn value(self) -> &'static str {
        match self {
            BoardsTool::Point => "point",
            BoardsTool::Hand => "hand",
            BoardsTool::Use => "use",
        }
    }
}

/// How near to go: a scale, to fit, or a step in or out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoardsZoom {
    To(f64),
    Fit,
    In,
    Out,
}

/// One of its boards, by its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BoardsControlsBoard {
    pub name: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BoardsControlsPage {
    pub name: SharedString,
    pub boards: Vec<BoardsControlsBoard>,
}

/// A board, by its page's place and its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BoardAt {
    pub page: usize,
    pub board: usize,
}

/// What a story's JSON gives the controls, beside their handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BoardsControlsProps {
    pub pages: Vec<BoardsControlsPage>,
    pub view: BoardsView,
    /// The page shown, by its place; -1 for every page at once.
    pub page: i32,
    /// The board one at a time shows.
    pub board: BoardAt,
    pub zoom: f64,
    pub tool: BoardsTool,
}

impl Default for BoardsControlsProps {
    fn default() -> BoardsControlsProps {
        BoardsControlsProps {
            pages: Vec::new(),
            view: BoardsView::Every,
            page: 0,
            board: BoardAt::default(),
            zoom: 1.,
            tool: BoardsTool::Point,
        }
    }
}

impl BoardsControlsProps {
    /// Every page's boards in order, each with where it is.
    fn all(&self) -> Vec<(BoardAt, &SharedString)> {
        self.pages
            .iter()
            .enumerate()
            .flat_map(|(page, one)| {
                one.boards
                    .iter()
                    .enumerate()
                    .map(move |(board, b)| (BoardAt { page, board }, &b.name))
            })
            .collect()
    }

    /// Where the board shown is among them all.
    fn at(&self) -> Option<usize> {
        self.all().iter().position(|(at, _)| *at == self.board)
    }

    /// What the pages' menu shows: every page, or the one shown by its name.
    fn page_name(&self, t: &BoardsControlsText) -> SharedString {
        match usize::try_from(self.page) {
            Err(_) if self.page == -1 => t.every_page.into(),
            Ok(page) => self
                .pages
                .get(page)
                .map(|page| page.name.clone())
                .unwrap_or_default(),
            Err(_) => SharedString::default(),
        }
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type On<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// Beside a conversation: what the canvas is, after the zoom.
struct Chip {
    title: SharedString,
    on_open: Then,
    on_close: Then,
    on_comment: Option<Then>,
}

/// The tools, with the key each is on.
const TOOLS: [(BoardsTool, IconName, &str); 3] = [
    (BoardsTool::Point, IconName::Point, "V"),
    (BoardsTool::Hand, IconName::Hand, "H"),
    (BoardsTool::Use, IconName::Use, "U"),
];

/// A canvas of boards' controls: `BoardsControls::new("controls", props).on_view(…)`.
#[derive(IntoElement)]
pub struct BoardsControls {
    id: ElementId,
    props: BoardsControlsProps,
    on_view: Option<On<BoardsView>>,
    on_page: Option<On<i32>>,
    on_step: Option<On<i8>>,
    on_zoom: Option<On<BoardsZoom>>,
    on_tool: Option<On<BoardsTool>>,
    chip: Option<Chip>,
    text: BoardsControlsText,
}

impl BoardsControls {
    pub fn new(id: impl Into<ElementId>, props: BoardsControlsProps) -> BoardsControls {
        BoardsControls {
            id: id.into(),
            props,
            on_view: None,
            on_page: None,
            on_step: None,
            on_zoom: None,
            on_tool: None,
            chip: None,
            text: words().kit.thread.boards_controls,
        }
    }

    pub fn on_view(
        mut self,
        on: impl Fn(BoardsView, &mut Window, &mut App) + 'static,
    ) -> BoardsControls {
        self.on_view = Some(Rc::new(on));
        self
    }

    /// The page to show, by its place; -1 for every page at once.
    pub fn on_page(mut self, on: impl Fn(i32, &mut Window, &mut App) + 'static) -> BoardsControls {
        self.on_page = Some(Rc::new(on));
        self
    }

    /// A step to the board before (-1) or after (1).
    pub fn on_step(mut self, on: impl Fn(i8, &mut Window, &mut App) + 'static) -> BoardsControls {
        self.on_step = Some(Rc::new(on));
        self
    }

    pub fn on_zoom(
        mut self,
        on: impl Fn(BoardsZoom, &mut Window, &mut App) + 'static,
    ) -> BoardsControls {
        self.on_zoom = Some(Rc::new(on));
        self
    }

    pub fn on_tool(
        mut self,
        on: impl Fn(BoardsTool, &mut Window, &mut App) + 'static,
    ) -> BoardsControls {
        self.on_tool = Some(Rc::new(on));
        self
    }

    /// Beside a conversation: what it is, after the zoom; its name opens the artifact itself.
    pub fn chip(
        mut self,
        title: impl Into<SharedString>,
        on_open: impl Fn(&mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> BoardsControls {
        self.chip = Some(Chip {
            title: title.into(),
            on_open: Rc::new(on_open),
            on_close: Rc::new(on_close),
            on_comment: None,
        });
        self
    }

    /// The chip's comment on the whole canvas; given after [`BoardsControls::chip`].
    pub fn on_chip_comment(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> BoardsControls {
        if let Some(chip) = &mut self.chip {
            chip.on_comment = Some(Rc::new(on));
        }
        self
    }
}

impl RenderOnce for BoardsControls {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let BoardsControls {
            id,
            props,
            on_view,
            on_page,
            on_step,
            on_zoom,
            on_tool,
            chip,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let all = props.all();
        let at = props.at();
        let page_name = props.page_name(&t);

        // The page shown and every board of it or one at a time, with a step through them.
        let mut start = el(&STYLES, "float floatStart");
        if props.pages.len() > 1 {
            let mut pages = MenuRadioGroup::new(t.pages, props.page.to_string())
                .child(MenuRadioItem::new("-1", t.every_page).hint(all.len().to_string()))
                .child(MenuSeparator::new());
            for (place, page) in props.pages.iter().enumerate() {
                pages = pages.child(
                    MenuRadioItem::new(place.to_string(), page.name.clone())
                        .hint(page.boards.len().to_string()),
                );
            }
            if let Some(on) = on_page.clone() {
                pages = pages.on_change(move |value, window, cx| {
                    if let Ok(page) = value.parse::<i32>() {
                        on(page, window, cx)
                    }
                });
            }
            start = start.element(
                Menu::new(
                    child("pages"),
                    Button::new(child("pages-button"), page_name.clone())
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .trailing_icon(IconName::ChevronD)
                        .class(&STYLES, "pageMenu")
                        .aria_label(t.named(t.pages, &page_name))
                        .content(el(&STYLES, "pageWord").tag("span").text(page_name.clone())),
                    t.pages,
                )
                .child(pages),
            );
        }
        let option = |view: BoardsView, label: &'static str, icon: IconName| SegmentedOption {
            icon: Some(icon),
            tooltip: Some(OptionTip {
                label: label.into(),
                kbd: None,
            }),
            ..SegmentedOption::new(view.value(), label)
        };
        let mut views = Segmented::new(
            child("view"),
            vec![
                option(BoardsView::Every, t.every, IconName::Boards),
                option(BoardsView::One, t.one, IconName::Board),
            ],
            Some(props.view.value().into()),
        )
        .label(t.boards);
        if let Some(on) = on_view {
            views =
                views.on_change(move |value, window, cx| on(BoardsView::of(&value), window, cx));
        }
        start = start.element(views);
        if let (BoardsView::One, Some(at)) = (props.view, at) {
            let step = |by: i8| {
                let on = on_step.clone();
                move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                    if let Some(on) = &on {
                        on(by, window, cx)
                    }
                }
            };
            let mut stepper = el(&STYLES, "stepper")
                .tag("span")
                .element(
                    IconButton::new(child("before"), IconName::ChevronL, t.before)
                        .kbd("←")
                        .tooltip(Some(Placement::Below))
                        .size(IconButtonSize::Small)
                        .disabled(at == 0)
                        .on_click(step(-1))
                        .tipped(child("before-tip"), window, cx),
                )
                .child(
                    el(&STYLES, "stepName")
                        .tag("span")
                        .attr("title", all[at].1.clone())
                        .text(all[at].1.clone()),
                );
            if all.len() > 1 {
                stepper = stepper.child(
                    el(&STYLES, "stepCount")
                        .tag("span")
                        .text(t.of((at + 1) as f64, all.len() as f64)),
                );
            }
            start = start.child(
                stepper.element(
                    IconButton::new(child("after"), IconName::Chevron, t.after)
                        .kbd("→")
                        .tooltip(Some(Placement::Below))
                        .size(IconButtonSize::Small)
                        .disabled(at + 1 >= all.len())
                        .on_click(step(1))
                        .tipped(child("after-tip"), window, cx),
                ),
            );
        }

        // How near it is, and beside a conversation what it is.
        let zoom_to = |zoom: BoardsZoom| {
            let on = on_zoom.clone();
            move |_: MenuPick, window: &mut Window, cx: &mut App| {
                if let Some(on) = &on {
                    on(zoom, window, cx)
                }
            }
        };
        let percent: SharedString = t.percent(props.zoom).into();
        let mut end = el(&STYLES, "float floatEnd").element(
            Menu::new(
                child("zoom"),
                Button::new(child("zoom-button"), percent.clone())
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .trailing_icon(IconName::ChevronD)
                    .class(&STYLES, "zoom")
                    .aria_label(t.named(t.zoom, &percent)),
                t.zoom,
            )
            .align(Align::End)
            .child(
                MenuItem::new(t.zoom_in)
                    .kbd("+")
                    .on_select(zoom_to(BoardsZoom::In)),
            )
            .child(
                MenuItem::new(t.zoom_out)
                    .kbd("−")
                    .on_select(zoom_to(BoardsZoom::Out)),
            )
            .child(MenuSeparator::new())
            .child(
                MenuItem::new(match props.view {
                    BoardsView::One => t.fit_one,
                    BoardsView::Every => t.fit,
                })
                .kbd("⇧1")
                .on_select(zoom_to(BoardsZoom::Fit)),
            )
            .child(MenuItem::new(t.percent(0.5)).on_select(zoom_to(BoardsZoom::To(0.5))))
            .child(
                MenuItem::new(t.percent(1.))
                    .kbd("⇧0")
                    .on_select(zoom_to(BoardsZoom::To(1.))),
            )
            .child(MenuItem::new(t.percent(2.)).on_select(zoom_to(BoardsZoom::To(2.)))),
        );
        if let Some(chip) = chip {
            let (open, close) = (chip.on_open, chip.on_close);
            let mut made = CanvasChip::new(child("chip"), chip.title, move |window, cx| {
                close(window, cx)
            })
            .on_open(move |window, cx| open(window, cx))
            .bare(true);
            if let Some(comment) = chip.on_comment {
                made = made.comment(false, move |window, cx| comment(window, cx));
            }
            end = end.element(made);
        }

        // What a press does.
        let mut tools = el(&STYLES, "float floatTools")
            .on(div()
                .id(child("tools"))
                .role(Role::Toolbar)
                .aria_label(t.tools))
            .observed();
        for (tool, icon, kbd) in TOOLS {
            let label = match tool {
                BoardsTool::Point => t.point,
                BoardsTool::Hand => t.hand,
                BoardsTool::Use => t.r#use,
            };
            let on = on_tool.clone();
            tools = tools.element(
                IconButton::new(child(tool.value()), icon, label)
                    .kbd(kbd)
                    .size(IconButtonSize::Small)
                    .pressed(props.tool == tool)
                    .on_click(move |_, window, cx| {
                        if let Some(on) = &on {
                            on(tool, window, cx)
                        }
                    })
                    .tipped(child(&format!("{}-tip", tool.value())), window, cx),
            );
        }

        el(&STYLES, "boardsControls")
            .id(id)
            .child(start)
            .child(end)
            .child(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(more: &str) -> BoardsControlsProps {
        serde_json::from_str(&format!(
            r#"{{ "pages": [
                    {{ "name": "Directions", "boards": [{{ "name": "A present first" }}, {{ "name": "The card leads" }},
                                                         {{ "name": "Pick the class" }}, {{ "name": "Phone" }}] }},
                    {{ "name": "Receipt", "boards": [{{ "name": "Desktop" }}, {{ "name": "Email" }}] }}
                  ]{more} }}"#
        ))
        .unwrap()
    }

    #[test]
    fn every_pages_boards_are_stepped_through_in_order() {
        let read = props(r#", "board": { "page": 1, "board": 0 }"#);
        let all = read.all();
        assert_eq!(all.len(), 6);
        assert_eq!(all[4], (BoardAt { page: 1, board: 0 }, &"Desktop".into()));
        assert_eq!(read.at(), Some(4));
    }

    #[test]
    fn a_board_that_is_not_there_is_none_of_them() {
        assert_eq!(props(r#", "board": { "page": 2, "board": 0 }"#).at(), None);
    }

    #[test]
    fn the_pages_menu_shows_the_page_by_its_name_or_every_page() {
        let t = words().kit.thread.boards_controls;
        assert_eq!(props(r#", "page": 1"#).page_name(&t), "Receipt");
        assert_eq!(props(r#", "page": -1"#).page_name(&t), t.every_page);
        assert_eq!(props(r#", "page": 7"#).page_name(&t), "");
    }

    #[test]
    fn its_props_read_from_a_storys_json() {
        let read = props(r#", "view": "one", "page": 0, "zoom": 0.62, "tool": "hand""#);
        assert_eq!(read.view, BoardsView::One);
        assert_eq!(read.tool, BoardsTool::Hand);
        assert_eq!(read.zoom, 0.62);
        assert_eq!(BoardsView::of(read.view.value()), BoardsView::One);
    }
}
