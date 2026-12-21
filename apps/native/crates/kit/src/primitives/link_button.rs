//! `primitives/LinkButton`: a secondary action in running text or at the end of a line: Undo, Show all, Reopen.

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window,
    baseline_in_line, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt},
    control::{FOCUS_OFFSET, eased, eased_number, focus_ring},
    forced::{self, Forced, Kind},
    observe::Observe,
    primitives::pressable::{ClickHandler, Pressable},
    slot::{Slottable, Slotted},
    theme::colour,
};

/// `font-size: 11.5px`.
const SIZE: f32 = 11.5;
/// `text-underline-offset: 2px`: below the baseline.
const UNDERLINE_OFFSET: f32 = 2.;

/// What a story's JSON gives a link button, beside its words and its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LinkButtonProps {
    /// Stays out of sight until its row is hovered or it takes focus from the keyboard.
    pub reveal: bool,
    pub disabled: bool,
}

/// A secondary action in running text or at the end of a line: `LinkButton::new("undo", "Undo")`. Its words are
/// underlined in a faint line that darkens to its words' colour on hover, and thickens while pressed.
///
/// One that reveals itself stays transparent until the row it sits in is hovered, or it takes focus from the
/// keyboard. The web reveals it under any hovered parent (`:hover > .reveal`); GPUI's parts can't read their parent's
/// hover, so the row names itself a group (`.group("row")`) and the link is told it ([`LinkButton::reveal_in`]).
#[derive(IntoElement)]
pub struct LinkButton {
    id: ElementId,
    label: SharedString,
    props: LinkButtonProps,
    /// The group of the row whose hover reveals it.
    row: Option<SharedString>,
    on_click: Option<ClickHandler>,
    focus: Option<FocusHandle>,
    /// `aria-expanded`: what it shows more or less of is open.
    expanded: Option<bool>,
    forced: Forced,
    /// What a part wrapping it puts on it ([`Slottable`]).
    slot: Slotted,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl LinkButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> LinkButton {
        LinkButton {
            id: id.into(),
            label: label.into(),
            props: LinkButtonProps::default(),
            row: None,
            on_click: None,
            focus: None,
            expanded: None,
            forced: forced::take(Kind::new("button")),
            slot: Slotted::default(),
            style: StyleRefinement::default(),
        }
    }

    /// `aria-expanded`: a link that shows more of a list, or less, says whether it shows all of it.
    pub fn expanded(mut self, expanded: bool) -> LinkButton {
        self.expanded = Some(expanded);
        self
    }

    /// Everything a story's JSON gives it at once.
    pub fn props(mut self, props: LinkButtonProps) -> LinkButton {
        self.props = props;
        self
    }

    /// Hidden until it is hovered or takes focus from the keyboard.
    pub fn reveal(mut self, reveal: bool) -> LinkButton {
        self.props.reveal = reveal;
        self
    }

    /// Hidden until the row named `group` (`.group(group)`) is hovered, or it takes focus from the keyboard.
    pub fn reveal_in(mut self, group: impl Into<SharedString>) -> LinkButton {
        self.props.reveal = true;
        self.row = Some(group.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> LinkButton {
        self.props.disabled = disabled;
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> LinkButton {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> LinkButton {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }
}

impl Styled for LinkButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Put in a slot, as Radix's trigger props itself onto it: what the part says goes on its own root, and the part's
/// handlers are heard after its own.
impl Slottable for LinkButton {
    fn slotted(mut self, slotted: Slotted) -> (AnyElement, bool) {
        self.slot = slotted;
        let focusable = !self.props.disabled;
        (self.into_any_element(), focusable)
    }
}

impl RenderOnce for LinkButton {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let slot = std::mem::take(&mut self.slot);
        let has_popup = slot.popup;
        let disabled = self.props.disabled;
        let (root, pointer) = Pressable {
            disabled,
            on_click: self.on_click,
            focus: self.focus,
            expanded: self.expanded,
            slot,
            ..Pressable::new(id.clone(), self.label.clone(), self.forced)
        }
        .build(window, cx);
        let theme = cx.theme().tokens;
        let hovered = pointer.hovered && !disabled;
        let active = pointer.held && !disabled;
        // `:hover` and `:active` both draw it in the first ink, its line in its words' colour while hovered;
        // disabled, in the faintest, its line gone.
        let ink = match (disabled, hovered || active) {
            (true, _) => theme.t_4,
            (false, true) => theme.t_1,
            (false, false) => theme.t_3,
        };
        let ink = eased((id.clone(), "color"), colour(ink), window, cx);
        let line = match (disabled, hovered) {
            (true, _) => colour(tokens::Rgba::TRANSPARENT),
            (false, true) => ink,
            (false, false) => colour(theme.line_2),
        };
        let line = eased((id.clone(), "line"), line, window, cx);
        let thickness = if active { 2. } else { 1. };
        // `.reveal { opacity: 0 }`, shown under a hovered row or with focus from the keyboard.
        let revealed =
            !self.props.reveal || pointer.focus_visible || (hovered && self.row.is_none());
        let opacity = eased_number(
            (id.clone(), "opacity"),
            if revealed { 1. } else { 0. },
            window,
            cx,
        );

        // Where the line goes: `text-underline-offset` below the baseline of a line of this size, as Chromium sets it.
        let style = window.text_style();
        let rem = window.rem_size();
        let font_id = window.text_system().resolve_font(&style.font());
        let size = px(SIZE);
        let line_height = style.line_height.to_pixels(size.into(), rem);
        let baseline = baseline_in_line(
            line_height,
            window.text_system().ascent(font_id, size),
            window.text_system().descent(font_id, size),
        );

        let mut link = root
            .relative()
            .text_size(size)
            .text_color(ink)
            .opacity(opacity)
            .when_some(self.row.filter(|_| self.props.reveal), |link, row| {
                link.group_hover(row, |style| style.opacity(1.))
            });
        link.style().refine(&self.style);
        link.child(self.label)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(baseline + px(UNDERLINE_OFFSET))
                    .h(px(thickness))
                    .bg(line),
            )
            .when(pointer.focus_visible, |link| {
                link.child(focus_ring(0., FOCUS_OFFSET, cx))
            })
            .aria(Aria {
                disabled,
                has_popup,
                ..Aria::default()
            })
            .observe()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::LinkButton;
    use crate::primitives::harness::{app, nodes, open};

    /// A link that shows more of a list says whether it shows all of it (`aria-expanded`).
    #[test]
    fn a_link_that_shows_more_says_whether_it_does() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            LinkButton::new("more", "Fewer folders")
                .expanded(true)
                .into_any_element()
        });
        let nodes = nodes(cx);
        let link = nodes
            .iter()
            .find(|node| node.node.role() == Role::Button)
            .expect("the link");
        assert_eq!(link.node.is_expanded(), Some(true));
    }
}
