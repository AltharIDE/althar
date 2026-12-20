//! A module opened out ([`ControlDetail`]) with the sheets it holds ([`ControlSheet`]), and the panel's foot
//! ([`ControlFoot`], [`ControlFootStart`]) with a setting at its smallest in it ([`ControlLink`]).

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme,
    control::{FOCUS_OFFSET, eased, eased_number_over, focus_handle, focus_ring, shadows},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    motion::{Transform, moved, now},
    observe::Observe,
    primitives::{
        ClickHandler, Heading, HeadingLevel, IconButton, IconButtonSize, Pressable, Tipped,
    },
    text::{Tracking, Typed},
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, HighlightStyle, IntoElement, ParentElement,
    Refineable, RenderOnce, SharedString, StyleRefinement, Styled, StyledText, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use super::{ControlDetailText, ControlLinkText, focus_lost, remembered};

/// The kit's words for a module opened out (`controlDetailText`).
pub fn control_detail_text() -> &'static ControlDetailText {
    &words().kit.setup.control_detail
}

/// The kit's words for a link in the foot (`controlLinkText`).
pub fn control_link_text() -> &'static ControlLinkText {
    &words().kit.setup.control_link
}

/// A detail's words, each in place of the kit's where given.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DetailText {
    /// The way back's name: Back to all settings.
    pub back: Option<SharedString>,
}

/// What a story's JSON gives a module opened out, beside its slots, what it holds and its way back.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlDetailProps {
    pub title: SharedString,
    /// A word at the head's end, where it is only words: 3 agents · 6 accounts.
    pub aside: Option<SharedString>,
    pub heading_level: u8,
    pub text: DetailText,
}

impl Default for ControlDetailProps {
    fn default() -> ControlDetailProps {
        ControlDetailProps {
            title: SharedString::default(),
            aside: None,
            heading_level: 2,
            text: DetailText::default(),
        }
    }
}

/// A heading's rank from its number, as `headingLevel` gives it.
pub(crate) fn level_of(rank: u8) -> HeadingLevel {
    match rank {
        1 => HeadingLevel::H1,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        6 => HeadingLevel::H6,
        _ => HeadingLevel::H2,
    }
}

type OnBack = Rc<dyn Fn(&mut Window, &mut App)>;

/// A module opened out in the panel, with a way back to all of them. Opened out from a module, which went with the
/// focus, it lands on its title, so a screen reader says where it is.
#[derive(IntoElement)]
pub struct ControlDetail {
    id: ElementId,
    props: ControlDetailProps,
    aside: Option<AnyElement>,
    beside: Option<AnyElement>,
    on_back: Option<OnBack>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ControlDetail {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> ControlDetail {
        ControlDetail::from_props(
            id,
            ControlDetailProps {
                title: title.into(),
                ..ControlDetailProps::default()
            },
        )
    }

    pub fn from_props(id: impl Into<ElementId>, props: ControlDetailProps) -> ControlDetail {
        ControlDetail {
            id: id.into(),
            props,
            aside: None,
            beside: None,
            on_back: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// A word at the head's end: 3 agents · 6 accounts.
    pub fn aside(mut self, aside: impl Into<SharedString>) -> ControlDetail {
        self.props.aside = Some(aside.into());
        self
    }

    /// Something at the head's end other than words: a switch for the whole of it.
    pub fn aside_element(mut self, aside: impl IntoElement) -> ControlDetail {
        self.aside = Some(aside.into_any_element());
        self
    }

    /// Beside the title, in the head: tabs for what it holds, one at a time.
    pub fn beside(mut self, beside: impl IntoElement) -> ControlDetail {
        self.beside = Some(beside.into_any_element());
        self
    }

    pub fn heading_level(mut self, level: HeadingLevel) -> ControlDetail {
        self.props.heading_level = u8::try_from(level.rank()).unwrap_or(2);
        self
    }

    pub fn text(mut self, text: DetailText) -> ControlDetail {
        self.props.text = text;
        self
    }

    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ControlDetail {
        self.on_back = Some(Rc::new(on));
        self
    }
}

impl ParentElement for ControlDetail {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlDetail {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlDetail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let props = self.props;
        let theme = cx.theme().tokens;
        let back = props
            .text
            .back
            .clone()
            .unwrap_or_else(|| control_detail_text().back.into());
        let heading = focus_handle(&(id.clone(), "title").into(), window, cx);

        // Opened: since when, for its way in, and focus onto its title where it went with the module that opened it.
        let fresh = Rc::new(Cell::new(false));
        let opened_at = {
            let fresh = fresh.clone();
            *window
                .use_keyed_state((id.clone(), "opened"), cx, move |_, cx| {
                    fresh.set(true);
                    now(cx)
                })
                .read(cx)
        };
        if fresh.get() {
            let heading = heading.clone();
            window.defer(cx, move |window, cx| {
                if focus_lost(window, cx) {
                    heading.focus(window, cx);
                }
            });
        }
        // `@keyframes in`: from transparent at 0.985 over `--slow` on `--ease-fold`; none with less motion.
        let elapsed = now(cx).saturating_duration_since(opened_at);
        let entering = match elapsed < tokens::SLOW && !cx.reduce_motion() {
            true => {
                window.request_animation_frame();
                let progress =
                    tokens::EASE_FOLD.sample(elapsed.as_secs_f32() / tokens::SLOW.as_secs_f32());
                Transform {
                    scale: 0.985 + 0.015 * progress,
                    opacity: progress,
                    ..Transform::NONE
                }
            }
            false => Transform::NONE,
        };

        let on_back = self.on_back;
        let back = IconButton::new((id.clone(), "back"), IconName::ChevronL, back)
            .size(IconButtonSize::Small)
            .on_click(move |_, window, cx| {
                if let Some(on) = &on_back {
                    on(window, cx);
                }
            })
            // `.back`: round, on `--sunk`.
            .rounded(px(99.))
            .bg(colour(theme.sunk))
            .tipped((id.clone(), "back-tip"), window, cx);
        let title = Heading::new(
            (id.clone(), "heading"),
            level_of(props.heading_level),
            props.title,
        )
        .track_focus(&heading)
        .m_0()
        .text_size(px(14.))
        .font_weight(FontWeight(650.))
        .tracking(Tracking::Em(-0.01))
        .text_color(colour(theme.t_1));
        let aside = self.aside.or_else(|| {
            props
                .aside
                .map(|aside| div().child(aside).into_any_element())
        });
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(32.))
            .pt(px(2.))
            .px(px(2.))
            .child(back)
            .child(title)
            .when_some(self.beside, |head, beside| {
                head.child(div().flex().min_w(px(0.)).ml(px(10.)).child(beside))
            })
            .when_some(aside, |head, aside| {
                head.child(
                    div()
                        .ml_auto()
                        .pr(px(6.))
                        .text_size(px(12.))
                        .text_color(colour(theme.t_3))
                        .child(aside),
                )
            });
        let mut detail = div().flex().flex_col().gap(px(10.));
        detail.style().refine(&self.style);
        moved(detail.child(head).children(self.children), entering)
    }
}

/// A lighter sheet in the panel, for what an opened module holds. A page that sets one on itself gives it its own
/// background (`--control-sheet`), as a style.
#[derive(IntoElement, Default)]
pub struct ControlSheet {
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ControlSheet {
    pub fn new() -> ControlSheet {
        ControlSheet::default()
    }
}

impl ParentElement for ControlSheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlSheet {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlSheet {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let mut sheet = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(16.))
            .py(px(14.))
            .rounded(px(15.))
            .bg(colour(theme.frost_raised))
            .shadow(shadows(theme.frost_ring));
        sheet.style().refine(&self.style);
        sheet.children(self.children)
    }
}

/// The panel's foot: the version and quiet links beside it, and a setting that matters least as a quiet link at its
/// end. A long foot wraps.
#[derive(IntoElement, Default)]
pub struct ControlFoot {
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ControlFoot {
    pub fn new() -> ControlFoot {
        ControlFoot::default()
    }
}

impl ParentElement for ControlFoot {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlFoot {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlFoot {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let mut foot = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_y(px(8.))
            .gap_x(px(12.))
            .pt(px(14.))
            .px(px(8.))
            .pb(px(2.))
            .text_size(px(11.5))
            .text_color(colour(theme.t_3));
        foot.style().refine(&self.style);
        foot.children(self.children)
    }
}

/// The foot's start: what it says of this Althar, one line under another, so the foot's one button stays beside it on
/// the same row; these words give way in a panel too narrow for both.
#[derive(IntoElement, Default)]
pub struct ControlFootStart {
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ControlFootStart {
    pub fn new() -> ControlFootStart {
        ControlFootStart::default()
    }
}

impl ParentElement for ControlFootStart {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for ControlFootStart {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlFootStart {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut start = div()
            .flex_1()
            .flex_basis(px(0.))
            .min_w(px(0.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(3.));
        start.style().refine(&self.style);
        start.children(self.children)
    }
}

/// A link's words, each in place of the kit's where given.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LinkText {
    /// What follows the name of a setting that is off: Off.
    pub off: Option<SharedString>,
}

/// What a story's JSON gives a link, beside its picture and handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlLinkProps {
    pub title: SharedString,
    /// Off: the picture fades and Off follows the name.
    pub off: bool,
    pub text: LinkText,
}

/// A setting at its smallest, in the panel's foot: its picture, tiny, and its name, which opens it out.
#[derive(IntoElement)]
pub struct ControlLink {
    id: ElementId,
    props: ControlLinkProps,
    picture: Option<AnyElement>,
    on_click: Option<ClickHandler>,
    beside_link: bool,
    forced: Forced,
    style: StyleRefinement,
}

impl ControlLink {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> ControlLink {
        ControlLink::from_props(
            id,
            ControlLinkProps {
                title: title.into(),
                ..ControlLinkProps::default()
            },
        )
    }

    pub fn from_props(id: impl Into<ElementId>, props: ControlLinkProps) -> ControlLink {
        ControlLink {
            id: id.into(),
            props,
            picture: None,
            on_click: None,
            beside_link: false,
            forced: forced::take(Kind::new("button")),
            style: StyleRefinement::default(),
        }
    }

    /// A tiny picture before the name, 16px: whose face it puts on things.
    pub fn picture(mut self, picture: impl IntoElement) -> ControlLink {
        self.picture = Some(picture.into_any_element());
        self
    }

    pub fn off(mut self, off: bool) -> ControlLink {
        self.props.off = off;
        self
    }

    pub fn text(mut self, text: LinkText) -> ControlLink {
        self.props.text = text;
        self
    }

    /// Right after another link in the foot: the two keep together at the end (`.link + .link`).
    pub fn beside_link(mut self, beside: bool) -> ControlLink {
        self.beside_link = beside;
        self
    }

    /// Opens it out.
    pub fn on_click(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ControlLink {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl Styled for ControlLink {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ControlLink {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let props = self.props;
        let theme = cx.theme().tokens;
        let off_word = props
            .text
            .off
            .clone()
            .unwrap_or_else(|| control_link_text().off.into());
        // Back from what it opened, focus comes back to it, as to a module.
        let (focus, mark) = remembered(&id, &props.title, window, cx);
        let name: SharedString = match props.off {
            true => format!("{} {off_word}", props.title).into(),
            false => props.title.clone(),
        };
        let on_click = self.on_click;
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(
                move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                    mark();
                    if let Some(on) = &on_click {
                        on(event, window, cx);
                    }
                },
            )),
            focus: Some(focus),
            ..Pressable::new(id.clone(), name, self.forced)
        }
        .build(window, cx);
        let (background, ink) = match pointer.hovered {
            true => (colour(theme.sunk), colour(theme.t_1)),
            false => (colour(tokens::Rgba::TRANSPARENT), colour(theme.t_3)),
        };
        let background = eased((id.clone(), "background"), background, window, cx);
        let ink = eased((id.clone(), "color"), ink, window, cx);
        // `.faded`, over `--base`; at once with less motion.
        let faded = match cx.reduce_motion() {
            true => {
                if props.off {
                    0.35
                } else {
                    1.
                }
            }
            false => eased_number_over(
                (id.clone(), "faded"),
                if props.off { 0.35 } else { 1. },
                tokens::BASE,
                tokens::EASE,
                window,
                cx,
            ),
        };
        let mut link = root
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .mt(px(-4.))
            .mb(px(-4.))
            .mr(px(-6.))
            .map(|link| match self.beside_link {
                true => link.ml(px(2.)),
                false => link.ml_auto(),
            })
            .px(px(6.))
            .py(px(4.))
            .rounded(px(7.))
            .bg(background)
            .text_color(ink)
            .text_size(px(11.5));
        link.style().refine(&self.style);
        link.child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(16.))
                .opacity(faded)
                .children(self.picture),
        )
        .child(match props.off {
            // `{title} <span class={linkOff}>Off</span>`: one run of words, Off at 0.8 of their ink.
            true => {
                let words = format!("{} {off_word}", props.title);
                let off = words.len() - off_word.len()..words.len();
                StyledText::new(words)
                    .with_highlights([(
                        off,
                        HighlightStyle {
                            fade_out: Some(0.2),
                            ..HighlightStyle::default()
                        },
                    )])
                    .into_any_element()
            }
            false => props.title.into_any_element(),
        })
        .child(
            Icon::new(IconName::Chevron)
                .size(10.)
                .ml(px(-2.))
                .opacity(0.7),
        )
        .when(pointer.focus_visible, |link| {
            link.child(focus_ring(7., FOCUS_OFFSET, cx))
        })
        .observe()
    }
}
