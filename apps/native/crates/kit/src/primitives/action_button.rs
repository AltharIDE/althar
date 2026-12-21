//! `primitives/ActionButton`: a small action on a message, a block or a row: copy, quote, open.

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, FontWeight, Hsla, IntoElement,
    ParentElement, Refineable, RenderOnce, SharedString, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{
    ActiveTheme,
    aria::{Aria, AriaExt, HasPopup},
    control::{FOCUS_OFFSET, eased, eased_number, focus_ring, focus_ring_in},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName},
    motion::{press_scale, scaled},
    observe::Observe,
    primitives::{
        Kbd,
        button::DISABLED_OPACITY,
        pressable::{ClickHandler, Pressable},
    },
    slot::{Slottable, Slotted},
    theme::colour,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionTone {
    #[default]
    Default,
    /// The one action on a row that matters most, in violet.
    Strong,
    /// On an ink surface.
    OnDark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionSize {
    #[default]
    Medium,
    /// Inside a line of 11–12px text, such as a step's row or a card's foot.
    Small,
}

/// Which edge an action button is pulled out by its padding, so its label lines up with the text beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Flush {
    Start,
    End,
}

/// What a story's JSON gives an action button, beside its words and its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActionButtonProps {
    pub icon: Option<IconName>,
    /// A glyph after the label, such as the chevron of something that opens a menu.
    pub trailing_icon: Option<IconName>,
    pub kbd: Option<SharedString>,
    pub tone: ActionTone,
    pub size: ActionSize,
    pub flush: Option<Flush>,
    pub disabled: bool,
    #[serde(rename = "aria-label")]
    pub aria_label: Option<SharedString>,
    #[serde(rename = "aria-pressed")]
    pub pressed: Option<bool>,
    #[serde(rename = "aria-expanded")]
    pub expanded: Option<bool>,
}

/// A small action on a message, a block or a row: `ActionButton::new("quote", "Quote").icon(IconName::Quote)`. With
/// only an icon it is named by its `aria-label`: [`ActionButton::icon_only`] asks for one.
#[derive(IntoElement)]
pub struct ActionButton {
    id: ElementId,
    label: Option<SharedString>,
    /// Its words as an element, where the part using it styles them (a `<span>` of its own class in its children).
    words: Option<AnyElement>,
    props: ActionButtonProps,
    on_click: Option<ClickHandler>,
    has_popup: Option<HasPopup>,
    tab_index: Option<isize>,
    focus: Option<FocusHandle>,
    forced: Forced,
    /// Its words' colour at rest, where a part made of it sets its own (a copy that has copied, or failed): as a
    /// class after its own, which its hover and press still win over.
    rest_ink: Option<Hsla>,
    /// What a part wrapping it puts on it ([`Slottable`]).
    slot: Slotted,
    /// What the consumer sets on the root, as a `className` does.
    style: StyleRefinement,
}

impl ActionButton {
    /// An action with words on it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> ActionButton {
        ActionButton::made(id.into(), Some(label.into()), None)
    }

    /// An action with only an icon, named by `aria_label`.
    pub fn icon_only(
        id: impl Into<ElementId>,
        icon: IconName,
        aria_label: impl Into<SharedString>,
    ) -> ActionButton {
        let mut action = ActionButton::made(id.into(), None, Some(aria_label.into()));
        action.props.icon = Some(icon);
        action
    }

    /// From what a story's JSON gives it: its words, where it has some, and its props.
    pub fn from_props(
        id: impl Into<ElementId>,
        label: Option<SharedString>,
        props: ActionButtonProps,
    ) -> ActionButton {
        let mut action = ActionButton::made(id.into(), label, props.aria_label.clone());
        action.props = props;
        action
    }

    fn made(
        id: ElementId,
        label: Option<SharedString>,
        aria_label: Option<SharedString>,
    ) -> ActionButton {
        let mut kind = Kind::new("button");
        if let Some(aria_label) = &aria_label {
            kind = kind.attr("aria-label", aria_label);
        }
        let forced = forced::take(kind);
        ActionButton {
            id,
            label,
            words: None,
            props: ActionButtonProps {
                aria_label,
                ..ActionButtonProps::default()
            },
            on_click: None,
            has_popup: None,
            tab_index: None,
            focus: None,
            forced,
            rest_ink: None,
            slot: Slotted::default(),
            style: StyleRefinement::default(),
        }
    }

    /// Its words drawn as the given element, which the part using it styles, as a child it gives a class of its own
    /// (`<ActionButton><span className={s.label}>…</span></ActionButton>`); the label it was made with is still its
    /// name.
    pub fn words(mut self, words: impl IntoElement) -> ActionButton {
        self.words = Some(words.into_any_element());
        self
    }

    pub fn icon(mut self, icon: IconName) -> ActionButton {
        self.props.icon = Some(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: IconName) -> ActionButton {
        self.props.trailing_icon = Some(icon);
        self
    }

    pub fn kbd(mut self, kbd: impl Into<SharedString>) -> ActionButton {
        self.props.kbd = Some(kbd.into());
        self
    }

    pub fn tone(mut self, tone: ActionTone) -> ActionButton {
        self.props.tone = tone;
        self
    }

    pub fn size(mut self, size: ActionSize) -> ActionButton {
        self.props.size = size;
        self
    }

    pub fn flush(mut self, flush: Flush) -> ActionButton {
        self.props.flush = Some(flush);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> ActionButton {
        self.props.disabled = disabled;
        self
    }

    /// `aria-label`: its name, in place of its words.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> ActionButton {
        self.props.aria_label = Some(label.into());
        self
    }

    /// `aria-pressed`: drawn pressed while on.
    pub fn pressed(mut self, pressed: bool) -> ActionButton {
        self.props.pressed = Some(pressed);
        self
    }

    /// `aria-expanded`: drawn pressed while what it opens is open.
    pub fn expanded(mut self, expanded: bool) -> ActionButton {
        self.props.expanded = Some(expanded);
        self
    }

    pub fn has_popup(mut self, popup: HasPopup) -> ActionButton {
        self.has_popup = Some(popup);
        self
    }

    pub fn tab_index(mut self, index: isize) -> ActionButton {
        self.tab_index = Some(index);
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> ActionButton {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ActionButton {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }

    /// Its words' colour at rest, over its tone's.
    pub(crate) fn rest_ink(mut self, ink: Option<Hsla>) -> ActionButton {
        self.rest_ink = ink;
        self
    }

    /// Its name: its `aria-label`, or its words and its shortcut's.
    pub fn name(&self) -> SharedString {
        if let Some(label) = &self.props.aria_label {
            return label.clone();
        }
        let words = self.label.clone().unwrap_or_default();
        match &self.props.kbd {
            Some(kbd) if words.is_empty() => kbd.clone(),
            Some(kbd) => format!("{words} {kbd}").into(),
            None => words,
        }
    }
}

impl Styled for ActionButton {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Its background and words' colour where the pointer has it.
fn look(tone: ActionTone, hovered: bool, active: bool, cx: &App) -> (Hsla, Hsla) {
    let theme = cx.theme().tokens;
    let none = colour(tokens::Rgba::TRANSPARENT);
    match tone {
        ActionTone::Default => match (active, hovered) {
            (true, _) => (colour(theme.pressed_paper), colour(theme.t_1)),
            (false, true) => (colour(theme.sunk), colour(theme.t_1)),
            (false, false) => (none, colour(theme.t_3)),
        },
        ActionTone::Strong => (
            match (active, hovered) {
                (true, _) => colour(theme.signal_hover),
                (false, true) => colour(theme.signal_dim),
                (false, false) => none,
            },
            colour(theme.signal),
        ),
        // `rgba(255, 255, 255, 0.1)` and `0.16`: white washed over the ink it sits on.
        ActionTone::OnDark => match (active, hovered) {
            (true, _) => (colour(tokens::ON_DARK.alpha(0.16)), colour(tokens::ON_DARK)),
            (false, true) => (colour(tokens::ON_DARK.alpha(0.1)), colour(tokens::ON_DARK)),
            (false, false) => (none, colour(tokens::ON_DARK_2)),
        },
    }
}

/// Put in a slot, as Radix's trigger props itself onto it: what the part says goes on its own root, and the part's
/// handlers are heard after its own.
impl Slottable for ActionButton {
    fn slotted(mut self, slotted: Slotted) -> (AnyElement, bool) {
        self.slot = slotted;
        let focusable = !self.props.disabled;
        (self.into_any_element(), focusable)
    }
}

impl RenderOnce for ActionButton {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let slot = std::mem::take(&mut self.slot);
        let has_popup = slot.popup.or(self.has_popup);
        let name = self.name();
        let props = self.props;
        let small = props.size == ActionSize::Small;
        let disabled = props.disabled;
        let (root, pointer) = Pressable {
            disabled,
            on_click: self.on_click,
            focus: self.focus,
            tab_index: self.tab_index,
            pressed: props.pressed,
            expanded: props.expanded,
            slot,
            ..Pressable::new(id.clone(), name, self.forced)
        }
        .build(window, cx);
        let hovered = pointer.hovered && !disabled;
        let held = pointer.held && !disabled;
        // `.default[aria-pressed='true'], .default[aria-expanded='true']` look pressed.
        let shown_pressed = held
            || (props.tone == ActionTone::Default
                && (props.pressed == Some(true) || props.expanded == Some(true)));
        let (background, mut ink) = look(props.tone, hovered, shown_pressed, cx);
        if let Some(rest) = self.rest_ink.filter(|_| !hovered && !shown_pressed) {
            ink = rest;
        }
        let background = eased((id.clone(), "background"), background, window, cx);
        let ink = eased((id.clone(), "color"), ink, window, cx);
        let opacity = eased_number(
            (id.clone(), "opacity"),
            if disabled { DISABLED_OPACITY } else { 1. },
            window,
            cx,
        );
        let scale = press_scale(id.clone(), held, window, cx);

        // `--action-h`, `--action-pad`; an icon-only one is as wide as it is high, its glyph in the middle.
        let height = if small { 22. } else { 26. };
        let icon_only = self.label.is_none();
        let pad = match icon_only {
            true => (height - 12.) / 2.,
            false if small => 6.,
            false => 8.,
        };
        let radius = if small { 5. } else { 6. };
        let mut action = root
            .relative()
            .flex()
            .items_center()
            .gap(px(if small { 4. } else { 5. }))
            .h(px(height))
            .rounded(px(radius))
            .text_size(px(11.5))
            .whitespace_nowrap()
            .bg(background)
            .text_color(ink)
            .opacity(opacity)
            .when(props.tone == ActionTone::Strong, |action| {
                action.font_weight(FontWeight::SEMIBOLD)
            })
            .map(|action| match icon_only {
                true => action.justify_center().w(px(height)),
                false => action.px(px(pad)),
            })
            .map(|action| match props.flush {
                Some(Flush::Start) => action.ml(px(-pad)),
                Some(Flush::End) => action.mr(px(-pad)),
                None => action,
            });
        action.style().refine(&self.style);

        let on_dark = props.tone == ActionTone::OnDark;
        let action = action
            .when_some(props.icon, |action, icon| {
                action.child(Icon::new(icon).size(12.))
            })
            .map(|action| match (self.words, self.label) {
                (Some(words), _) => action.child(words),
                (None, Some(label)) => action.child(div().child(label)),
                (None, None) => action,
            })
            .when_some(props.trailing_icon, |action, icon| {
                action.child(Icon::new(icon).size(10.))
            })
            .when_some(props.kbd, |action, kbd| {
                action.child(Kbd::new(kbd).on_fill(on_dark))
            })
            .when(pointer.focus_visible, |action| {
                action.child(match on_dark {
                    // `.onDark:focus-visible { outline-color: var(--on-dark-focus) }`.
                    true => focus_ring_in(radius, FOCUS_OFFSET, colour(tokens::ON_DARK_FOCUS)),
                    false => focus_ring(radius, FOCUS_OFFSET, cx),
                })
            })
            .aria(Aria {
                disabled,
                has_popup,
                ..Aria::default()
            })
            .observe();
        scaled(action, scale)
    }
}
