//! `primitives/LinkButton`: a secondary action in running text or at the end of a line: Undo, Show all, Reopen.

use althar_tokens as tokens;
use gpui_kit::{
    AbsoluteLength, AnyElement, App, ClickEvent, DefiniteLength, ElementId, FocusHandle, Hsla,
    InteractiveElement, IntoElement, ParentElement, Refineable, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, baseline_in_line, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt, HasPopup},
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
    forced: Forced,
    /// What follows its words inside it, not underlined: a glyph, as a link's `children` after its text.
    trailing: Vec<AnyElement>,
    /// Its words' and its line's colours at rest, where the consumer's `className` sets them: hovered or pressed it
    /// still darkens, as the kit's `:hover` rule outranks a class.
    rest: Option<(Hsla, Hsla)>,
    /// `text-underline-offset`, where the consumer's `className` sets it.
    underline_offset: Option<f32>,
    /// What a part wrapping it puts on it ([`Slottable`]), and its own `aria-haspopup`, `aria-expanded` and
    /// description where it opens an overlay itself.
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
            forced: forced::take(Kind::new("button")),
            trailing: Vec::new(),
            rest: None,
            underline_offset: None,
            slot: Slotted::default(),
            style: StyleRefinement::default(),
        }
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

    /// What follows its words inside it, as more of its `children`: a glyph, which the underline under the words
    /// leaves out, as a text decoration does. The consumer lays the two out (`.flex().gap(…)`, as its `className`).
    pub fn trailing(mut self, child: impl IntoElement) -> LinkButton {
        self.trailing.push(child.into_any_element());
        self
    }

    /// Its words' colour and its line's at rest, as a consumer's class sets `color` and `text-decoration-color`.
    pub fn rest(mut self, ink: Hsla, line: Hsla) -> LinkButton {
        self.rest = Some((ink, line));
        self
    }

    /// `text-underline-offset`: how far below the baseline its line is.
    pub fn underline_offset(mut self, offset: f32) -> LinkButton {
        self.underline_offset = Some(offset);
        self
    }

    /// `aria-haspopup`: it opens an overlay.
    pub fn has_popup(mut self, popup: HasPopup) -> LinkButton {
        self.slot.popup = Some(popup);
        self
    }

    /// `aria-expanded`: whether what it opens is open.
    pub fn expanded(mut self, expanded: bool) -> LinkButton {
        self.slot.expanded = Some(expanded);
        self
    }

    /// Its accessible description, as a `title` on it gives one (GPUI shows no tooltip of that kind).
    pub fn description(mut self, description: impl Into<SharedString>) -> LinkButton {
        self.slot.description = Some(description.into());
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
            slot,
            ..Pressable::new(id.clone(), self.label.clone(), self.forced)
        }
        .build(window, cx);
        let theme = cx.theme().tokens;
        let hovered = pointer.hovered && !disabled;
        let active = pointer.held && !disabled;
        // `:hover` and `:active` both draw it in the first ink, its line in its words' colour while hovered;
        // disabled, in the faintest, its line gone.
        let (rest_ink, rest_line) = self
            .rest
            .unwrap_or((colour(theme.t_3), colour(theme.line_2)));
        let ink = match (disabled, hovered || active) {
            (true, _) => colour(theme.t_4),
            (false, true) => colour(theme.t_1),
            (false, false) => rest_ink,
        };
        let ink = eased((id.clone(), "color"), ink, window, cx);
        let line = match (disabled, hovered) {
            (true, _) => colour(tokens::Rgba::TRANSPARENT),
            (false, true) => ink,
            (false, false) => rest_line,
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
        // Its own size, or the one the consumer's `className` gives it, which the line is set under.
        let size = match self.style.text.font_size {
            Some(AbsoluteLength::Pixels(size)) => size,
            Some(AbsoluteLength::Rems(rems)) => rems.to_pixels(rem),
            None => px(SIZE),
        };
        // `normal` is the font's own line, as the words' are set in (GPUI writes it as a negative share).
        // Its own line height where the consumer gives one, as its size.
        let line_height = self.style.text.line_height.unwrap_or(style.line_height);
        let line_height = match matches!(line_height, DefiniteLength::Fraction(share) if share < 0.)
        {
            true => window
                .text_system()
                .normal_line_height(font_id, size, window.scale_factor()),
            false => line_height.to_pixels(size.into(), rem),
        };
        let baseline = baseline_in_line(
            line_height,
            window.text_system().ascent(font_id, size),
            // The font's descent is below the baseline, which the text system gives as a negative number; a line's
            // layout gives it as a distance.
            window.text_system().descent(font_id, size).abs(),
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
        let underline = div()
            .absolute()
            .left_0()
            .right_0()
            .top(baseline + px(self.underline_offset.unwrap_or(UNDERLINE_OFFSET)))
            .h(px(thickness))
            .bg(line);
        let link = match self.trailing.is_empty() {
            true => link.child(self.label).child(underline),
            // The words and their line together, what follows them after.
            false => link
                .child(
                    div()
                        .relative()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .child(self.label)
                        .child(underline),
                )
                .children(self.trailing),
        };
        link.when(pointer.focus_visible, |link| {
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
